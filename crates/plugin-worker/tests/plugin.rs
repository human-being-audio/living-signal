//! A plugin in a process of its own, with every sample worked out by hand.

// Only Unix has a line to a plugin's process so far. `plugins` tests that others say so.
#![cfg(unix)]

#[expect(dead_code, reason = "some of it is for the tests of VST3")]
mod common;

use std::{
    fs,
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use common::{
    DEAF, GAIN, HARD, ID, LATENCY, LET_GO, MODE, TROUBLE, TUNED, exact, hand, is_there, state,
    worker_that,
};
use engine::{Frame, Piece, Place, Remote, Told, What};
use plugins::{Plugin, Report, Trouble, Wanted, scan};
use timing::Latency;

const WORKER: &str = env!("CARGO_BIN_EXE_plugin-worker");
const RATE: u32 = 48_000;
const LONG: Duration = Duration::from_secs(20);

fn start(set: &[(usize, f32)]) -> Plugin {
    start_with(Path::new(WORKER), set)
}

fn start_with(worker: &Path, set: &[(usize, f32)]) -> Plugin {
    let wanted = Wanted {
        path: &exact(),
        id: ID,
        rate: RATE,
        state: Some(&state(set)),
        offline: false,
    };
    Plugin::start(worker, &wanted, LONG).expect("it starts")
}

/// Something else on every frame and side.
fn sound(frames: u16) -> Vec<Frame> {
    let frame = |at: u16| [f32::from(at) / 1_024.0, -f32::from(at) / 512.0];
    (0..frames).map(frame).collect()
}

fn play(plugin: &Plugin, piece: &Piece, heard: &[Frame], told: &[Told]) -> Vec<Frame> {
    let (link, mut out) = (plugin.link(), vec![[9.0; 2]; heard.len()]);
    let ticket = link.ask(piece, heard, told).expect("there is room");
    assert!(link.answer(ticket, &mut out, LONG), "it answers");
    out
}

#[test]
fn a_file_says_what_plugins_it_has() {
    let found = scan(Path::new(WORKER), &exact(), LONG).unwrap();
    assert_eq!(found.len(), 1);
    let found = &found[0];
    let about = [&found.id, &found.name, &found.vendor, &found.version];
    assert_eq!(about, [ID, "Exact", "Tests", "1.2.3"]);
    assert!(found.is_instrument);

    let refused = |path: &str| scan(Path::new(WORKER), Path::new(path), LONG).unwrap_err();
    let closed = Trouble::Refused("it could not be opened".into());
    assert_eq!(refused(file!()), closed, "this is no plugin");
    assert_eq!(refused("/there/is/nothing/here.clap"), closed);
    let nobody = scan(Path::new("/there/is/no/worker"), &exact(), LONG);
    assert!(matches!(nobody, Err(Trouble::Refused(_))));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn a_worker_without_a_vst3_loader_says_so_for_scanning_and_playing() {
    let worker = Path::new(WORKER);
    let path = common::exact_vst3();
    let reason = Trouble::Refused("VST3 plugins only work on macOS so far".into());
    assert_eq!(scan(worker, &path, LONG).unwrap_err(), reason);
    let wanted = Wanted {
        path: &path,
        id: common::VST3_ID,
        rate: RATE,
        state: None,
        offline: false,
    };
    assert_eq!(Plugin::start(worker, &wanted, LONG).unwrap_err(), reason);
}

#[test]
fn sound_goes_through_and_comes_back_exactly_as_late_as_it_says() {
    let plugin = start(&[(GAIN, 0.5)]);
    let half = |frames: &[Frame]| -> Vec<Frame> {
        frames
            .iter()
            .map(|frame| frame.map(|side| side * 0.5))
            .collect()
    };
    assert_eq!(plugin.link().latency(), Latency::ZERO);
    for frames in [1, 1_024, 37, 256] {
        let heard = sound(frames);
        assert_eq!(play(&plugin, &Piece::default(), &heard, &[]), half(&heard));
    }

    let plugin = start(&[(GAIN, 0.5), (LATENCY, 100.0)]);
    assert_eq!(plugin.about().latency, 100);
    assert_eq!(plugin.link().latency(), Latency::new(100));
    let heard = sound(400);
    let mut out = play(&plugin, &Piece::default(), &heard[..150], &[]);
    out.extend(play(&plugin, &Piece::default(), &heard[150..], &[]));
    assert_eq!(out[..100], [[0.0; 2]; 100]);
    assert_eq!(out[100..], half(&heard[..300]));
    // Starting over leaves nothing behind.
    let again = Piece {
        starts_over: true,
        ..Piece::default()
    };
    let out = play(&plugin, &again, &heard[..101], &[]);
    assert_eq!(out[..100], [[0.0; 2]; 100]);
    assert_eq!(out[100], half(&heard)[0]);
}

#[test]
fn notes_and_settings_come_on_their_own_frames() {
    let plugin = start(&[(MODE, 1.0)]);
    let told = [
        (3, What::on(127)),
        (7, What::off(127)),
        (9, What::on(0)),
        (9, What::off(0)),
        (9, What::on(127)),
    ];
    let told = told.map(|(at, what)| Told { at, what });
    let out = play(&plugin, &Piece::default(), &[[0.0; 2]; 12], &told);
    let on = [0_u8, 0, 0, 1, 1, 1, 1, 0, 0, 1, 1, 1];
    assert_eq!(out, on.map(|on| [f32::from(on); 2]));
    // It is held until it is let go.
    let out = play(&plugin, &Piece::default(), &[[0.0; 2]; 2], &[]);
    assert_eq!(out, [[1.0; 2]; 2]);

    let plugin = start(&[]);
    let louder = What::Set {
        setting: 0,
        value: 4.0,
    };
    let told = [Told {
        at: 2,
        what: louder,
    }];
    let out = play(&plugin, &Piece::default(), &[[0.25; 2]; 4], &told);
    assert_eq!(out, [[0.25; 2], [0.25; 2], [1.0; 2], [1.0; 2]]);
}

/// Whatever a song says, a plugin is only told of settings that it has, and of values
/// that they can have.
#[test]
fn a_setting_is_never_somewhere_that_it_cannot_be() {
    let plugin = start(&[]);
    let set = |at, setting, value| Told {
        at,
        what: What::Set { setting, value },
    };
    let told = [
        set(1, 0, f64::NAN),
        set(2, 0, 1e9),
        set(3, 0, f64::NEG_INFINITY),
        set(4, 77, 1.0),
        set(5, u32::MAX, 1.0),
        set(6, 0, -5.0),
    ];
    let out = play(&plugin, &Piece::default(), &[[0.25; 2]; 8], &told);
    let expected = [0.25, 0.25, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0];
    assert_eq!(out, expected.map(|side| [side; 2]));
}

/// Everything about a note gets there with the note, and to the last bit.
#[test]
fn notes_are_as_hard_and_as_far_off_as_they_are_played() {
    let said = |mode| -> Vec<f32> {
        let plugin = start(&[(MODE, mode)]);
        // It starts in one block and ends in another.
        let (first, second) = hand();
        let mut out = play(&plugin, &Piece::default(), &[[0.0; 2]; 7], &first);
        out.extend(play(&plugin, &Piece::default(), &[[0.0; 2]; 5], &second));
        out.iter().map(|frame| frame[0]).collect()
    };
    let hard = 1_234.0 / 65_535.0;
    let velocities = [
        0.0, 1.0, 1.0, 0.8, 0.8, hard, hard, hard, 0.0, 0.0, 0.0, 0.0,
    ];
    assert_eq!(said(HARD), velocities);
    let (soft, half) = (9.0 / 65_535.0, 32_768.0 / 65_535.0);
    let releases = [
        0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0, soft, soft, half, half,
    ];
    assert_eq!(said(LET_GO), releases);
    let tunings = [
        0.0, 0.5, 0.5, 0.0, 0.0, -12.25, -12.25, -12.25, 0.0, 0.0, 0.0, 0.0,
    ];
    assert_eq!(said(TUNED), tunings);
}

#[test]
fn the_released_note_keeps_its_pitch_under_the_next_strike() {
    let check = |mode, expected| common::restrike(&start(&[(MODE, mode)]), play, expected);
    check(common::TAIL, [0.5, 0.5, -0.5, 0.25]);
    check(TUNED, [-0.5, -0.5, 0.25, 0.0]);
    check(LET_GO, [1.0, 1.0, 0.0, 32_768.0 / 65_535.0]);
}

#[test]
fn midi_still_releases_the_first_strike_and_starts_the_softest_note() {
    let worker =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("midi-{}", std::process::id()));
    worker_that("export EXACT_MIDI_ONLY=1", &worker);
    let check =
        |mode, expected| common::restrike(&start_with(&worker, &[(MODE, mode)]), play, expected);
    check(HARD, [1.0, 1.0, 1.0 / 127.0, 0.0]);
    check(LET_GO, [1.0, 1.0, 0.0, 64.0 / 127.0]);
    check(TUNED, [0.0; 4]);
    fs::remove_file(worker).unwrap();
}

#[test]
fn a_plugin_knows_where_the_song_is() {
    let plugin = start(&[(MODE, 2.0)]);
    let piece = Piece {
        place: Some(Place {
            beat: 9.5,
            bar: 8.0,
            bars: 2,
            seconds: 4.75,
        }),
        // One beat is 24,000 frames.
        speed: 120.0,
        ..Piece::default()
    };
    let out = play(&plugin, &piece, &[[0.0; 2]; 601], &[]);
    assert_eq!((out[0][0], out[600][1]), (9.5, 9.525));
    let stopped = play(&plugin, &Piece::default(), &[[0.0; 2]; 2], &[]);
    assert_eq!(stopped, [[-1.0; 2]; 2]);
}

/// It is only left alone at rest if it says so itself.
#[test]
fn a_plugin_says_whether_it_can_rest() {
    let silence = [[0.0; 2]; 100];
    let plugin = start(&[(MODE, 1.0)]);
    let rests = |told: &[Told]| {
        play(&plugin, &Piece::default(), &silence, told);
        plugin.link().rests()
    };
    let key = 64;
    let [on, off] = [What::on(key), What::off(key)];
    let [on, off] = [on, off].map(|what| Told { at: 50, what });
    assert!(rests(&[]));
    assert!(!rests(&[on]));
    assert!(!rests(&[]), "it is held");
    assert!(!rests(&[off]));
    assert!(rests(&[]));

    // This one says where the song is, also when that is 0.
    let plugin = start(&[(MODE, 2.0)]);
    let piece = Piece {
        place: Some(Place::default()),
        speed: 120.0,
        ..Piece::default()
    };
    assert_eq!(play(&plugin, &piece, &silence[..1], &[]), [[0.0; 2]]);
    assert!(!plugin.link().rests());
}

#[test]
fn a_plugin_says_what_can_be_set_and_what_to_remember() {
    let mut plugin = start(&[(GAIN, 2.0)]);
    let settings = &plugin.about().settings;
    let names: Vec<_> = settings
        .iter()
        .map(|setting| setting.name.as_str())
        .collect();
    assert_eq!(names, ["Gain", "Mode", "Latency", "Trouble"]);
    let gain = &settings[0];
    let numbers = [gain.least, gain.most, gain.usual, gain.now];
    assert_eq!(numbers, [0.0, 4.0, 1.0, 2.0]);
    let kinds = settings.iter();
    let kinds = kinds.map(|setting| (setting.group.as_str(), setting.steps));
    let expected = [("", 0), ("", 0), ("Rare", 0), ("Rare/Odd", 8)];
    assert_eq!(kinds.collect::<Vec<_>>(), expected);

    assert_eq!(plugin.save(LONG).unwrap(), state(&[(GAIN, 2.0)]));
    plugin.restore(&state(&[(GAIN, 3.0)]), LONG).unwrap();
    let out = play(&plugin, &Piece::default(), &[[1.0; 2]; 1], &[]);
    assert_eq!(out, [[3.0; 2]]);
    let refused = plugin.restore(&[1, 2, 3], LONG).unwrap_err();
    let why = "it does not know what it remembered";
    assert_eq!(refused, Trouble::Refused(why.into()));
    assert_eq!(plugin.news(), Ok(vec![]));
}

/// Only the plugin knows what its numbers mean.
#[test]
fn a_plugin_reads_its_settings_out_in_its_own_words() {
    let mut plugin = start(&[(GAIN, 2.0)]);
    let reads = [
        (0, None),
        (0, Some(1.5)),
        (1, None),
        (77, None),
        (0, Some(f64::NAN)),
    ];
    let said = plugin.read(&reads, LONG).unwrap();
    let said: Vec<_> = said
        .iter()
        .map(|said| Some((said.as_ref()?.value, said.as_ref()?.words.as_str())))
        .collect();
    let expected = [
        Some((2.0, "2.00")),
        Some((1.5, "1.50")),
        Some((0.0, "0.00")),
        None,
        None,
    ];
    assert_eq!(said, expected);
}

#[test]
fn a_plugin_knows_what_somebody_means_who_types_a_value() {
    let mut plugin = start(&[]);
    let mut means = |setting, typed: &str| plugin.understand(setting, typed, LONG).unwrap();
    assert_eq!(means(0, "1.5"), Some(1.5));
    assert_eq!(means(0, "loud"), None);
    assert_eq!(means(0, "0\u{0}1"), None);
    assert_eq!(means(77, "1.5"), None);
}

#[test]
fn a_plugin_that_gets_later_says_so() {
    let mut plugin = start(&[]);
    let set = What::Set {
        setting: 2,
        value: 64.0,
    };
    play(
        &plugin,
        &Piece::default(),
        &[[0.0; 2]; 8],
        &[Told { at: 0, what: set }],
    );
    let began = Instant::now();
    let news = loop {
        let news = plugin.news().unwrap();
        if !news.is_empty() || began.elapsed() > LONG {
            break news;
        }
        thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(news, [Report::Latency(64)]);
    // It has started again, and still plays.
    let out = play(&plugin, &Piece::default(), &[[1.0; 2]; 65], &[]);
    assert_eq!((out[63], out[64]), ([0.0; 2], [1.0; 2]));
}

fn is_gone_within(process: u32, longest: Duration) -> bool {
    let until = Instant::now() + longest;
    while Instant::now() < until {
        if !is_there(process) {
            return true;
        }
        thread::sleep(Duration::from_millis(20));
    }
    false
}

#[test]
fn a_crash_costs_an_answer_and_nothing_else() {
    let mut plugin = start(&[(TROUBLE, 1.0)]);
    let (link, heard) = (plugin.link(), [[1.0; 2]; 16]);
    let ticket = link.ask(&Piece::default(), &heard, &[]).unwrap();
    let mut out = [[7.0; 2]; 16];
    assert!(!link.answer(ticket, &mut out, Duration::from_millis(50)));
    assert_eq!(out, [[7.0; 2]; 16]);
    assert_eq!(link.ask(&Piece::default(), &heard, &[]), None);
    let process = plugin.process().unwrap();
    assert!(
        plugin
            .save(LONG)
            .is_err_and(|trouble| trouble == Trouble::Gone)
    );
    assert_eq!(plugin.news(), Err(Trouble::Gone));
    drop(plugin);
    assert!(is_gone_within(process, LONG));
}

#[test]
fn a_block_that_fails_is_no_answer_and_silence_is_one() {
    let heard = [[1.0; 2]; 16];
    let plugin = start(&[(TROUBLE, 5.0)]);
    let link = plugin.link();
    for _ in 0..3 {
        let ticket = link.ask(&Piece::default(), &heard, &[]);
        let (ticket, mut out) = (ticket.expect("it is not behind"), [[7.0; 2]; 16]);
        assert!(!link.answer(ticket, &mut out, LONG));
        assert_eq!(out, [[7.0; 2]; 16], "nobody hears what it left there");
        assert!(!link.rests());
    }
    let late = (link.missed(), link.is_stuck());
    assert_eq!(late, (0, false), "it said so in time");
    let works = Told {
        at: 0,
        what: What::Set {
            setting: 3,
            value: 0.0,
        },
    };
    assert_eq!(play(&plugin, &Piece::default(), &heard, &[works]), heard);

    // One is turned down, and the other has no way out for its sound.
    for set in [(GAIN, 0.0), (TROUBLE, 6.0)] {
        let silent = start(&[set]);
        let out = play(&silent, &Piece::default(), &heard, &[]);
        assert_eq!(out, [[0.0; 2]; 16]);
    }
}

#[test]
fn a_plugin_that_hangs_is_not_waited_for_and_is_ended() {
    let plugin = start(&[(TROUBLE, 2.0)]);
    let (link, heard) = (plugin.link(), [[1.0; 2]; 16]);
    let ticket = link.ask(&Piece::default(), &heard, &[]).unwrap();
    let began = Instant::now();
    let mut out = [[7.0; 2]; 16];
    assert!(!link.answer(ticket, &mut out, Duration::from_millis(30)));
    assert!(began.elapsed() < Duration::from_secs(1));
    let process = plugin.process().unwrap();
    assert!(is_there(process));
    drop(plugin);
    assert!(is_gone_within(process, LONG), "it can't stop itself");
}

/// What a song remembers of a plugin can be more than fits in the line to a process
/// that doesn't read it.
#[test]
fn a_worker_that_does_not_listen_is_given_up_in_time() {
    let worker =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("deaf-{}", std::process::id()));
    worker_that(DEAF, &worker);
    let wanted = Wanted {
        path: &exact(),
        id: ID,
        rate: RATE,
        state: Some(&vec![0; 1 << 20]),
        offline: false,
    };
    let began = Instant::now();
    let started = Plugin::start(&worker, &wanted, Duration::from_millis(500));
    assert_eq!(started.err(), Some(Trouble::Hangs));
    assert!(began.elapsed() < Duration::from_secs(5));
    fs::remove_file(worker).expect("it runs already");
}

#[test]
fn a_process_ends_with_whoever_started_it() {
    let (ours, theirs) = UnixStream::pair().unwrap();
    let mut worker = Command::new(WORKER)
        .stdin(Stdio::from(OwnedFd::from(theirs)))
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_millis(50));
    assert!(matches!(worker.try_wait(), Ok(None)), "it waits to be told");
    drop(ours);
    assert!(worker.wait().unwrap().success());
}

/// On macOS a plugin is a folder that looks like a file.
#[cfg(target_os = "macos")]
#[test]
fn a_plugin_can_be_a_bundle() {
    let folder = std::env::temp_dir().join(format!("bundle-{}", std::process::id()));
    let bundle = folder.join("Exact.clap");
    fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
    fs::copy(exact(), bundle.join("Contents/MacOS/Exact")).unwrap();
    let about = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>Exact</string>
<key>CFBundleIdentifier</key><string>test.exact</string>
<key>CFBundlePackageType</key><string>BNDL</string>
</dict></plist>"#;
    fs::write(bundle.join("Contents/Info.plist"), about).unwrap();
    let found = scan(Path::new(WORKER), &bundle, LONG);
    fs::remove_dir_all(folder).unwrap();
    assert_eq!(found.unwrap()[0].id, ID);
}

#[test]
fn only_offered_settings_can_be_automated() {
    for restore in [false, true] {
        let restricted = [(TROUBLE, 8.0)];
        let mut plugin = if restore {
            let mut plugin = start(&[]);
            plugin.restore(&state(&restricted), LONG).unwrap();
            let news = plugin.news().unwrap();
            assert!(matches!(news.as_slice(), [Report::Settings(list)] if list.len() == 1));
            assert_eq!(plugin.about().settings.len(), 1);
            assert_eq!(plugin.about().settings[0].name, "Trouble");
            plugin
        } else {
            let plugin = start(&restricted);
            let settings = &plugin.about().settings;
            assert_eq!(settings.len(), 1);
            assert_eq!(settings[0].name, "Trouble");
            plugin
        };
        // A read-only meter, a manual control, a hidden control and an ordinary one.
        let changes = [(0, 0.0), (1, 1.0), (2, 1.0), (3, 0.0)];
        let told = changes.map(|(setting, value)| Told {
            at: 0,
            what: What::Set { setting, value },
        });
        let heard = [[0.25; 2]; 8];
        let out = play(&plugin, &Piece::default(), &heard, &told);
        assert_eq!(out, heard, "restore {restore}");
        assert_eq!(plugin.save(LONG).unwrap(), state(&[]));
    }
}

#[test]
fn no_audio_ports_and_an_absent_extension_both_have_zero_buses() {
    for ports in ["empty", "absent"] {
        let worker = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("notes-{ports}-{}", std::process::id()));
        worker_that(&format!("export EXACT_AUDIO_PORTS={ports}"), &worker);
        let mut plugin = start_with(&worker, &[]);
        let set = Told {
            at: 7,
            what: What::Set {
                setting: 0,
                value: 0.5,
            },
        };
        let out = play(&plugin, &Piece::default(), &[[0.25; 2]; 8], &[set]);
        assert_eq!(out, [[0.0; 2]; 8]);
        assert_eq!(plugin.save(LONG).unwrap(), state(&[(GAIN, 0.5)]));
        fs::remove_file(worker).unwrap();
    }
}

#[test]
fn the_editor_turns_gain_in_the_processor_and_reports_exactly_that() {
    common::edit_gain(start(&[]), false);
}

#[test]
fn an_unwritten_output_does_not_repeat_the_previous_piece() {
    let worker =
        Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("only-left-{}", std::process::id()));
    worker_that("export EXACT_ONLY_LEFT=1", &worker);
    let plugin = start_with(&worker, &[(GAIN, 1.0)]);
    let mut piece = Piece::default();
    let input = [[0.25, -0.5]; 256];
    assert_eq!(play(&plugin, &piece, &input, &[]), input);
    for (at, frames) in [(256, 256), (512, 57), (569, 480), (1_049, 1_024)] {
        piece.steady = at;
        let input = vec![[0.125, 0.75]; frames];
        let out = play(&plugin, &piece, &input, &[]);
        assert_eq!(out.iter().filter(|f| f[1] != 0.0).count(), 0);
        assert!(out.iter().all(|f| f[0].to_bits() == 0.125_f32.to_bits()));
    }
    fs::remove_file(worker).unwrap();
}

/// A second process may still hold the output descriptor after
/// command exit. A pipe would require that other process to exit too.
#[test]
fn concurrent_worker_checks_do_not_wait_for_the_last_writer() {
    use std::{
        env,
        io::{self, Write},
        os::fd::AsFd,
    };

    const CHILD: &str = "EXACT_TEST_CHILD_OUTPUT";
    if let Ok(message) = env::var(CHILD) {
        // A path lookup of /dev/fd/1 can fail transiently on macOS.
        // Ask the open descriptor itself. Keep the harness heading
        // outside the message, without truncating or seeking stdout.
        let fd = io::stdout().as_fd().try_clone_to_owned().unwrap();
        let mut out = fs::File::from(fd);
        assert!(out.metadata().unwrap().is_file());
        write!(out, "\0{message}").unwrap();
        std::process::exit(7);
    }
    let readers: Vec<_> = (0..8)
        .map(|index| {
            thread::spawn(move || {
                let message = format!("command {index}");
                let (status, text) = common::output(
                    Command::new(env::current_exe().unwrap())
                        .args([
                            "--exact",
                            "concurrent_worker_checks_do_not_wait_for_the_last_writer",
                            "--nocapture",
                        ])
                        .env(CHILD, &message),
                );
                assert_eq!(status.code(), Some(7));
                assert_eq!(text.split_once('\0').unwrap().1, message);
            })
        })
        .collect();
    for reader in readers {
        reader.join().unwrap();
    }
}
