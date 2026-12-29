//! What has gone wrong is said until somebody has seen it, or until it isn't so any more.
//! `WebAssembly` has no files to try this on.
#![cfg(not(target_family = "wasm"))]

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use project::{Edit, Onto, Project, Track, Vault};
use studio::{Command, Rehearsal, Studio};
use timing::Quarters;

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("problems-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).expect("a folder");
        Self(folder)
    }

    /// A file with a sound in it that no other has.
    fn sound(&self, name: &str, level: f32) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, sound_file(level)).expect("there is room");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

fn sound_file(level: f32) -> Vec<u8> {
    sound::write(Rehearsal::SAMPLE_RATE, &vec![[level; 2]; 4_800])
}

fn studio() -> Studio {
    let project = Project {
        name: "Empty".into(),
        tracks: vec![Track::default(), Track::default()].into(),
        ..Project::default()
    };
    Studio::new(project, Box::new(Rehearsal::default()))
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

fn add(path: &Path, track: usize) -> Command {
    let at = Quarters::ZERO;
    Command::AddSound {
        path: path.to_owned(),
        onto: Onto::At { track, at },
    }
}

#[test]
fn a_sound_that_is_still_read_when_another_song_is_opened_is_named() {
    let folder = Folder::new("left");
    let (jam, other) = (folder.0.join("Jam.song"), folder.0.join("Other.song"));
    project::save(&other, &Project::default()).unwrap();
    let mut studio = studio();
    studio.act(Command::SaveAs(jam));
    let (vocal, hit) = (folder.sound("Vocal.wav", 0.1), folder.sound("Hit.wav", 0.2));
    studio.act(add(&vocal, 0));
    studio.act(add(&hit, 1));
    // Nobody has looked yet, so they can't be in the song.
    studio.act(Command::Open(other.clone()));
    let why = "Left out of Jam, because another song was opened: Vocal.wav, Hit.wav";
    assert_eq!(studio.problem(), Some(why));
    assert_eq!(studio.path(), Some(&*other));
    read(&mut studio);
    assert_eq!(studio.problem(), Some(why));
    assert_eq!(
        *studio.project(),
        Project {
            name: studio.project().name.clone(),
            ..Project::default()
        }
    );
}

/// A song with two sounds, and where the file of the second should be. It is nowhere.
fn without_two(folder: &Folder) -> (PathBuf, PathBuf) {
    let song = folder.0.join("Jam.song");
    let mut studio = studio();
    let files = [folder.sound("One.wav", 0.1), folder.sound("Two.wav", 0.2)];
    for (track, file) in files.iter().enumerate() {
        studio.act(add(file, track));
        read(&mut studio);
    }
    studio.act(Command::SaveAs(song.clone()));
    read(&mut studio);
    assert_eq!(studio.problem(), None);
    let two = studio.project().sounds[1].beside(&song).expect("a name");
    fs::remove_file(&two).expect("it was there");
    fs::remove_file(&files[1]).expect("it was there");
    (song, two)
}

const MISSING: &str = "Sounds are missing: Two: the file isn't there";
const SAVED: &str = "Saved without some sounds: Two: it isn't there any more";

fn said(studio: &Studio) -> Vec<&str> {
    studio.problems().collect()
}

#[test]
fn a_missing_sound_does_not_push_away_a_warning_from_save() {
    let folder = Folder::new("save");
    let (song, two) = without_two(&folder);
    let mut studio = studio();
    studio.act(Command::Open(song));
    read(&mut studio);
    assert_eq!(said(&studio), [MISSING]);
    studio.act(Command::Save);
    read(&mut studio);
    assert_eq!(studio.problem(), Some(SAVED));
    assert_eq!(said(&studio), [SAVED, MISSING]);
    // Playing it does not take them away, and looks for the sound once more.
    studio.act(Command::Play);
    read(&mut studio);
    assert!(studio.is_playing());
    assert_eq!(said(&studio), [SAVED, MISSING]);

    // Somebody puts it back, so it isn't missing any more. What Save said is over with
    // the next Save.
    fs::write(&two, sound_file(0.2)).unwrap();
    studio.act(Command::PlayFrom(Quarters::ZERO));
    read(&mut studio);
    assert_eq!(said(&studio), [SAVED]);
    studio.act(Command::Save);
    read(&mut studio);
    assert_eq!(said(&studio), [""; 0]);
}

/// Everything that is wrong with a song is said when it is opened.
#[test]
fn a_missing_sound_does_not_push_away_what_was_damaged() {
    let folder = Folder::new("damage");
    let (song, _) = without_two(&folder);
    let text = fs::read_to_string(&song).unwrap();
    let mut file: serde_json::Value = serde_json::from_str(&text).unwrap();
    file["loop"]["length"] = "0".into();
    fs::write(&song, file.to_string()).unwrap();
    let mut studio = studio();
    studio.act(Command::Open(song));
    read(&mut studio);
    let damaged = "Damaged and left out or set back: the loop";
    assert_eq!(said(&studio), [damaged, MISSING]);
    // The first is dismissed, and the next one comes forward.
    studio.act(Command::Dismiss);
    assert_eq!(said(&studio), [MISSING]);
    // Without its track nobody misses the sound.
    studio.act(Command::Edit(Edit::RemoveTrack(1)));
    studio.act(Command::Edit(Edit::RemoveSounds(1)));
    studio.look();
    assert_eq!(studio.project().heard_sounds().count(), 1);
    assert_eq!(said(&studio), [""; 0]);
}

/// The song that was saved without it is still without it, and nobody else would say so.
#[test]
fn a_warning_from_save_goes_along_into_the_next_song() {
    let folder = Folder::new("along");
    let (song, two) = without_two(&folder);
    let other = folder.0.join("Other.song");
    project::save(&other, &Project::default()).unwrap();
    let mut studio = studio();
    studio.act(Command::Open(song.clone()));
    studio.act(Command::Save);
    read(&mut studio);
    assert_eq!(said(&studio), [SAVED, MISSING]);
    studio.act(Command::Open(other));
    read(&mut studio);
    let left = format!("Jam: {SAVED}");
    assert_eq!(said(&studio), [left.as_str()]);
    // What is saved now is another song.
    studio.act(Command::Save);
    assert_eq!(said(&studio), [left.as_str()]);
    // Back in the first, it is looked for again.
    fs::write(&two, sound_file(0.2)).unwrap();
    studio.act(Command::Open(song));
    read(&mut studio);
    assert_eq!(said(&studio), [""; 0]);
}

/// A new song has no place of its own, and what is said about the last one names it.
#[test]
fn a_new_song_says_what_the_last_one_went_without() {
    let folder = Folder::new("new");
    let (song, _) = without_two(&folder);
    let mut studio = studio();
    studio.act(Command::Open(song));
    studio.act(Command::Save);
    read(&mut studio);
    assert_eq!(said(&studio), [SAVED, MISSING]);
    studio.act(add(&folder.sound("Vocal.wav", 0.3), 0));
    // Nobody has looked yet, so it can't be in the song.
    studio.act(Command::New);
    let left = [
        format!("Jam: {SAVED}"),
        "Left out of Jam, because another song was opened: Vocal.wav".into(),
    ];
    let mut all = said(&studio);
    all.sort_unstable();
    assert_eq!(all, left);
    // Another new one takes nothing of that away.
    studio.act(Command::New);
    read(&mut studio);
    assert_eq!(said(&studio).len(), 2);
    assert!(studio.project().tracks.is_empty() && studio.project().sounds.is_empty());
}

#[test]
fn every_file_that_is_no_sound_is_named() {
    let folder = Folder::new("files");
    let mut studio = studio();
    let files = ["One.txt", "Two.txt"].map(|name| folder.0.join(name));
    for file in &files {
        fs::write(file, "no sound").unwrap();
        studio.act(add(file, 0));
        read(&mut studio);
    }
    let [one, two] = ["One.txt", "Two.txt"].map(|name| format!("{name}: this is not a WAV file"));
    assert_eq!(said(&studio), [&one, &two]);
    // The same once more is said once, and one that is a sound after all is right now.
    studio.act(add(&files[1], 0));
    read(&mut studio);
    assert_eq!(said(&studio), [&one, &two]);
    fs::write(&files[0], sound_file(0.1)).unwrap();
    studio.act(add(&files[0], 0));
    read(&mut studio);
    assert_eq!(said(&studio), [&two]);
}

#[test]
fn whoever_does_what_has_to_be_done_first_is_not_told_any_more() {
    let folder = Folder::new("first");
    let other = folder.0.join("Other.song");
    let mut studio = studio();
    studio.act(Command::Edit(Edit::AddScene));
    studio.act(Command::Open(other.clone()));
    assert_eq!(said(&studio), ["Save or undo your changes first"]);
    studio.act(Command::Undo);
    assert_eq!(said(&studio), [""; 0]);
    // That the file isn't there is another matter, and an edit doesn't change it.
    studio.act(Command::Open(other));
    let count = said(&studio).len();
    assert!(count == 1 && said(&studio)[0].starts_with("Other.song: "));
    studio.act(Command::Edit(Edit::AddScene));
    assert_eq!(said(&studio).len(), 1);
}

/// It works again, so nobody has to worry.
#[test]
fn work_that_is_kept_again_is_no_problem() {
    let folder = Folder::new("kept");
    let vault = folder.0.join("vault");
    let mut studio = studio();
    studio.keep_in(Vault::open(&vault).unwrap());
    studio.settle();
    fs::remove_dir_all(&vault).unwrap();
    studio.report("Something else".into());
    studio.act(Command::Edit(Edit::AddScene));
    studio.settle();
    assert!(said(&studio)[0].starts_with("Unsaved work can't be kept: "));
    assert_eq!(said(&studio)[1..], ["Something else"]);
    fs::create_dir_all(&vault).unwrap();
    studio.act(Command::Edit(Edit::AddScene));
    studio.settle();
    assert_eq!(said(&studio), ["Something else"]);
}
