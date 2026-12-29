//! Exports through plugins, and what becomes of those that fail.

use std::{fs, path::Path, thread, time::Duration};

use project::{Address, Control, Device, Step};
use serde_json::json;
use studio::{Command, Condition, Studio};

#[cfg(target_os = "macos")]
use crate::vst3;
use crate::{
    Folder,
    common::{GAIN, LATENCY, TROUBLE, worker_that},
    export, left, plugin, q, settled, song, studio_with, until, until_it_is, wait,
};

/// The test plugin only delays, and says by how much. So the song has to come
/// out as it would without it, to the last bit.
#[test]
fn a_song_is_exported_through_a_plugin_to_the_last_bit() {
    let folder = Folder::new("export").with_plugin();
    let library = folder.library();
    let device = Device::new(
        "lookahead",
        json!({"frames": 700}).as_object().unwrap().clone(),
    );
    let (mut without, _) = studio_with(song(vec![device]), &library);
    let expected = export(&mut without, &folder.0, None);
    let chains = [
        [plugin(&[(LATENCY, 700.0)]), plugin(&[])],
        #[cfg(target_os = "macos")]
        [vst3(&[(LATENCY, 700.0)]), vst3(&[])],
        #[cfg(target_os = "macos")]
        [plugin(&[(LATENCY, 300.0)]), vst3(&[(LATENCY, 400.0)])],
    ];
    for through in chains {
        let (mut studio, _) = studio_with(song(through.to_vec()), &library);
        let heard = export(&mut studio, &folder.0, None);
        assert!(heard.len() > 100_000 && heard.iter().any(|&byte| byte != 0));
        assert!(heard == expected, "it is something else");
    }
}

/// What an export says that came to nothing. Nothing is left of it either.
fn refused(studio: &mut Studio, into: &Path) -> String {
    fs::create_dir_all(into).expect("a folder");
    studio.act(Command::Export(into.to_owned()));
    until("the export is over", || {
        studio.look();
        studio.exporting().is_none()
    });
    assert_eq!(studio.exported(), None);
    assert_eq!(fs::read_dir(into).expect("it is there").count(), 0);
    studio.problem().expect("it says why").to_owned()
}

/// Silence that nobody has played would end up in the file, and nobody would know.
#[test]
fn an_export_stops_where_a_plugin_fails_and_says_which_and_where() {
    let folder = Folder::new("failing").with_plugin();
    let (library, into) = (folder.library(), folder.0.join("Exports"));
    // One counts its troubles up to 8, and the other from 0 to 1.
    let kinds = [
        (plugin(&[]), 1.0),
        #[cfg(target_os = "macos")]
        (vst3(&[]), 8.0),
    ];
    for (device, most) in kinds {
        // It says that it failed, or puts out something that is not a number.
        for trouble in [5.0, 3.0] {
            let ahead = json!({ "frames": 6_000 });
            let ahead = Device::new("lookahead", ahead.as_object().unwrap().clone());
            let mut song = song(vec![ahead, device.clone()]);
            song.controls = vec![Control {
                turns: Address::new(song.tracks[0].devices[2].id, 3),
                steps: vec![
                    Step::new(q(0, 1), 0.0),
                    // An eighth of a beat into the third sixteenth of beat 3.
                    Step::new(q(21, 8), trouble / most),
                ],
                ..Control::default()
            }];
            let (mut studio, _) = studio_with(song, &library);
            assert_eq!(
                refused(&mut studio, &into),
                "Nothing was exported: Exact on Bass failed at 1.3.3"
            );
        }
    }
    let mut mixed = song(vec![]);
    mixed.master.devices.push(plugin(&[(TROUBLE, 5.0)]));
    let (mut studio, _) = studio_with(mixed, &library);
    assert_eq!(
        refused(&mut studio, &into),
        "Nothing was exported: Exact on Mix failed at 1"
    );
}

/// Release even if the test fails, before the folder waits for the scan.
struct Pause<'a>(&'a Path);

impl Drop for Pause<'_> {
    fn drop(&mut self) {
        fs::remove_file(self.0).expect("resume the scan");
    }
}

/// Looking for plugins can take minutes, and nobody knows how long. So there is no
/// limit, but it says what it waits for and stops when somebody has had enough.
#[test]
fn an_export_says_which_plugins_it_waits_for_and_can_be_stopped_meanwhile() {
    let folder = Folder::new("waiting").with_plugin();
    // The initial list is itself news for the window. Start measuring
    // only once the scanner has that list and is waiting on the plugin.
    let waiting = folder.0.join("wait");
    fs::write(&waiting, []).unwrap();
    let pause = Pause(&waiting);
    worker_that(
        r#"here="${0%/*}"
: > "$here/scanning"
while [ -f "$here/wait" ]; do sleep 0.02; done"#,
        &folder.0.join("plugin-worker"),
    );
    let (library, into) = (folder.library(), folder.0.join("Exports"));
    until("the scan has begun", || folder.0.join("scanning").is_file());
    fs::create_dir(&into).unwrap();
    let one = plugin(&[]);
    for (devices, words) in [
        (vec![one.clone()], "Waiting for Exact"),
        (vec![one.clone(), one], "Waiting for Exact and 1 more"),
    ] {
        let (mut studio, _) = studio_with(song(devices), &library);
        studio.act(Command::Export(into.clone()));
        until(words, || {
            studio.look();
            studio.export_progress().as_deref() == Some(words)
        });
        // It can have said so right after the last look, and the next one notices.
        studio.look();
        // Whoever draws this has to know that it is something else now.
        let news = studio.news();
        thread::sleep(Duration::from_millis(100));
        studio.look();
        assert_eq!(studio.export_progress().as_deref(), Some(words));
        assert_eq!((studio.exporting(), studio.news()), (Some(0), news));
        studio.act(Command::StopExport);
        assert_eq!(studio.export_progress(), None);
    }
    thread::sleep(Duration::from_millis(100));
    let left = fs::read_dir(into).unwrap().count();
    assert_eq!(left, 0, "it never began");
    assert!(library.is_looking(), "all of this was before it was found");
    drop(pause);
}

#[test]
fn an_export_that_had_to_wait_is_like_any_other() {
    let folder = Folder::new("patient").with_plugin();
    let gain = [(GAIN, 0.5)];
    let library = folder.library();
    settled(&library);
    let (mut studio, _) = studio_with(song(vec![plugin(&gain)]), &library);
    let expected = export(&mut studio, &folder.0, None);

    // Every process takes a moment to begin, first to be found and then to be played.
    let slow = Folder::new("slow").with_plugin();
    worker_that("sleep 1", &slow.0.join("plugin-worker"));
    let (mut studio, _) = studio_with(song(vec![plugin(&gain)]), &slow.library());
    let news = studio.news();
    studio.act(Command::Export(slow.0.clone()));
    let mut said = vec![];
    until("the export is over", || {
        studio.look();
        said.extend(studio.export_progress());
        studio.exporting().is_none()
    });
    assert_eq!(studio.problem(), None);
    assert!(studio.news() >= news + 2, "it waited, and then it didn't");
    let waited = said.iter().filter(|words| *words == "Waiting for Exact");
    assert!(waited.count() > 10);
    let heard = fs::read(studio.exported().unwrap().join("Mix.wav")).unwrap();
    assert!(heard == expected, "it is something else");
}

/// Whoever looks after the plugin knows at once, so the export has nothing to wait for.
#[test]
fn an_export_ends_when_a_plugin_crashes_and_says_so() {
    let folder = Folder::new("crashing").with_plugin();
    let mut song = song(vec![plugin(&[])]);
    song.controls = vec![Control {
        turns: Address::new(song.tracks[0].devices[1].id, 3),
        steps: vec![Step::new(q(0, 1), 0.0), Step::new(q(21, 8), 1.0)],
        ..Control::default()
    }];
    let (mut studio, _) = studio_with(song, &folder.library());
    assert_eq!(
        refused(&mut studio, &folder.0.join("Exports")),
        "Nothing was exported: Exact on Bass failed at 1.3.3: it crashed"
    );
}

#[test]
fn a_plugin_that_is_silent_or_has_no_output_does_not_stop_an_export() {
    let folder = Folder::new("silent").with_plugin();
    let library = folder.library();
    let silent = [(GAIN, 0.0), (TROUBLE, 6.0)];
    let silent = silent.into_iter().flat_map(|set| {
        [
            plugin(&[set]),
            #[cfg(target_os = "macos")]
            vst3(&[set]),
        ]
    });
    for device in silent {
        let (mut studio, _) = studio_with(song(vec![device]), &library);
        let sound = left(&export(&mut studio, &folder.0, None));
        assert_eq!(sound.len(), 96_000, "it is as long as the song");
        assert!(sound.iter().all(|&side| side == 0.0));
    }
}

/// A plugin may want to be started again at any time. Nobody hears an export, so it
/// can wait for that.
#[test]
fn an_export_waits_for_a_plugin_that_is_started_again() {
    let folder = Folder::new("restarting").with_plugin();
    let library = folder.library();
    let (mut without, _) = studio_with(song(vec![]), &library);
    let expected = export(&mut without, &folder.0, None);
    let mut song = song(vec![plugin(&[])]);
    let part = song.tracks[0].devices[1].id;
    let turns = |setting: u32, steps| Control {
        turns: Address::new(part, setting),
        steps,
        ..Control::default()
    };
    // It counts whole frames, but wants to start again whenever its latency changes at
    // all. Until beat 3 it takes 20 ms for every block, so that this comes in between.
    let latency = (0..8).map(|step| Step::new(q(step, 4), f64::from(step % 2 == 1) / 2.0));
    song.controls = vec![
        turns(2, latency.collect()),
        turns(3, vec![Step::new(q(0, 1), 4.0), Step::new(q(2, 1), 0.0)]),
    ];
    let (mut studio, _) = studio_with(song, &library);
    let heard = export(&mut studio, &folder.0, None);
    assert!(heard == expected, "some of it is missing");
}

/// On stage there is nothing better than silence.
#[test]
fn a_plugin_that_fails_is_silent_in_a_song_that_plays_on() {
    let folder = Folder::new("quiet").with_plugin();
    let fails = song(vec![plugin(&[(TROUBLE, 5.0)])]);
    let (mut studio, room) = studio_with(fails, &folder.library());
    studio.act(Command::Play);
    until_it_is(&mut studio, &room, &Condition::Running);
    drop(room.heard());
    until("silence", || {
        wait(&mut studio, &room);
        let heard = room.heard();
        !heard.is_empty() && heard.iter().flatten().all(|&side| side == 0.0)
    });
    assert!(studio.is_playing());
    assert_eq!(studio.condition(0, 1), Some(Condition::Running));
    assert_eq!(studio.problem(), None);
}

#[test]
fn a_snapshot_for_export_leaves_the_song_notification_for_save() {
    use project::{Format, Memory};
    use rack::Plugins;
    use studio::{Heard, Rack, Wanted};

    use crate::{
        LONG,
        common::{ID, state},
    };

    let folder = Folder::new("snapshot").with_plugin();
    let mut plugins = Plugins::new(folder.library());
    let memory = Memory::of(&state(&[(GAIN, 0.25)]));
    plugins.run(vec![Wanted {
        number: 1,
        patch: project::Patch::default(),
        format: Format::Clap,
        id: ID.into(),
        rate: 48_000,
        memory: Some(memory.clone()),
    }]);
    until("it is running", || {
        plugins.condition(1) == Condition::Running
    });
    let _initial = plugins.news();
    let notified = |item: &Heard| matches!(item, Heard::Remembers(1, given) if *given == memory);
    let expected = (vec![(1, memory.clone())], vec![]);
    assert_eq!(plugins.snapshot(LONG), expected);
    assert!(!plugins.news().iter().any(notified));
    assert_eq!(plugins.recall(LONG), expected);
    assert!(plugins.news().iter().any(notified));
}
