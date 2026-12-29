//! Every audition runs through a simulated audio callback.
#![cfg(not(target_family = "wasm"))]

#[path = "common/search.rs"]
mod search;

use std::fs;

use project::{Onto, Project};
use search::{Folder, choose, held, open, play, wait};
use studio::{Command, Rehearsal, SoundChoice, Studio};
use timing::Quarters;

fn desk() -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    let studio = Studio::new(Project::default(), Box::new(room.clone()));
    (studio, room)
}

fn add(studio: &mut Studio, file: SoundChoice, at: Quarters) {
    studio.act(Command::AddFound {
        file,
        onto: Onto::New { at },
    });
    wait(studio, |s| s.reads() == 0);
}

#[test]
fn only_names_are_read_until_somebody_asks_for_a_file() {
    let folder = Folder::new("names");
    for sub in ["Archive", "Active", ".secret"] {
        let path = folder.0.join(sub);
        fs::create_dir(&path).unwrap();
        for name in ["Snare 2.Wav", "Snare 1.WAVE", "Snare 3.aif", ".skip.wav"] {
            fs::write(path.join(name), b"no audio").unwrap();
        }
    }
    let (mut studio, room) = desk();
    let before = studio.project().clone();
    open(&mut studio, &folder.0);
    let list = studio.found().unwrap();
    assert!(!list.incomplete);
    assert_eq!(list.matching("").count(), 4);
    let found: Vec<_> = list
        .matching("snAre  ACt")
        .map(|file| file.name.as_str())
        .collect();
    assert_eq!(found, ["Snare 1.WAVE", "Snare 2.Wav"]);
    assert_eq!(list.matching("2   archive").count(), 1);
    room.wait(480);
    assert_eq!(room.heard(), [[0.0; 2]; 480]);
    let file = choose(&studio, "archive");
    studio.act(Command::Audition { file, from: 0 });
    wait(&mut studio, |s| !matches!(s.auditioning(), Some((_, None))));
    assert_eq!(studio.auditioning(), None, "no sound may reach the output");
    assert!(studio.audition_problem().is_some());
    assert_eq!(*studio.project(), before);
    assert_eq!(studio.undo_name(), None);
    assert_eq!(studio.reads(), 0);
}

#[test]
fn a_folder_from_before_and_a_request_from_before_have_no_voice() {
    let (mut studio, room) = desk();
    let (first, file) = held(&mut studio, "old");
    let second = Folder::new("new");
    fs::write(
        second.0.join("New.wav"),
        sound::write(48_000, &[[-0.5; 2]; 480]),
    )
    .unwrap();
    for _ in 0..20 {
        studio.act(Command::FindSounds(second.0.clone()));
        studio.act(Command::FindSounds(first.0.clone()));
    }
    open(&mut studio, &second.0);
    studio.act(Command::Audition { file, from: 0 });
    assert!(!studio.browsing());
    add(&mut studio, file, Quarters::ZERO);
    assert!(studio.project().tracks.is_empty());
    let new = choose(&studio, "new");
    for _ in 0..25 {
        studio.act(Command::Audition {
            file: new,
            from: 500,
        });
    }
    studio.act(Command::StopAudition);
    assert_eq!(studio.auditioning(), None);
    play(&mut studio, new, 0);
    room.wait(960);
    studio.look();
    let heard = room.heard();
    assert_eq!(&heard[..480], &[[-0.125; 2]; 480]);
    assert_eq!(&heard[480..], &[[0.0; 2]; 480]);
    assert!(!studio.browsing());
    play(&mut studio, new, 0);
    studio.act(Command::FindSounds(first.0.clone()));
    room.wait(480);
    assert_eq!(room.heard(), [[0.0; 2]; 480]);
    wait(&mut studio, |s| !s.browsing());
    assert_eq!(studio.auditioning(), None);
}

#[test]
fn the_sound_is_checked_again_before_add_and_one_undo_removes_it() {
    let (mut studio, room) = desk();
    let (folder, file) = held(&mut studio, "changed");
    let before = studio.project().clone();
    play(&mut studio, file, 0);
    room.wait(480);
    assert_eq!(room.heard(), [[0.125, -0.0625]; 480]);
    let other = sound::write(48_000, &vec![[0.25; 2]; 48_000]);
    fs::write(folder.0.join("Held.wav"), other).unwrap();
    let at = Quarters::new(7, 2).unwrap();
    add(&mut studio, file, at);
    assert!(studio.problem().unwrap().contains("changed"));
    assert_eq!(*studio.project(), before);
    assert_eq!(studio.undo_name(), None);
    room.wait(480);
    assert_eq!(room.heard()[64], [0.0; 2]);
    studio.look();
    play(&mut studio, file, 0);
    room.wait(480);
    assert_eq!(room.heard(), [[0.0625; 2]; 480]);
    add(&mut studio, file, at);
    assert_eq!(studio.problem(), None);
    let project = studio.project();
    assert_eq!(project.tracks.len(), 1);
    assert_eq!(project.tracks[0].name, "Held");
    assert_eq!(project.tracks[0].devices.len(), 0);
    assert_eq!(project.tracks[0].placements[0].at, at);
    assert_eq!(project.sounds[0].frames, 48_000);
    assert_eq!(studio.undo_name(), Some("Add sound"));
    studio.act(Command::Undo);
    assert_eq!(*studio.project(), before);
    studio.act(Command::Redo);
    assert_eq!(studio.project().tracks.len(), 1);
}

#[test]
fn half_way_into_a_long_file_brings_ten_seconds_of_the_right_part_only() {
    let folder = Folder::new("long");
    let mut samples = vec![[0.0; 2]; 1_440_000];
    samples[720_000..1_200_000].fill([0.5, -0.25]);
    samples[720_070] = [0.375, 0.25];
    fs::write(folder.0.join("Long.wav"), sound::write(48_000, &samples)).unwrap();
    let (mut studio, room) = desk();
    open(&mut studio, &folder.0);
    let file = choose(&studio, "long");
    play(&mut studio, file, 500);
    let about = studio.auditioned().unwrap();
    assert_eq!(
        (about.start, about.length, about.whole),
        (720_000, 480_000, 1_440_000)
    );
    assert_eq!(about.rate, 48_000);
    assert_eq!(about.channels, 2);
    assert!(about.peaks.iter().any(|&[_, high]| high >= 0.5));
    room.wait(480_480);
    studio.look();
    let heard = room.heard();
    assert_eq!(heard[0], [0.0; 2]);
    assert_eq!(heard[70], [0.09375, 0.0625]);
    for frame in &heard[71..479_936] {
        assert_eq!(*frame, [0.125, -0.0625]);
    }
    assert_eq!(heard[479_998], [1.0 / 512.0, -1.0 / 1024.0]);
    assert!(heard[479_999..].iter().flatten().all(|&v| v == 0.0));
    assert!(!studio.browsing());
    assert_eq!(studio.auditioning(), None);
    assert!(!studio.is_playing());
    assert_eq!(studio.undo_step(), None);
}

#[cfg(unix)]
#[test]
fn neither_search_nor_a_later_click_follows_a_link() {
    use std::os::unix::fs::symlink;
    let (mut studio, _) = desk();
    let elsewhere = Folder::new("elsewhere");
    let folder = Folder::new("visible");
    let path = folder.0.join("kit");
    fs::create_dir(&path).unwrap();
    let bytes = sound::write(48_000, &[[0.5; 2]; 480]);
    fs::write(elsewhere.0.join("hit.wav"), &bytes).unwrap();
    fs::write(path.join("hit.wav"), bytes).unwrap();
    symlink(&elsewhere.0, folder.0.join("folder-link")).unwrap();
    symlink(elsewhere.0.join("hit.wav"), folder.0.join("file-link.wav")).unwrap();
    symlink(&folder.0, path.join("loop")).unwrap();
    open(&mut studio, &folder.0);
    assert_eq!(studio.found().unwrap().matching("").count(), 1);
    let file = choose(&studio, "kit");
    fs::rename(&path, folder.0.join("old")).unwrap();
    symlink(&elsewhere.0, path).unwrap();
    studio.act(Command::Audition { file, from: 0 });
    wait(&mut studio, |s| !matches!(s.auditioning(), Some((_, None))));
    assert_eq!(studio.auditioning(), None, "no sound may reach the output");
    assert!(studio.audition_problem().unwrap().contains("changed"));
    add(&mut studio, file, Quarters::ZERO);
    assert!(studio.problem().unwrap().contains("changed"));
    assert!(studio.project().tracks.is_empty());
}

#[test]
fn repeated_listens_share_the_same_verified_file_until_it_changes() {
    let (mut studio, room) = desk();
    let (folder, file) = held(&mut studio, "again");
    play(&mut studio, file, 0);
    let first = studio.auditioned().unwrap().revision;
    room.wait(480);
    assert_eq!(room.heard()[0], [0.125, -0.0625]);
    play(&mut studio, file, 500);
    let wav = folder.0.join("Held.wav");
    if wav.metadata().unwrap().modified().is_ok() {
        assert_eq!(studio.auditioned().unwrap().revision, first);
    }
    assert_eq!(studio.auditioned().unwrap().start, 24_000);
    room.wait(480);
    assert_eq!(room.heard()[140], [0.125, -0.0625]);
    fs::write(wav, sound::write(48_000, &[[-0.625, 0.125]; 480])).unwrap();
    play(&mut studio, file, 0);
    let last = studio.auditioned().unwrap();
    assert_ne!(last.revision, first);
    assert_eq!(last.frames, 480);
    room.wait(480);
    assert_eq!(room.heard()[140], [-0.15625, 0.03125]);
}

#[test]
fn adding_to_a_song_then_moving_it_requires_no_access_to_the_folder_that_was_searched() {
    let (mut studio, room) = desk();
    let (bank, file) = held(&mut studio, "original");
    let store = Folder::new("song");
    let saved = store.0.join("Saved");
    fs::create_dir(&saved).unwrap();
    play(&mut studio, file, 200);
    room.wait(480);
    assert_eq!(room.heard()[100], [0.125, -0.0625]);
    add(&mut studio, file, Quarters::ZERO);
    studio.act(Command::SaveAs(saved.join("Collected.song")));
    wait(&mut studio, |s| s.reads() == 0);
    assert_eq!(studio.problem(), None);
    let hash = studio.project().sounds[0].hash.clone();
    let bytes = fs::read(saved.join("Collected.song")).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    assert!(!text.contains(bank.0.file_name().unwrap().to_str().unwrap()));
    drop(studio);
    drop(room);
    drop(bank);
    let moved = store.0.join("Moved");
    fs::rename(saved, &moved).unwrap();
    let (mut next, room) = desk();
    next.act(Command::Open(moved.join("Collected.song")));
    wait(&mut next, |s| s.reads() == 0);
    assert_eq!(next.problem(), None);
    assert_eq!(next.project().sounds[0].hash, hash);
    assert!(next.found().is_none());
    next.act(Command::Play);
    room.wait(24_000);
    assert!(
        room.heard()
            .iter()
            .any(|&[left, right]| left > 0.0 && right < 0.0)
    );
}

#[test]
fn an_unusually_loud_file_is_lowered_as_a_pair() {
    let (mut studio, room) = desk();
    let folder = Folder::new("loud");
    let wav = sound::write(48_000, &[[8.0, -1.0]; 480]);
    fs::write(folder.0.join("Loud.wav"), wav).unwrap();
    open(&mut studio, &folder.0);
    let file = choose(&studio, "loud");
    play(&mut studio, file, 0);
    room.wait(480);
    assert_eq!(room.heard(), [[0.25, -0.03125]; 480]);
}

#[test]
fn a_deeper_tree_is_incomplete_and_keeps_the_names_that_fit() {
    let (mut studio, _) = desk();
    let folder = Folder::new("deep");
    let mut sub = folder.0.clone();
    for _ in 0..35 {
        sub.push("d");
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("here.wav"), b"").unwrap();
    }
    open(&mut studio, &folder.0);
    let list = studio.found().unwrap();
    assert!(list.incomplete);
    assert_eq!(list.matching("here").count(), 32);
}
