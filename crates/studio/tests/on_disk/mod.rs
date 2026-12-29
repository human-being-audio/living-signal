//! Plugin state across saves, recovery, rack files and exports.

mod presets;
mod printing;
mod rates;
use std::{fs, path::PathBuf, time::Instant};

use project::open;

use super::*;

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        // The same scenario may run twice in one test process.
        let name = format!(
            "plugins-{name}-{}-{}",
            std::process::id(),
            project::Id::new()
        );
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).expect("a new folder");
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

#[test]
fn what_plugins_remember_is_saved_with_the_song_and_opened_again() {
    let folder = Folder::new("saving");
    let path = folder.0.join("jam.song");
    let (mut studio, _room, rack) = studio(bass());
    studio.act(add(half()));
    let number = rack.wanted()[0];
    studio.act(Command::SaveAs(path.clone()));
    assert!(!studio.is_unsaved());

    rack.say(Heard::Remembers(number, Memory::of(b"once")));
    studio.look();
    assert!(studio.is_unsaved());
    // It has been turned further since, and says so when it is asked.
    let last = Memory::of(b"twice");
    rack.inside().remembers.insert(number, last.clone());
    studio.act(Command::Save);
    assert!(!studio.is_unsaved());
    assert_eq!(studio.problem(), None);
    rack.say(Heard::Remembers(number, last.clone()));
    studio.look();
    assert!(!studio.is_unsaved(), "that is what was saved");

    studio.act(Command::Open(path));
    let wanted = rack.inside().wanted.clone();
    assert_eq!(wanted.len(), 1);
    assert_ne!(wanted[0].number, number, "it is another one now");
    assert_eq!(wanted[0].memory, Some(last));
    assert_eq!(wanted[0].id, "test.half");
    assert!(!studio.is_unsaved());
}

#[test]
fn saving_never_waits_for_a_plugin_that_does_not_answer() {
    let folder = Folder::new("silent");
    let path = folder.0.join("jam.song");
    let (mut studio, _room, rack) = studio(bass());
    studio.act(add(half()));
    let number = rack.wanted()[0];
    rack.say(Heard::Remembers(number, Memory::of(b"before")));
    rack.inside().silent.push(number);
    studio.look();
    studio.act(Command::SaveAs(path.clone()));
    assert_eq!(
        studio.problem(),
        Some("Half didn't answer, so it is saved as it was before")
    );
    assert!(!studio.is_unsaved(), "the rest is saved");
    let memories = open(&path).unwrap().project.plug_in(&mut 1);
    assert_eq!(memories[0].1, Memory::of(b"before"));
}

/// Saving can return to the window while the worker is still looking for sounds.
/// The library also reports the missing file when the window looks.
fn finish_reading(studio: &mut Studio) {
    let began = Instant::now();
    studio.look();
    while studio.reads() != 0 {
        assert!(began.elapsed() < Duration::from_secs(20), "never read");
        std::thread::sleep(Duration::from_millis(2));
        studio.look();
    }
}

#[test]
fn saving_names_both_the_missing_sound_and_the_unresponsive_plugin() {
    let folder = Folder::new("incomplete");
    let path = folder.0.join("jam.song");
    let mut song = bass();
    let sound = project::Sound::new("Hat.wav".as_ref(), "0".repeat(64), (48_000, 480, 2));
    song.clips[0].sounds.push(project::Cut {
        reading: project::Reading::new(sound.id, 0),
        ..project::Cut::default()
    });
    song.sounds.push(sound);
    let (mut studio, _room, rack) = studio(song);
    studio.act(add(half()));
    studio.act(Command::SaveAs(path));
    finish_reading(&mut studio);
    let missing = "Saved without some sounds: Hat: it isn't there any more";
    let unheard = "Sounds are missing: Hat: the file isn't there";
    assert_eq!(studio.problem(), Some(missing));
    assert_eq!(studio.problems().collect::<Vec<_>>(), [missing, unheard]);
    let number = rack.wanted()[0];
    rack.inside().silent.push(number);
    studio.act(Command::Save);
    finish_reading(&mut studio);
    let before = "Half didn't answer, so it is saved as it was before";
    assert_eq!(
        studio.problems().collect::<Vec<_>>(),
        [missing, before, unheard]
    );
}

/// Render the song, and return the loudest sample with what was said.
fn exported(studio: &mut Studio, folder: &Folder) -> (f32, Option<String>) {
    studio.act(Command::Export(folder.0.clone()));
    let began = Instant::now();
    while studio.exporting().is_some() {
        assert!(began.elapsed() < Duration::from_secs(30), "it never ends");
        std::thread::sleep(Duration::from_millis(5));
        studio.look();
    }
    let problem = studio.problem().map(str::to_owned);
    let Some(folder) = studio.exported() else {
        return (0.0, problem);
    };
    let bytes = fs::read(folder.join("Mix.wav")).expect("it was exported");
    let (samples, _) = bytes[58..].as_chunks();
    let samples = samples.iter().map(|&four| f32::from_le_bytes(four));
    (
        samples.fold(0.0, |peak, side| peak.max(side.abs())),
        problem,
    )
}

#[test]
fn an_export_has_plugins_of_its_own() {
    let folder = Folder::new("exporting");
    let mut song = bass();
    song.tracks[1].placements[0].length = common::q(8, 1);
    song.tracks[1].devices.push(half());
    let (mut studio, _room, rack) = studio(song);
    let number = rack.wanted()[0];
    let memory = Memory::of(b"loud");
    rack.say(Heard::Remembers(number, memory.clone()));
    studio.look();
    let offline = Pretend::default();
    rack.inside().offline = Some(offline.clone());

    offline.stop(number, "it crashed");
    let (dry, problem) = exported(&mut studio, &folder);
    assert_eq!(problem.unwrap(), "Exported without Half: it crashed");
    assert_eq!(offline.inside().wanted[0].memory, Some(memory));
    assert!(dry > 0.02);

    offline.start(number, 700);
    let (wet, problem) = exported(&mut studio, &folder);
    assert_eq!(problem, None);
    assert!(near(wet * 2.0, dry), "{wet} instead of half of {dry}");
}
