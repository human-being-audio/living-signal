//! The plugin of `plugin.rs` as a VST3, which has to do the same in every sample.
//! Only its settings are different: all of them go from 0 to 1.

// The worker opens VST3 bundles through Core Foundation. Other Unix workers
// exercise the refusal to scan or load a bundle in plugin.rs.
#![cfg(target_os = "macos")]

#[expect(dead_code, reason = "some of it is for the tests of CLAP")]
mod common;

use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};

use common::{
    FORGETFUL, GAIN, HARD, LATENCY, LET_GO, MODE, TROUBLE, TUNED, VST3_ID, exact_vst3, hand,
    is_there, vst3_state, worker_that,
};
use engine::{Frame, Piece, Place, Remote, Told, What};
use plugins::{Plugin, Report, Trouble, Wanted, scan};
use timing::Latency;

const WORKER: &str = env!("CARGO_BIN_EXE_plugin-worker");
const RATE: u32 = 48_000;
const LONG: Duration = Duration::from_secs(20);

fn start(set: &[(usize, f32)]) -> Plugin {
    start_with(Path::new(WORKER), Some(&vst3_state(set)))
}

fn start_with(worker: &Path, state: Option<&[u8]>) -> Plugin {
    let wanted = Wanted {
        path: &exact_vst3(),
        id: VST3_ID,
        rate: RATE,
        state,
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
fn a_bundle_says_what_plugins_it_has() {
    let found = scan(Path::new(WORKER), &exact_vst3(), LONG).unwrap();
    // The half that knows what can be set is no plugin of its own.
    assert_eq!(found.len(), 1);
    let found = &found[0];
    let about = [&found.id, &found.name, &found.vendor, &found.version];
    assert_eq!(about, [VST3_ID, "Exact", "Tests", "1.2.3"]);
    assert!(found.is_instrument);

    let nothing = Path::new("/there/is/nothing/here.vst3");
    let refused = scan(Path::new(WORKER), nothing, LONG).unwrap_err();
    assert_eq!(refused, Trouble::Refused("it could not be opened".into()));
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
    // All the way is a gain of 4, and an eighth of it is a half.
    let told = [(2, 1.0), (3, 0.125)].map(|(at, value)| Told {
        at,
        what: What::Set { setting: 0, value },
    });
    let out = play(&plugin, &Piece::default(), &[[0.25; 2]; 4], &told);
    assert_eq!(out, [[0.25; 2], [0.25; 2], [1.0; 2], [0.125; 2]]);
}

/// The plugin goes in a line from one value to the next, as this format has it.
/// We mean a jump every time, wherever the blocks begin.
#[test]
fn a_setting_jumps_on_its_own_frame_in_blocks_of_any_length() {
    // How far it is turned, and the gain that is.
    let steps = [
        (5_u32, 1.0, 4.0_f32),
        (6, 0.0, 0.0),
        (40, 0.5, 2.0),
        (90, 0.25, 1.0),
    ];
    let gain_at = |frame: u32| {
        let last = steps.iter().rev().find(|(at, ..)| *at <= frame);
        last.map_or(1.0, |(.., gain)| *gain)
    };
    let expected: Vec<Frame> = (0..100).map(|frame| [gain_at(frame); 2]).collect();
    for block in [1, 5, 6, 7, 32, 100] {
        let plugin = start(&[]);
        let mut out = vec![];
        for first in (0..100_u32).step_by(block) {
            let frames = first..(first + u32::try_from(block).unwrap()).min(100);
            let told = steps.iter().filter(|(at, ..)| frames.contains(at));
            let told = told.map(|&(at, value, _)| Told {
                at: at - first,
                what: What::Set { setting: 0, value },
            });
            let told: Vec<_> = told.collect();
            out.extend(play(
                &plugin,
                &Piece::default(),
                &vec![[1.0; 2]; frames.len()],
                &told,
            ));
        }
        assert_eq!(out, expected, "in blocks of {block}");
    }
}

/// Explicit jumps can be closer together than points on a ramp.
#[test]
fn one_setting_can_change_on_every_frame_of_a_full_block() {
    let plugin = start(&[]);
    let told: Vec<_> = (0..1_024)
        .map(|at| Told {
            at,
            what: What::Set {
                setting: 0,
                value: if at % 2 == 0 { 0.25 } else { 0.75 },
            },
        })
        .collect();
    let out = play(&plugin, &Piece::default(), &[[1.0; 2]; 1_024], &told);
    for (at, frame) in out.iter().enumerate() {
        let gain = if at % 2 == 0 { 1.0 } else { 3.0 };
        assert_eq!(*frame, [gain; 2], "frame {at}");
    }
}

/// It is somewhere else after that, and a jump begins there.
#[test]
fn a_setting_jumps_from_where_it_was_restored() {
    let mut plugin = start(&[(GAIN, 0.5)]);
    let state = plugin.save(LONG).expect("it remembers");
    let set = |at, value| Told {
        at,
        what: What::Set { setting: 0, value },
    };
    let heard = [[1.0; 2]; 4];
    let out = play(&plugin, &Piece::default(), &heard, &[set(1, 1.0)]);
    assert_eq!(out, [[0.5; 2], [4.0; 2], [4.0; 2], [4.0; 2]]);
    plugin.restore(&state, LONG).expect("it knows it");
    let out = play(&plugin, &Piece::default(), &heard, &[set(2, 1.0)]);
    assert_eq!(out, [[0.5; 2], [0.5; 2], [4.0; 2], [4.0; 2]]);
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

/// It holds a thousand frames back, and nothing else says so.
#[test]
fn a_plugin_that_has_a_tail_rests_after_it() {
    let plugin = start(&[(LATENCY, 1_000.0)]);
    let rests = |heard: &[Frame]| {
        play(&plugin, &Piece::default(), heard, &[]);
        plugin.link().rests()
    };
    assert!(!rests(&[[0.5; 2]; 10]));
    let silence = [[0.0; 2]; 330];
    // It is silent for 990 frames, and then comes what it heard. After that it
    // takes a thousand.
    let after: Vec<_> = (0..8).map(|_| rests(&silence)).collect();
    let expected = [false, false, false, false, false, false, false, true];
    assert_eq!(after, expected);
}

#[test]
fn a_plugin_says_what_can_be_set_and_what_to_remember() {
    let mut plugin = start(&[(GAIN, 2.0)]);
    let settings = &plugin.about().settings;
    let names: Vec<_> = settings
        .iter()
        .map(|setting| (setting.id, setting.name.as_str()))
        .collect();
    let all = [(0, "Gain"), (1, "Mode"), (2, "Latency"), (3, "Trouble")];
    assert_eq!(names, all);
    for setting in settings {
        assert_eq!([setting.least, setting.most], [0.0, 1.0]);
    }
    let gain = &settings[0];
    assert_eq!([gain.usual, gain.now], [0.25, 0.5]);
    let kinds = settings.iter();
    let kinds = kinds.map(|setting| (setting.group.as_str(), setting.steps));
    let expected = [("", 0), ("", 0), ("Rare", 0), ("Rare/Odd", 8)];
    assert_eq!(kinds.collect::<Vec<_>>(), expected);

    assert_eq!(plugin.save(LONG).unwrap(), vst3_state(&[(GAIN, 2.0)]));
    plugin.restore(&vst3_state(&[(GAIN, 3.0)]), LONG).unwrap();
    let out = play(&plugin, &Piece::default(), &[[1.0; 2]; 1], &[]);
    assert_eq!(out, [[3.0; 2]]);
    let mut lies = vst3_state(&[]);
    lies[..4].copy_from_slice(&1_000_u32.to_le_bytes());
    for wrong in [&[1, 2, 3][..], &lies] {
        let refused = plugin.restore(wrong, LONG).unwrap_err();
        let why = "it does not know what it remembered";
        assert_eq!(refused, Trouble::Refused(why.into()));
    }
    assert_eq!(plugin.news(), Ok(vec![]));
}

/// Only the plugin knows what its numbers mean. A unit stands apart in this format.
/// It says that it can't, and writes nothing. That is no reason to forget what it was
/// given or what it has said before.
#[test]
fn a_plugin_that_had_a_state_and_can_not_say_it_has_failed() {
    let failed = Trouble::Refused("it could not say what to remember".into());
    let mode = |value| Told {
        at: 0,
        what: What::Set { setting: 1, value },
    };
    let turn = |plugin: &Plugin, value| {
        play(plugin, &Piece::default(), &[[1.0; 2]], &[mode(value)]);
    };
    // One was given a state when it was loaded, and the other has only said one.
    let mut given = start(&[(MODE, 0.5)]);
    assert_eq!(given.save(LONG), Err(failed.clone()));
    let mut fresh = start_with(Path::new(WORKER), None);
    assert_eq!(fresh.save(LONG).unwrap(), vst3_state(&[]));
    turn(&fresh, 0.25);
    assert_eq!(fresh.save(LONG), Err(failed));
    // Both go on, and say it as soon as they can.
    for plugin in [&mut given, &mut fresh] {
        turn(plugin, 0.0);
        assert_eq!(plugin.save(LONG).unwrap(), vst3_state(&[]));
    }
}

/// It says the very same, but there has never been anything to lose.
#[test]
fn a_plugin_that_never_had_a_state_has_not_failed() {
    let worker = format!("forgetful-{}", std::process::id());
    let worker = Path::new(env!("CARGO_TARGET_TMPDIR")).join(worker);
    worker_that(FORGETFUL, &worker);
    let mut plugin = start_with(&worker, None);
    std::fs::remove_file(worker).expect("it runs already");
    for _ in 0..2 {
        // Nothing of the half that makes the sound, and what the other one has.
        assert_eq!(plugin.save(LONG).unwrap(), b"\0\0\0\0ctrl");
    }
}

#[test]
fn a_plugin_reads_its_settings_out_in_its_own_words() {
    let mut plugin = start(&[(GAIN, 2.0)]);
    let reads = [
        (0, None),
        (0, Some(0.375)),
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
        Some((0.5, "2.00 x")),
        Some((0.375, "1.50 x")),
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
    assert_eq!(means(0, "1.5"), Some(0.375));
    assert_eq!(means(0, "loud"), None);
    assert_eq!(means(0, "0\u{0}1"), None);
    assert_eq!(means(77, "1.5"), None);
}

#[test]
fn a_plugin_that_gets_later_says_so() {
    let mut plugin = start(&[]);
    // It can be 4,096 frames late at most.
    let set = What::Set {
        setting: 2,
        value: 64.0 / 4_096.0,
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

    // One that says "false" means nothing by it.
    let careless = start(&[(TROUBLE, 7.0)]);
    assert_eq!(play(&careless, &Piece::default(), &heard, &[]), heard);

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

/// Restoring settings between two blocks must leave the held note intact.
#[test]
fn live_restore_between_blocks_keeps_the_held_note() {
    let mut plugin = start(&[(MODE, TUNED)]);
    let piece = Piece::default();
    let start = Told {
        at: 0,
        what: What::NoteOn {
            key: 60,
            velocity: touch::Velocity::FULL,
            tuning: touch::Tuning::new(1 << 24),
        },
    };
    let silent = [[0.0; 2]; 64];
    let first = play(&plugin, &piece, &silent, &[start]);
    assert_eq!(first, [[0.5; 2]; 64]);
    plugin.restore(&vst3_state(&[(MODE, TUNED)]), LONG).unwrap();
    let next = play(
        &plugin,
        &piece,
        &silent,
        &[Told {
            at: 63,
            what: What::off(60),
        }],
    );
    assert_eq!(next[0], [0.5; 2]);
    assert_eq!(next[62], [0.5; 2]);
    assert_eq!(next[63], [0.0; 2]);
}

#[test]
fn only_offered_settings_can_be_automated() {
    for restore in [false, true] {
        let restricted = [(TROUBLE, 8.0)];
        let mut plugin = if restore {
            let mut plugin = start(&[]);
            plugin.restore(&vst3_state(&restricted), LONG).unwrap();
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
        assert_eq!(plugin.save(LONG).unwrap(), vst3_state(&[]));
    }
}

#[test]
fn a_control_voltage_bus_never_opens_as_sound() {
    for mode in [2.0, 1.0] {
        let state = vst3_state(&[(TROUBLE, 8.0), (MODE, mode)]);
        let wanted = Wanted {
            path: &exact_vst3(),
            id: VST3_ID,
            rate: RATE,
            state: Some(&state),
            offline: true,
        };
        let error = Plugin::start(Path::new(WORKER), &wanted, LONG).err();
        assert!(
            matches!(error, Some(Trouble::Refused(ref why)) if why.contains("control voltage")),
            "{error:?}"
        );
    }
    let mut running = start(&[]);
    let changed = vst3_state(&[(TROUBLE, 8.0), (MODE, 2.0)]);
    let result = running.restore(&changed, LONG);
    assert!(
        matches!(result, Err(Trouble::Refused(ref why)) if why.contains("control voltage")),
        "{result:?}"
    );
    // When it is on the unused sidechain, the main pair still works.
    let plugin = start(&[(TROUBLE, 8.0)]);
    let heard = [[0.25; 2]; 8];
    assert_eq!(play(&plugin, &Piece::default(), &heard, &[]), heard);
}

#[test]
fn the_editor_turns_gain_in_the_processor_and_reports_exactly_that() {
    common::edit_gain(start(&[]), true);
}

#[test]
fn the_first_read_after_a_block_includes_its_last_change() {
    let mut plugin = start(&[]);
    let piece = Piece::default();
    let input = [[0.25; 2]; 64];
    // Different amounts of music can go by while the controller
    // waits for another question. There is no second read or retry.
    for pieces in [0, 1, 8, 32, 128, 256] {
        for (value, sample) in [(0.75, 0.75_f32), (0.125, 0.125)] {
            for _ in 0..pieces {
                play(&plugin, &piece, &input, &[]);
            }
            let told = Told {
                at: 63,
                what: What::Set { setting: 0, value },
            };
            let out = play(&plugin, &piece, &input, &[told]);
            let read = plugin.read(&[(0, None)], LONG).unwrap();
            assert_eq!(out[63], [sample; 2]);
            assert_eq!(
                read[0].as_ref().unwrap().value.to_bits(),
                value.to_bits(),
                "after {pieces} pieces"
            );
        }
    }
}
