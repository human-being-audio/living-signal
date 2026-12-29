//! Songs that play through plugins in processes of their own.

// Only Unix has a line to a plugin's process so far. `plugins` tests that others say so.
#![cfg(unix)]

#[expect(dead_code, reason = "some of it is for the tests of one format")]
#[path = "../common/mod.rs"]
mod common;
mod exports;
mod folder;
use folder::Folder;
mod ports;
mod presets;

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command as Program,
    thread,
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
use common::{FORGETFUL, VST3_ID, exact_vst3, vst3_state, worker_that};
use common::{GAIN, HARD, ID, LATENCY, LET_GO, MODE, TROUBLE, TUNED, exact, state};
use project::{
    Address, Chain, Clip, Control, Device, Edit, Format, Memory, Note, Placement, Project, Step,
    Track, open,
};
use rack::{Library, Plugins};
use serde_json::json;
use studio::{Command, Condition, Midi, Rack, Rehearsal, Studio, Wanted};
use timing::Quarters;
use touch::{Tuning, Velocity};

const WORKER: &str = env!("CARGO_BIN_EXE_plugin-worker");
const LONG: Duration = Duration::from_secs(20);

fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let began = Instant::now();
    while !is_so() {
        assert!(began.elapsed() < LONG, "it never came to this: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn settled(library: &Library) -> Vec<(PathBuf, String)> {
    until("it has looked everywhere", || !library.is_looking());
    library.given_up()
}

#[test]
fn a_library_finds_plugins_and_gives_up_what_is_none() {
    let folder = Folder::new("library").with_plugin();
    let broken = folder.0.join("Plugins/Broken.clap");
    fs::write(&broken, "this is no plugin").unwrap();
    fs::write(folder.0.join("Plugins/readme.txt"), "nor is this").unwrap();
    let library = folder.library();
    let why = "it could not be opened".to_owned();
    assert_eq!(settled(&library), [(broken.clone(), why.clone())]);
    let studio = studio_with(Project::default(), &library).0;
    let found = studio.plugins();
    let found = found
        .iter()
        .map(|one| (one.format, one.id.as_str(), one.name.as_str()));
    let expected = [
        (Format::Clap, ID, "Exact"),
        #[cfg(target_os = "macos")]
        (Format::Vst3, VST3_ID, "Exact"),
    ];
    assert_eq!(found.collect::<Vec<_>>(), expected);
    assert!(studio.plugins().iter().all(|one| one.is_instrument));

    // The next time it knows them already. Only what has changed is opened.
    let notes = folder.0.join("notes.json");
    let changed = fs::read_to_string(&notes)
        .unwrap()
        .replace("Exact\"", "Known\"");
    fs::write(&notes, changed.replace(&why, "it crashed")).unwrap();
    let library = folder.library();
    assert_eq!(settled(&library), [(broken.clone(), "it crashed".into())]);
    let studio = studio_with(Project::default(), &library).0;
    assert_eq!(studio.plugins()[0].name, "Known");
    library.look_again(true);
    assert_eq!(
        settled(&library),
        [(broken.clone(), why)],
        "it is tried again"
    );
    fs::remove_file(broken).unwrap();
    library.look_again(false);
    assert_eq!(settled(&library), []);
}

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

/// One track with a bass that never stops, and whatever comes after it.
fn song(devices: Vec<Device>) -> Project {
    let bass = Device::new("bass", serde_json::Map::new());
    let note = |at, key| Note {
        at: q(at, 1),
        length: q(1, 1),
        key,
        ..Note::default()
    };
    Project {
        name: "Low".into(),
        speed: q(120, 1),
        clips: vec![Clip {
            length: q(4, 1),
            notes: vec![note(0, 29), note(1, 32), note(2, 29), note(3, 36)],
            ..Clip::default()
        }]
        .into(),
        tracks: vec![Track {
            name: "Bass".into(),
            placements: vec![Placement {
                clip: 0,
                at: q(0, 1),
                length: q(4, 1),
                offset: q(0, 1),
                ..Placement::default()
            }],
            devices: [bass].into_iter().chain(devices).collect(),
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    }
}

/// The test plugin as a song has it, set up like this.
fn plugin(set: &[(usize, f32)]) -> Device {
    written(
        Device::plugin(Format::Clap, ID, "Exact", false),
        &state(set),
    )
}

/// The same one as a VST3.
#[cfg(target_os = "macos")]
fn vst3(set: &[(usize, f32)]) -> Device {
    let device = Device::plugin(Format::Vst3, VST3_ID, "Exact", false);
    written(device, &vst3_state(set))
}

/// The instrument in every format this worker can load.
fn instruments(set: &[(usize, f32)]) -> impl IntoIterator<Item = Device> {
    [
        written(Device::plugin(Format::Clap, ID, "Exact", true), &state(set)),
        #[cfg(target_os = "macos")]
        written(
            Device::plugin(Format::Vst3, VST3_ID, "Exact", true),
            &vst3_state(set),
        ),
    ]
}

/// This is how a song writes down what a plugin remembers.
fn written(mut device: Device, state: &[u8]) -> Device {
    device
        .settings
        .insert("state".into(), encoded(state).into());
    device
}

fn encoded(bytes: &[u8]) -> String {
    const LETTERS: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for part in bytes.chunks(3) {
        let at = |index: usize| u32::from(part.get(index).copied().unwrap_or(0));
        let all = at(0) << 16 | at(1) << 8 | at(2);
        for place in 0..4 {
            let letter = LETTERS[(all >> (18 - 6 * place) & 63) as usize];
            let is_there = place <= part.len();
            text.push(if is_there { letter.into() } else { '=' });
        }
    }
    text
}

fn studio_with(song: Project, library: &Library) -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    let plugins = Plugins::new(library.clone());
    let studio = Studio::new(song, Box::new(room.clone())).with(Box::new(plugins));
    (studio, room)
}

/// Let some time pass for the song, and see what became of it.
fn wait(studio: &mut Studio, room: &Rehearsal) {
    room.wait(480);
    studio.look();
}

fn until_it_is(studio: &mut Studio, room: &Rehearsal, wanted: &Condition) {
    until(&format!("{wanted:?}"), || {
        wait(studio, room);
        studio.condition(0, 1).as_ref() == Some(wanted)
    });
}

fn export(studio: &mut Studio, folder: &Path, warning: Option<&str>) -> Vec<u8> {
    studio.act(Command::Export(folder.to_owned()));
    until("the export is over", || {
        studio.look();
        studio.exporting().is_none()
    });
    assert_eq!(studio.problem(), warning);
    let into = studio.exported().expect("it went somewhere");
    fs::read(into.join("Mix.wav")).expect("it was exported")
}

/// The left side of a file that was exported.
fn left(wav: &[u8]) -> Vec<f32> {
    let data = wav.windows(4).position(|four| four == b"data");
    let sound = &wav[data.expect("it has sound") + 8..];
    let frames = sound.as_chunks::<8>().0.iter();
    let left = |&[a, b, c, d, ..]: &[u8; 8]| f32::from_le_bytes([a, b, c, d]);
    frames.map(left).collect()
}

/// From the file of a song into a plugin in another process, and out again: what an
/// instrument was told of every note is what the file says.
#[test]
fn a_song_tells_its_instrument_how_each_note_is_played() {
    let folder = Folder::new("touch").with_plugin();
    let library = folder.library();
    // A beat is 24,000 frames.
    let note = |at, velocity, release, tuning| Note {
        at: q(at, 1),
        length: q(1, 2),
        key: 60,
        velocity: Velocity::new(velocity),
        release: Velocity::new(release),
        tuning: Tuning::new(tuning),
        ..Note::default()
    };
    let notes = vec![
        note(0, 65_535, 0, 1 << 24),
        note(1, 13_107, 26_214, 0),
        note(2, 52_428, 65_535, -(1 << 23)),
        note(3, 1, 13_107, 0),
    ];
    // What is said in the middle of each note, and after it.
    let least = 1.0 / 65_535.0;
    for (mode, expected) in [
        (HARD, [[1.0, 0.0], [0.2, 0.0], [0.8, 0.0], [least, 0.0]]),
        (LET_GO, [[0.0, 0.0], [0.0, 0.4], [0.4, 1.0], [1.0, 0.2]]),
        (TUNED, [[0.5, 0.0], [0.0, 0.0], [-0.25, 0.0], [0.0, 0.0]]),
    ] {
        for instrument in instruments(&[(MODE, mode)]) {
            let mut song = song(vec![]);
            song.tracks[0].devices = vec![instrument];
            song.clips[0].notes.clone_from(&notes);
            let song = Project::from_text(&song.to_text()).unwrap();
            let (mut studio, _) = studio_with(song, &library);
            // This mode keeps reporting the final release of 0.2 indefinitely.
            let warning = matches!(mode, LET_GO).then_some("Export tail cut short");
            let sound = left(&export(&mut studio, &folder.0, warning));
            let said =
                [0, 1, 2, 3].map(|beat| [6_000, 18_000].map(|frame| sound[beat * 24_000 + frame]));
            assert_eq!(said, expected, "{mode}");
        }
    }
}

/// From the file of a song into a plugin in another process: a lane turns the
/// plugin's own setting, on the very frame, in both formats.
#[test]
fn a_song_turns_a_setting_of_a_plugin_on_the_frames_of_its_lane() {
    let folder = Folder::new("lanes").with_plugin();
    let library = folder.library();
    let bass = left(&export(
        &mut studio_with(song(vec![]), &library).0,
        &folder.0,
        None,
    ));
    // The gain on every frame, where a beat is 24,000 of them. A line is followed
    // every 64.
    let gain_at = |frame: usize| match frame {
        0..24_000 => 1.0,
        24_000..48_000 => 0.25,
        48_000..72_000 => {
            let there = u32::try_from(frame / 64 * 64 - 48_000).unwrap();
            0.25 + 1.75 * f64::from(there) / 24_000.0
        }
        72_000..84_000 => 0.0,
        _ => 2.0,
    };
    // One counts up to 4, and the other from 0 to 1.
    let gains = [
        (plugin(&[]), 1.0),
        #[cfg(target_os = "macos")]
        (vst3(&[]), 4.0),
    ];
    for (device, most) in gains {
        for late in [0, 1_000] {
            let ahead = json!({ "frames": late });
            let ahead = Device::new("lookahead", ahead.as_object().unwrap().clone());
            let mut song = song(vec![ahead, device.clone()]);
            song.controls = vec![Control {
                turns: Address::new(song.tracks[0].devices[2].id, 0),
                steps: vec![
                    Step::new(q(1, 1), 0.25 / most),
                    Step::line(q(2, 1), 0.25 / most),
                    Step::new(q(3, 1), 2.0 / most),
                    Step::new(q(3, 1), 0.0),
                    Step::new(q(7, 2), 2.0 / most),
                ],
                ..Control::default()
            }];
            let song = Project::from_text(&song.to_text()).unwrap();
            let (mut studio, _) = studio_with(song, &library);
            let sound = left(&export(&mut studio, &folder.0, None));
            // What is louder takes a few frames longer to fade away.
            assert!(sound.len().min(bass.len()) > 96_000);
            for (frame, (heard, bass)) in sound.iter().zip(&bass).enumerate() {
                let expected = f64::from(*bass) * gain_at(frame);
                let apart = (f64::from(*heard) - expected).abs();
                assert!(apart < 1e-6, "{heard}, not {expected}, on frame {frame}");
            }
        }
    }
}

/// A plugin that somebody else wrote says what can be turned, in its own words, and a
/// song starts from where it is.
#[test]
fn a_setting_is_found_by_name_and_automated_from_where_it_is() {
    let folder = Folder::new("settings").with_plugin();
    let library = folder.library();
    settled(&library);
    let settings = [
        (plugin(&[(GAIN, 2.0)]), 2.0, 3.0, ["2.00", "3.00"]),
        #[cfg(target_os = "macos")]
        (vst3(&[(GAIN, 2.0)]), 0.5, 0.75, ["2.00 x", "3.00 x"]),
    ];
    for (device, now, louder, words) in settings {
        let (mut studio, room) = studio_with(song(vec![device]), &library);
        assert_eq!(studio.settings(0, 1).len(), 0, "it has only just begun");
        studio.act(Command::Play);
        until_it_is(&mut studio, &room, &Condition::Running);
        let settings = studio.settings(0, 1);
        let names = settings.iter().map(|setting| setting.name.as_str());
        let names: Vec<_> = names.collect();
        assert_eq!(names, ["Gain", "Mode", "Latency", "Trouble"]);
        assert_eq!(settings[3].group, "Rare/Odd");
        let automate = Command::Automate {
            track: 0,
            device: 1,
            setting: settings[0].id,
        };
        // On a busy computer it can take a few tries until it says so in time.
        until("it says where it is", || {
            studio.act(automate.clone());
            !studio.project().controls.is_empty()
        });
        let control = &studio.project().controls[0];
        assert_eq!(control.name, "Gain");
        assert_eq!(control.steps, [Step::line(q(0, 1), now)]);
        // What it calls a value takes a moment, and nobody waits for it.
        for (value, words) in [now, louder].into_iter().zip(words) {
            until(words, || {
                wait(&mut studio, &room);
                studio.control_words(0, value) == words
            });
        }
        // It is heard once the devices know of it.
        studio.act(Command::Turn {
            control: 0,
            value: 0.0,
        });
        drop(room.heard());
        until("silence", || {
            wait(&mut studio, &room);
            let heard = room.heard();
            !heard.is_empty() && heard.iter().flatten().all(|&side| side == 0.0)
        });
    }
}

#[test]
fn a_plugin_that_is_killed_comes_back_once_by_itself() {
    let folder = Folder::new("killing").with_plugin();
    let (mut studio, room) = studio_with(song(vec![plugin(&[(LATENCY, 64.0)])]), &folder.library());
    studio.act(Command::Play);
    // The worker publishes its condition first. Only after Studio
    // hears about it does the playing chain include its latency.
    let running = |studio: &mut Studio| {
        until("Exact is running and delays the song by 64 frames", || {
            wait(studio, &room);
            studio.condition(0, 1) == Some(Condition::Running) && studio.latency().get() == 64
        });
    };
    running(&mut studio);
    for (again, says) in [
        (true, "Exact stopped and is starting again: it crashed"),
        (false, "Exact stopped: it crashed"),
    ] {
        let [worker] = &folder.workers()[..] else {
            panic!("there is one: {:?}", folder.workers());
        };
        assert!(
            Program::new("kill")
                .args(["-9", worker])
                .status()
                .unwrap()
                .success()
        );
        until("somebody noticed", || {
            wait(&mut studio, &room);
            studio.problem().is_some()
        });
        assert_eq!(studio.problem(), Some(says));
        assert!(studio.is_playing());
        studio.act(Command::Dismiss);
        if again {
            running(&mut studio);
        }
    }
    let stopped = Condition::Stopped("it crashed".into());
    assert_eq!(studio.condition(0, 1).as_ref(), Some(&stopped));
    until("the stopped plugin adds no latency", || {
        wait(&mut studio, &room);
        studio.condition(0, 1).as_ref() == Some(&stopped) && studio.latency().get() == 0
    });
    studio.act(Command::StartAgain {
        track: 0,
        device: 1,
    });
    running(&mut studio);
}

/// An instrument in a process of its own, with nothing on the Arrangement. It
/// sounds for as long as a key is down.
#[test]
fn an_instrument_is_played_by_hand_and_comes_back_while_the_song_is_stopped() {
    let folder = Folder::new("resting").with_plugin();
    let library = folder.library();
    let settings = [(MODE, 1.0), (LATENCY, 64.0)];
    for device in instruments(&settings) {
        let mut alone = song(vec![]);
        alone.tracks[0].devices = vec![device];
        alone.tracks[0].placements.clear();
        let (mut studio, room) = studio_with(alone, &library);
        let runs = |studio: &mut Studio| {
            until("it runs", || {
                wait(studio, &room);
                studio.condition(0, 0) == Some(Condition::Running)
            });
        };
        // The master rounds off 64/127 a little.
        let is_loud = || room.heard().iter().any(|frame| frame[0] > 0.4);
        runs(&mut studio);
        studio.act(Command::PlayOn(Some(0)));
        let (keys, key) = (studio.controller(), 64);
        for is_killed in [false, true] {
            if is_killed {
                let [worker] = &folder.workers()[..] else {
                    panic!("there is one: {:?}", folder.workers());
                };
                let killed = Program::new("kill").args(["-9", worker]).status();
                assert!(killed.unwrap().success());
                until("somebody noticed", || {
                    wait(&mut studio, &room);
                    studio.problem().is_some()
                });
                let says = "Exact stopped and is starting again: it crashed";
                assert_eq!(studio.problem(), Some(says));
                studio.act(Command::Dismiss);
                runs(&mut studio);
            }
            assert!(!is_loud());
            until("the key is heard", || {
                keys.say(Midi::NoteOn {
                    channel: 0,
                    key,
                    velocity: Velocity::from_7_bits(100),
                });
                (0..20).for_each(|_| wait(&mut studio, &room));
                is_loud()
            });
            keys.say(Midi::NoteOff {
                channel: 0,
                key,
                velocity: Velocity::NONE,
            });
            until("it can be left alone", || {
                wait(&mut studio, &room);
                !studio.is_sounding()
            });
            drop(room.heard());
        }
        assert!(!studio.is_playing());
        assert_eq!(studio.problem(), None);
        drop((studio, room, keys));
        until("its process is gone", || folder.workers().is_empty());
    }
}

#[test]
fn a_plugin_runs_until_nobody_hears_it_and_can_come_back() {
    let folder = Folder::new("leaving").with_plugin();
    let (mut studio, room) = studio_with(song(vec![plugin(&[])]), &folder.library());
    studio.act(Command::Play);
    until_it_is(&mut studio, &room, &Condition::Running);
    until("the engine has it", || {
        wait(&mut studio, &room);
        studio.now().is_some_and(|now| now.position > q(2, 1))
    });
    let running = folder.workers();
    let change = Chain::Remove(1);
    studio.act(Command::Edit(Edit::Chain { track: 0, change }));
    studio.look();
    thread::sleep(Duration::from_millis(300));
    assert_eq!(
        folder.workers(),
        running,
        "the song has not changed over yet"
    );
    studio.act(Command::Undo);
    until_it_is(&mut studio, &room, &Condition::Running);
    assert_eq!(folder.workers(), running, "it was still there");

    let change = Chain::Remove(1);
    studio.act(Command::Edit(Edit::Chain { track: 0, change }));
    until("its process is gone", || {
        wait(&mut studio, &room);
        folder.workers().is_empty()
    });
    studio.act(Command::Undo);
    until_it_is(&mut studio, &room, &Condition::Running);
    assert_eq!(studio.problem(), None);
}

#[test]
fn a_plugin_that_refuses_to_save_keeps_its_old_state_and_is_named() {
    let folder = Folder::new("refusal").with_plugin();
    let library = folder.library();
    let settings = [(MODE, 0.5), (GAIN, 2.0)];
    let kinds = [
        (plugin(&settings), state(&settings)),
        #[cfg(target_os = "macos")]
        (vst3(&settings), vst3_state(&settings)),
    ];
    for (device, before) in kinds {
        let (mut studio, room) = studio_with(song(vec![device]), &library);
        until_it_is(&mut studio, &room, &Condition::Running);
        let path = folder.0.join("refusal.song");
        studio.act(Command::SaveAs(path.clone()));
        let memories = open(&path).unwrap().project.plug_in(&mut 1);
        assert_eq!(memories[0].1, Memory::of(&before));
        assert_eq!(
            studio.problem(),
            Some("Exact didn't answer, so it is saved as it was before")
        );
        assert_eq!(studio.condition(0, 1), Some(Condition::Running));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn a_plugin_that_never_had_a_state_is_saved_without_a_word() {
    let folder = Folder::new("forgetful").with_plugin();
    worker_that(FORGETFUL, &folder.0.join("plugin-worker"));
    let device = Device::plugin(Format::Vst3, VST3_ID, "Exact", false);
    let (mut studio, room) = studio_with(song(vec![device]), &folder.library());
    until_it_is(&mut studio, &room, &Condition::Running);
    studio.act(Command::SaveAs(folder.0.join("forgetful.song")));
    assert_eq!(studio.problem(), None);
    assert!(!studio.is_unsaved());
}

#[test]
fn a_plugin_that_hangs_holds_up_neither_the_song_nor_saving() {
    let folder = Folder::new("hanging").with_plugin();
    let hangs = song(vec![plugin(&[(TROUBLE, 2.0)])]);
    let (mut studio, room) = studio_with(hangs, &folder.library());
    until_it_is(&mut studio, &room, &Condition::Running);
    studio.act(Command::Play);
    let began = Instant::now();
    for _ in 0..200 {
        wait(&mut studio, &room);
    }
    // Two seconds of sound. The first block or two waited for it.
    assert!(began.elapsed() < Duration::from_secs(2));
    assert!(studio.now().unwrap().position > q(2, 1), "it plays on");
    let path = folder.0.join("low.song");
    studio.act(Command::SaveAs(path.clone()));
    assert!(!studio.is_unsaved());
    let memories = open(&path).unwrap().project.plug_in(&mut 1);
    assert_eq!(memories[0].1, Memory::of(&state(&[(TROUBLE, 2.0)])));
    until("it was given up", || {
        wait(&mut studio, &room);
        studio
            .problem()
            .is_some_and(|problem| problem.contains("it stopped responding"))
    });
}

#[test]
fn a_missing_plugin_is_not_waited_for_and_can_name_values_when_it_arrives() {
    let folder = Folder::new("absent");
    let library = folder.library();
    let mut plugins = Plugins::new(library.clone());
    plugins.run(vec![Wanted {
        number: 1,
        patch: project::Patch::default(),
        format: Format::Clap,
        id: ID.into(),
        rate: 48_000,
        memory: None,
    }]);
    until("it is missing", || {
        plugins.condition(1) == Condition::Missing
    });
    let began = Instant::now();
    let timeout = Duration::from_secs(1);
    assert_eq!(plugins.value(1, 0, timeout), None);
    assert_eq!(plugins.understand(1, 0, "1.5", timeout), None);
    assert!(began.elapsed() < timeout);
    assert_eq!(plugins.words(1, 0, 1.5), None);

    let _folder = folder.with_plugin();
    library.look_again(false);
    until("the value is named", || {
        plugins.words(1, 0, 1.5).as_deref() == Some("1.50")
    });
}

#[test]
fn a_plugin_that_turns_up_later_is_used_from_then_on() {
    let folder = Folder::new("later");
    let library = folder.library();
    let (mut studio, room) = studio_with(song(vec![plugin(&[])]), &library);
    until_it_is(&mut studio, &room, &Condition::Missing);
    assert_eq!(settled(&library), []);
    let folder = folder.with_plugin();
    library.look_again(false);
    until_it_is(&mut studio, &room, &Condition::Running);
    drop(folder);
}
