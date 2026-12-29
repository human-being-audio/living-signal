//! Sounds from files, from the moment that somebody drops one until it is opened again.
//! `WebAssembly` has no files to try this on.
#![cfg(not(target_family = "wasm"))]

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use headless::Frame;
use project::{Edit, Onto, Project, Row, Slot, Track, Vault};
use studio::{Command, Reading, Rehearsal, Studio};
use timing::Quarters;

const RATE: u32 = Rehearsal::SAMPLE_RATE;

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("sounds-{name}-{}", project::Id::new());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).expect("a folder");
        Self(folder)
    }

    /// Take only what is on disk before Stop.
    fn snapshot(&self, snapshot: &Self) -> std::io::Result<()> {
        for entry in fs::read_dir(&self.0)? {
            let file = entry?;
            if file
                .path()
                .extension()
                .is_some_and(|ext| ext == "kept" || ext == "take")
            {
                fs::copy(file.path(), snapshot.0.join(file.file_name()))?;
            }
        }
        Ok(())
    }

    /// A file with noise in it, and what is in it.
    fn noise(&self, name: &str, seed: u32, frames: usize) -> (PathBuf, Vec<Frame>) {
        let mut state = seed;
        let mut side = || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            f32::from(u16::try_from(state >> 16).expect("16 bits")) / 131_072.0 - 0.2
        };
        let noise: Vec<_> = (0..frames).map(|_| [side(), side()]).collect();
        let path = self.0.join(name);
        fs::write(&path, sound::write(RATE, &noise)).expect("there is room");
        (path, noise)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

/// Two tracks and a scene, with nothing in them, at 120 beats in a minute.
fn empty() -> Project {
    Project {
        name: "Empty".into(),
        tracks: vec![Track::default(), Track::default()].into(),
        scenes: vec![Row::default()].into(),
        ..Project::default()
    }
}

fn studio(project: Project) -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    (Studio::new(project, Box::new(room.clone())), room)
}

/// Look until every file has been read.
fn read(studio: &mut Studio) {
    let began = Instant::now();
    loop {
        studio.look();
        if studio.reads() == 0 {
            return;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "never read");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn add(studio: &mut Studio, path: &Path, onto: Onto) {
    let path = path.to_owned();
    studio.act(Command::AddSound { path, onto });
    read(studio);
}

/// Let a second pass, in steps like those of the window.
fn second(studio: &mut Studio, room: &Rehearsal) {
    for _ in 0..50 {
        room.wait(960);
        studio.look();
    }
}

/// Where in what was heard some frames are, one for one.
fn find(heard: &[Frame], frames: &[Frame]) -> Option<usize> {
    heard.windows(frames.len()).position(|some| some == frames)
}

const START: Onto = Onto::At {
    track: 0,
    at: Quarters::ZERO,
};

#[test]
fn a_file_that_is_dropped_on_the_arrangement_is_heard_as_it_is() {
    let folder = Folder::new("dropped");
    let (path, noise) = folder.noise("Vocal.wav", 1, 30_000);
    let (mut studio, room) = studio(empty());
    add(&mut studio, &path, START);
    assert_eq!(studio.problem(), None);
    assert_eq!(studio.undo_name(), Some("Add sound"));
    let cut = studio.project().clips[0].sounds[0].clone();
    assert!(
        matches!(studio.reading(&cut), Some(Reading::Ready(sound)) if sound.whole().unwrap() == noise)
    );
    studio.act(Command::Play);
    second(&mut studio, &room);
    assert!(find(&room.heard(), &noise).is_some());

    // Undone while it plays it is gone, and then it is there again without being read.
    studio.act(Command::Undo);
    second(&mut studio, &room);
    drop(room.heard());
    second(&mut studio, &room);
    let loudest = room.heard().into_iter().flatten().fold(0.0, f32::max);
    assert!(loudest <= 0.0, "{loudest}");
    studio.act(Command::Redo);
    assert_eq!(studio.reads(), 0);
    studio.act(Command::PlayFrom(q(0, 1)));
    second(&mut studio, &room);
    assert!(find(&room.heard(), &noise).is_some());
}

#[test]
fn a_file_that_is_dropped_on_a_slot_can_be_launched() {
    let folder = Folder::new("slot");
    let (path, noise) = folder.noise("Hit.wav", 2, 5_000);
    let (mut studio, room) = studio(empty());
    studio.act(Command::Play);
    second(&mut studio, &room);
    add(&mut studio, &path, Onto::Slot { track: 1, row: 0 });
    assert_eq!(studio.project().scenes[0].slots[1], Slot::Clip(0));
    let scene = Command::Perform(studio::Gesture::LaunchScene(0));
    studio.act(scene);
    for _ in 0..4 {
        second(&mut studio, &room);
    }
    assert!(find(&room.heard(), &noise).is_some());
}

#[test]
fn a_song_is_opened_with_the_sounds_that_were_saved_with_it() {
    let (from, to) = (Folder::new("before"), Folder::new("after"));
    let (path, noise) = from.noise("Vocal.wav", 3, 30_000);
    let song = to.0.join("Jam.song");
    let (mut studio, _room) = studio(empty());
    add(&mut studio, &path, START);
    studio.act(Command::SaveAs(song.clone()));
    read(&mut studio);
    assert_eq!((studio.problem(), studio.is_unsaved()), (None, false));
    let names = |folder: &Path| -> Vec<_> {
        let files = fs::read_dir(folder).unwrap().flatten();
        let mut names: Vec<_> = files.map(|file| file.file_name()).collect();
        names.sort();
        names
    };
    assert_eq!(names(&to.0), ["Jam.song", "Sounds"]);
    assert_eq!(names(&to.0.join("Sounds")).len(), 1);

    // The file that it came from is not needed any more.
    fs::remove_file(&path).unwrap();
    let (mut studio, room) = self::studio(empty());
    studio.act(Command::Open(song.clone()));
    read(&mut studio);
    assert_eq!(studio.problem(), None);
    studio.act(Command::Play);
    second(&mut studio, &room);
    assert!(find(&room.heard(), &noise).is_some());

    // Saved somewhere else it takes them along.
    let other = from.0.join("Other.song");
    studio.act(Command::SaveAs(other));
    read(&mut studio);
    assert_eq!(studio.problem(), None);
    assert_eq!(names(&from.0.join("Sounds")), names(&to.0.join("Sounds")));
}

#[test]
fn a_sound_that_is_missing_is_named_and_comes_back() {
    let folder = Folder::new("gone");
    let (one, noise) = folder.noise("One.wav", 4, 20_000);
    let (two, other) = folder.noise("Two.wav", 5, 20_000);
    let song = folder.0.join("Jam.song");
    let (mut studio, _room) = studio(empty());
    add(&mut studio, &one, START);
    let at = q(4, 1);
    add(&mut studio, &two, Onto::At { track: 1, at });
    studio.act(Command::SaveAs(song.clone()));
    read(&mut studio);
    let there = studio.project().sounds[0].beside(&song).unwrap();
    let aside = folder.0.join("aside");
    fs::rename(&there, &aside).unwrap();
    // Something else under its name is another sound.
    fs::copy(&two, &there).unwrap();

    let (mut studio, room) = self::studio(empty());
    studio.act(Command::Open(song.clone()));
    read(&mut studio);
    let why = "Sounds are missing: One: the file has something else in it now";
    assert_eq!(studio.problem(), Some(why));
    let cut = studio.project().clips[0].sounds[0].clone();
    assert!(matches!(studio.reading(&cut), Some(Reading::Missing(_))));
    studio.act(Command::Play);
    for _ in 0..3 {
        second(&mut studio, &room);
    }
    let heard = room.heard();
    assert!(find(&heard, &other).is_some());
    assert_eq!(find(&heard, &noise[..100]), None);
    assert_eq!(studio.problem(), Some(why), "it is still so");

    // Nothing of the song is lost by saving it meanwhile.
    studio.act(Command::Stop);
    // Let the take return before opening the song again.
    second(&mut studio, &room);
    studio.act(Command::Save);
    // Finish looking for the missing sound before moving the files.
    read(&mut studio);
    fs::remove_file(&there).unwrap();
    fs::rename(&aside, &there).unwrap();
    studio.act(Command::Open(song));
    read(&mut studio);
    assert_eq!(studio.problem(), None);
    studio.act(Command::Play);
    second(&mut studio, &room);
    assert!(find(&room.heard(), &noise).is_some());
}

/// Whoever put another file there had a reason, and the song has its sound all the same.
#[test]
fn another_file_with_the_name_of_a_sound_is_left_alone() {
    let folder = Folder::new("replaced");
    let (one, noise) = folder.noise("One.wav", 4, 20_000);
    let (two, _) = folder.noise("Two.wav", 5, 20_000);
    let song = folder.0.join("Jam.song");
    let (mut studio, _room) = studio(empty());
    add(&mut studio, &one, START);
    studio.act(Command::SaveAs(song.clone()));
    read(&mut studio);
    let before = studio.project().sounds[0].clone();
    let there = before.beside(&song).unwrap();
    fs::copy(&two, &there).unwrap();
    studio.act(Command::Save);
    read(&mut studio);
    assert_eq!(fs::read(&there).unwrap(), fs::read(&two).unwrap());
    let after = studio.project().sounds[0].clone();
    // It has more of its hash in its name now.
    let (hash, file) = (&before.hash, &after.file);
    let with = |digits: usize| -> String { hash.chars().take(digits).collect() };
    assert_eq!(before.file, format!("One-{}.wav", with(8)));
    assert_eq!(*file, format!("One-{}.wav", with(16)));
    let why =
        format!("Another file had the name of a sound and was left alone: One is saved as {file}");
    assert_eq!(studio.problem(), Some(why.as_str()));
    assert!(!studio.is_unsaved());
    // That is no step to undo, and holds for whatever is undone.
    assert_eq!(studio.undo_name(), Some("Add sound"));
    studio.act(Command::Undo);
    studio.act(Command::Redo);
    assert_eq!(studio.project().sounds[0].file, *file);
    studio.act(Command::Save);
    read(&mut studio);
    assert_eq!(studio.problem(), None);

    fs::remove_file(&one).unwrap();
    let (mut studio, room) = self::studio(empty());
    studio.act(Command::Open(song));
    read(&mut studio);
    assert_eq!(studio.problem(), None);
    studio.act(Command::Play);
    second(&mut studio, &room);
    assert!(find(&room.heard(), &noise).is_some());
}

/// If it is nowhere else either, that is said right away and not when it is opened again.
#[test]
fn a_song_that_is_saved_without_a_sound_says_so() {
    let folder = Folder::new("without");
    let (one, _) = folder.noise("One.wav", 4, 20_000);
    let (two, _) = folder.noise("Two.wav", 5, 20_000);
    let song = folder.0.join("Jam.song");
    let (mut studio, _room) = studio(empty());
    add(&mut studio, &one, START);
    studio.act(Command::SaveAs(song.clone()));
    read(&mut studio);
    let there = studio.project().sounds[0].beside(&song).unwrap();
    fs::copy(&two, &there).unwrap();
    fs::remove_file(&one).unwrap();
    studio.act(Command::Save);
    read(&mut studio);
    let why = "Saved without some sounds: One: the file has something else in it now";
    assert_eq!(studio.problem(), Some(why));
    assert_eq!(fs::read(&there).unwrap(), fs::read(&two).unwrap());
}

/// What is still in memory says nothing about what is on disk, and tomorrow it is gone.
#[test]
fn a_song_that_is_opened_again_looks_for_its_sounds_again() {
    let folder = Folder::new("again");
    let (path, _) = folder.noise("One.wav", 4, 20_000);
    let song = folder.0.join("Jam.song");
    let (mut studio, _room) = studio(empty());
    add(&mut studio, &path, START);
    studio.act(Command::SaveAs(song.clone()));
    read(&mut studio);
    let there = studio.project().sounds[0].beside(&song).unwrap();
    fs::remove_file(there).unwrap();
    studio.act(Command::Open(song));
    read(&mut studio);
    let why = "Sounds are missing: One: the file isn't there";
    assert_eq!(studio.problem(), Some(why));
}

#[test]
fn missing_files_are_named_once_each_after_the_first_sound_that_uses_them() {
    let mut song = empty();
    for (name, digit) in [("One.wav", "1"), ("Two.wav", "2"), ("Copy.wav", "1")] {
        let sound = project::Sound::new(name.as_ref(), digit.repeat(64), (48_000, 480, 2));
        let cut = project::Cut {
            reading: project::Reading::new(sound.id, 0),
            ..project::Cut::default()
        };
        song.clips.push(project::Clip {
            sounds: vec![cut],
            ..project::Clip::default()
        });
        song.sounds.push(sound);
    }
    let (mut studio, _room) = studio(song);
    read(&mut studio);
    let why = studio
        .problem()
        .unwrap()
        .strip_prefix("Sounds are missing: ")
        .unwrap();
    // Either reader can finish first.
    let mut messages: Vec<_> = why.split(", ").collect();
    messages.sort_unstable();
    assert_eq!(
        messages,
        ["One: the file isn't there", "Two: the file isn't there"]
    );
}

#[test]
fn a_file_that_is_no_sound_is_refused_and_says_why() {
    let folder = Folder::new("refused");
    let (path, _) = folder.noise("Hit.wav", 6, 100);
    let text = folder.0.join("Notes.txt");
    fs::write(&text, "not a sound").unwrap();
    let (mut studio, _room) = studio(empty());
    let before = studio.project().clone();
    add(&mut studio, &text, START);
    assert_eq!(studio.problem(), Some("Notes.txt: this is not a WAV file"));
    add(&mut studio, &folder.0.join("nowhere.wav"), START);
    let last = |studio: &Studio| studio.problems().last().unwrap().to_owned();
    assert!(last(&studio).starts_with("nowhere.wav: "));
    add(&mut studio, &folder.0, START);
    assert!(last(&studio).ends_with("this is not a file"));
    assert_eq!(studio.problems().len(), 3, "each of them is another one");
    assert_eq!(*studio.project(), before);

    // Its track is gone before it has been read, and nobody misses it.
    for _ in 0..3 {
        studio.act(Command::Dismiss);
    }
    let onto = Onto::At {
        track: 1,
        at: q(0, 1),
    };
    studio.act(Command::AddSound { path, onto });
    studio.act(Command::Edit(Edit::RemoveTrack(1)));
    read(&mut studio);
    assert_eq!((studio.problem(), studio.project().clips.len()), (None, 0));
}

/// The song was never saved, so its sounds are still where they came from.
#[test]
fn work_that_was_lost_comes_back_with_its_sounds() {
    let (folder, vault) = (Folder::new("lost"), Folder::new("vault"));
    let (path, noise) = folder.noise("Vocal.wav", 7, 30_000);
    let (mut studio, _room) = studio(empty());
    studio.keep_in(Vault::open(&vault.0).unwrap());
    add(&mut studio, &path, START);
    studio.settle();
    // What another program would find if this one were gone.
    let kept = fs::read_dir(&vault.0).unwrap().flatten();
    let copy = Folder::new("vault-copy");
    for file in kept {
        fs::copy(file.path(), copy.0.join(file.file_name())).unwrap();
    }
    let ours = Vault::open(&copy.0).unwrap();
    let lost = ours.lost().into_iter().next().unwrap().read().unwrap();

    let (mut studio, room) = self::studio(empty());
    studio.recover(lost);
    read(&mut studio);
    assert_eq!(studio.problem(), None);
    studio.act(Command::Play);
    second(&mut studio, &room);
    assert!(find(&room.heard(), &noise).is_some());
}

#[test]
fn an_export_has_the_sounds_and_says_what_it_did_without() {
    let folder = Folder::new("export");
    let (one, noise) = folder.noise("One.wav", 8, 20_000);
    let (two, _) = folder.noise("Two.wav", 9, 20_000);
    let song = folder.0.join("Jam.song");
    let (mut studio, _room) = studio(empty());
    add(&mut studio, &one, START);
    let at = q(4, 1);
    add(&mut studio, &two, Onto::At { track: 1, at });
    studio.act(Command::SaveAs(song.clone()));
    read(&mut studio);
    let mix = |studio: &mut Studio, name: &str| {
        let into = folder.0.join(name);
        fs::create_dir_all(&into).unwrap();
        studio.act(Command::Export(into));
        while studio.exporting().is_some() {
            std::thread::sleep(Duration::from_millis(5));
            studio.look();
        }
        let file = fs::read(studio.exported().unwrap().join("Mix.wav")).unwrap();
        sound::Recording::read(&file).unwrap().frames
    };
    let all = mix(&mut studio, "all");
    assert_eq!(studio.problem(), None);
    assert_eq!(all[..noise.len()], noise);

    let gone = studio.project().sounds[1].beside(&song).unwrap();
    fs::remove_file(gone).unwrap();
    fs::remove_file(two).unwrap();
    let (mut studio, _room) = self::studio(empty());
    studio.act(Command::Open(song));
    read(&mut studio);
    let less = mix(&mut studio, "less");
    assert_eq!(less[..noise.len()], noise);
    let missing = "Sounds are missing: Two: the file isn't there";
    let without = "Exported without Two: the file isn't there";
    assert_eq!(studio.problems().collect::<Vec<_>>(), [missing, without]);
}

#[path = "sounds/transients.rs"]
mod transients;

#[test]
fn removing_a_scene_keeps_the_reversed_file_at_the_very_same_frame() {
    use studio::{Buffer, Gesture, Venue};

    let folder = Folder::new("remove-launched");
    let (path, mut frames) = folder.noise("Marker.wav", 21, 288_000);
    let mut room = Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let mut project = empty();
    project.scenes.push(Row::default());
    let mut studio = Studio::new(project, Box::new(room.clone()));
    add(&mut studio, &path, Onto::Slot { track: 0, row: 0 });
    studio.act(Command::Edit(Edit::Slot {
        track: 1,
        row: 1,
        slot: Slot::Clip(0),
    }));
    let reverse = studio
        .project()
        .edit_sound(0, None, RATE, project::SoundChange::Reverse)
        .unwrap();
    studio.act(Command::Edit(reverse));
    let tick = |studio: &mut Studio, blocks| {
        for _ in 0..blocks {
            room.wait(256);
            studio.look();
        }
    };
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    tick(&mut studio, 250);
    assert_eq!(studio.audio_health().frames, 256);
    frames.reverse();
    let first = room.heard();
    assert_eq!(first[48_000], frames[48_000]);
    studio.act(Command::Edit(Edit::RemoveScene(0)));
    tick(&mut studio, 500);
    let after = room.heard();
    assert_eq!(studio.problem(), None);
    assert!(studio.is_playing());
    studio.act(Command::Stop);
    tick(&mut studio, 100);
    assert!(studio.can_capture());
    studio.act(Command::Capture);
    assert_eq!(studio.problem(), None);
    assert_eq!(studio.project().tracks[0].placements[0].clip, 0);
    tick(&mut studio, 50);
    drop(room.heard());
    studio.act(Command::PlayFrom(Quarters::ZERO));
    tick(&mut studio, 750);
    let replay = room.heard();
    // The previous run has one buffer to fade out before the next begins.
    let compare = |heard: &[Frame], expected: &[Frame]| {
        let mismatch = heard
            .iter()
            .zip(expected)
            .position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits));
        assert_eq!(mismatch, None);
        assert_eq!(heard.len(), expected.len());
    };
    compare(&replay[64_256..], &frames[64_000..191_744]);
    compare(&after, &frames[64_000..192_000]);
}

#[test]
fn preparing_a_speed_preview_does_not_edit_the_song_or_replace_its_playback_view() {
    let folder = Folder::new("speed-preview");
    let (path, noise) = folder.noise("Vocal.wav", 43, 4096);
    fs::write(&path, sound::write(96_000, &noise)).unwrap();
    let (mut studio, _room) = studio(empty());
    add(&mut studio, &path, START);
    let before = studio.project().clone();
    let file = before.clips[0].sounds[0].reading.sound;
    let Some(Reading::Ready(ordinary)) = studio.reading_id(file) else {
        panic!("the clip should have a prepared view");
    };
    let id = ordinary.id();
    assert!(studio.prepare_original(file).unwrap().is_none());
    assert_eq!(studio.reads(), 1);
    read(&mut studio);
    let original = studio.prepare_original(file).unwrap().unwrap();
    assert_eq!(original.rate(), 96_000);
    assert_eq!(original.whole().unwrap(), &noise);
    assert!(matches!(studio.reading_id(file), Some(Reading::Ready(view)) if view.id() == id));
    assert_eq!(studio.project(), &before);
    assert_eq!(studio.undo_name(), Some("Add sound"));
}

#[path = "sounds/speed.rs"]
mod speed;

#[path = "sounds/long.rs"]
mod long;

#[path = "sounds/anchors.rs"]
mod anchors;

#[path = "common/computer.rs"]
mod computer;
#[path = "sounds/sampler.rs"]
mod sampler;

// Two tracks with 768 complete turns apiece. Keeping every candidate on
// each turn used to require 82,944 units. No input or output device.
#[test]
fn a_long_mixed_launch_can_be_recovered_edited_and_undone_one_turn_at_a_time() {
    let folder = Folder::new("mixed-chance");
    let vault = Folder::new("mixed-chance-vault");
    let (path, _) = folder.noise("sound.wav", 93, 700);
    let (mut first, room) = studio(empty());
    first.keep_in(Vault::open(&vault.0).unwrap());
    for clip in 0..2 {
        add(
            &mut first,
            &path,
            Onto::Slot {
                track: clip,
                row: 0,
            },
        );
        first.act(Command::Edit(Edit::Length {
            clip,
            length: q(1, 64),
        }));
        let add = (0..52)
            .map(|i| project::Note {
                at: q(i, 3328),
                length: q(1, 3328),
                key: 36,
                chance: if i == 0 { 500 } else { 1000 },
                ..project::Note::default()
            })
            .collect();
        first.act(Command::Edit(Edit::Notes {
            clip,
            remove: vec![],
            add,
        }));
        assert_eq!(first.project().clips[clip].notes.len(), 52);
        assert_eq!(first.problem(), None);
    }
    first.act(Command::Perform(studio::Gesture::LaunchScene(0)));
    room.wait(3 * 96_000 + 12_032);
    first.look();
    assert!(first.is_playing());
    assert!(first.settle(), "{:?}", first.problem());
    assert_eq!(first.problem(), None);
    assert!(room.heard().iter().any(|pair| pair[0].abs() > 0.1));
    let snapshot = Folder::new("mixed-chance-snapshot");
    vault.snapshot(&snapshot).unwrap();
    drop(first);

    let saved = Vault::open(&snapshot.0).unwrap();
    let lost = saved.lost().pop().expect("a live checkpoint");
    let (mut next, _) = studio(empty());
    next.resume(lost, saved);
    read(&mut next);
    assert!(
        next.can_capture(),
        "{:?}",
        next.problems().collect::<Vec<_>>()
    );
    next.act(Command::Capture);
    read(&mut next);
    assert_eq!(next.problem(), None);
    assert_eq!(next.undo_name(), Some("Capture"));
    let captured = next.project().clone();
    for (i, track) in captured.tracks.iter().enumerate() {
        assert!(track.placements.len() >= 768);
        for p in &track.placements {
            let turn = &captured.clips[p.clip as usize];
            assert_eq!(turn.sounds, captured.clips[i].sounds);
            assert!(turn.notes.iter().all(|n| n.chance == 1000));
        }
    }
    let index = |i: usize| captured.tracks[0].placements[i].clip as usize;
    let first = index(0);
    let again = (1..768)
        .map(index)
        .find(|&i| captured.clips[i].notes == captured.clips[first].notes)
        .unwrap();
    assert_ne!(first, again);
    let n = &captured.clips[first].notes[1];
    next.act(Command::Edit(Edit::Notes {
        clip: first,
        remove: vec![n.number],
        add: vec![],
    }));
    assert_eq!(
        next.project().clips[first].notes.len() + 1,
        captured.clips[first].notes.len()
    );
    assert_eq!(next.project().clips[again], captured.clips[again]);
    next.act(Command::Undo);
    assert_eq!(next.project(), &captured);
    next.act(Command::Undo);
    assert!(
        next.project()
            .tracks
            .iter()
            .all(|t| t.placements.is_empty())
    );
}
