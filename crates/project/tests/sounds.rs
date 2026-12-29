//! Clips that play sounds: how they are made, what a file says of them, and where the
//! sounds themselves are.

use std::path::Path;

use model::{Cue, Performance};
use project::{Clip, Cut, Edit, Exact, Onto, Opened, Project, Reading, Row, Slot, Sound, Track};
use serde_json::{Value, json};
use timing::{Occurrence, Quarters};

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

/// Its hash is its number.
fn sound(number: u8, name: &str, rate: u32, frames: u64) -> Sound {
    let hash = format!("{number:02x}").repeat(32);
    Sound::new(Path::new(name), hash, (rate, frames, 2))
}

/// Two tracks and a scene, at 120 beats in a minute.
fn empty() -> Project {
    Project {
        tracks: vec![Track::default(), Track::default()].into(),
        scenes: vec![Row::default()].into(),
        ..Project::default()
    }
}

fn add(project: &mut Project, sound: &Sound, onto: Onto) {
    let sound = Box::new(sound.clone());
    project.apply(&Edit::AddSound { sound, onto });
    project.song(48_000).expect("it can be played");
}

const SLOT: Onto = Onto::Slot { track: 1, row: 0 };

#[test]
fn a_sound_gets_a_clip_with_as_many_bars_as_it_needs() {
    // A second is two beats.
    for (frames, beats) in [
        (1, 4),
        (96_000, 4),
        (96_700, 4),
        (98_000, 8),
        (192_000, 8),
        (480_000, 20),
    ] {
        let mut song = empty();
        add(&mut song, &sound(1, "Loop.wav", 48_000, frames), SLOT);
        assert_eq!(song.scenes[0].slots[1], Slot::Clip(0));
        let clip = &song.clips[0];
        assert_eq!((clip.name.as_str(), clip.length), ("Loop", q(beats, 1)));
        let cut = Cut {
            reading: Reading::new(song.sounds[0].id, 0),
            ..Cut::default()
        };
        assert_eq!(clip.sounds, [cut], "{frames}");
    }
}

#[test]
fn a_sound_is_put_on_the_arrangement_where_it_is_dropped() {
    let mut song = empty();
    let long = sound(1, "Vocal.wav", 44_100, 44_100 * 3);
    let at = q(5, 2);
    add(&mut song, &long, Onto::At { track: 0, at });
    let placed = &song.tracks[0].placements[0];
    assert_eq!((placed.at, placed.length), (at, q(8, 1)));
    // Not before the song, and not on a track that isn't there.
    let before = song.clone();
    let at = q(-1, 1);
    add(&mut song, &long, Onto::At { track: 0, at });
    add(
        &mut song,
        &long,
        Onto::At {
            track: 2,
            at: q(0, 1),
        },
    );
    add(&mut song, &long, Onto::Clip(7));
    assert_eq!(song, before);
}

#[test]
fn a_clip_can_have_a_sound_beside_its_notes() {
    let mut song = empty();
    song.apply(&Edit::NewClip { track: 0, row: 0 });
    let one = sound(1, "One.wav", 48_000, 480_000);
    add(&mut song, &one, Onto::Clip(0));
    // It was empty, so it is as long as the sound needs.
    assert_eq!(song.clips[0].length, q(20, 1));
    let two = sound(2, "Two.wav", 48_000, 100);
    add(&mut song, &two, Onto::Clip(0));
    assert_eq!(song.clips[0].length, q(20, 1));
    assert_eq!(song.clips[0].sounds.len(), 1);
    assert_eq!(song.clips[0].sounds[0].reading.sound, song.sounds[1].id);
    let heard: Vec<_> = song.heard_sounds().map(|sound| &*sound.name).collect();
    assert_eq!(heard, ["Two"]);
    song.apply(&Edit::RemoveSounds(0));
    assert_eq!(song.clips[0].sounds, []);
    assert_eq!(song.heard_sounds().count(), 0);
}

#[test]
fn heard_sounds_keep_library_order_for_repeated_cuts_in_small_and_large_songs() {
    for count in [8, 64, 65, 200] {
        let mut song = empty();
        for n in 0..count {
            song.sounds.push(sound(n, &format!("{n}.wav"), 48_000, 100));
        }
        for index in [7, 2, 7, 0] {
            let cut = Cut {
                reading: Reading::new(song.sounds[index].id, 0),
                ..Cut::default()
            };
            song.clips.push(Clip {
                sounds: vec![cut],
                ..Clip::default()
            });
        }
        let names: Vec<_> = song.heard_sounds().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["0", "2", "7"]);
    }
}

#[test]
fn the_same_file_twice_is_one_sound() {
    let mut song = empty();
    add(&mut song, &sound(1, "One.wav", 48_000, 100), SLOT);
    add(&mut song, &sound(1, "Copy of one.wav", 48_000, 100), SLOT);
    add(&mut song, &sound(2, "One.wav", 48_000, 100), SLOT);
    assert_eq!(song.sounds.len(), 2);
    assert_eq!(song.clips.len(), 3);
    assert_eq!(song.clips[0].sounds, song.clips[1].sounds);
    assert_ne!(song.sounds[0].file, song.sounds[1].file);
}

/// Where a clip begins in its sound is a frame of the file, whatever the song is played
/// at.
#[test]
fn a_frame_of_the_file_is_the_nearest_one_of_the_song() {
    let mut song = empty();
    add(&mut song, &sound(1, "One.wav", 44_100, 100_000), SLOT);
    song.clips[0].sounds[0].reading.from = Exact::whole(12_345);
    // 12,345 × 48,000 ÷ 44,100 is 13,436.73…, and half of the frames are 6,172.5.
    for (rate, from) in [(44_100, 12_345), (48_000, 13_437), (22_050, 6_173)] {
        let played = song.song(rate).unwrap();
        assert_eq!(played.clips()[0].cuts()[0].from, from, "at {rate}");
    }
}

/// Capturing at a rate at which two frames of the file are one of the song doesn't move
/// anything.
#[test]
fn a_captured_sound_begins_on_the_same_frame() {
    for rate in [22_050, 44_100, 48_000] {
        let mut song = empty();
        add(&mut song, &sound(1, "One.wav", 44_100, 1_000_000), SLOT);
        song.clips[0].sounds[0].reading.from = Exact::whole(12_345);
        let model = song.song(rate).unwrap();
        let mut performance = Performance::new(&model);
        let scene = song.scene(0).unwrap();
        performance.commit(&model, &scene, q(4, 1)).unwrap();
        let end = Occurrence::new(i64::from(rate) * 4);
        performance.press(1, end, timing::Latency::ZERO, model::NoteEvent::on(60));
        let heard = performance.play(&model, 1, end).unwrap().sounds;
        let take = performance.capture(&model, q(12, 1)).unwrap();
        let took = song.with_take(&take);
        assert!(took.clips.len() > 1, "a key was played");
        let clip = took.clips.iter().next_back().unwrap();
        let from = clip.sounds[0].reading.from.as_whole();
        assert_eq!(from, Some(12_345), "at {rate}");
        let again = took.song(rate).unwrap();
        let again = Performance::new(&again).play(&again, 1, end).unwrap();
        assert_eq!(again.sounds, heard, "at {rate}");
        assert!(matches!(heard[0].1, Cue::Sound { begins: true, .. }));
    }
}

/// Two file frames can play as one. The one kept is the one that was launched,
/// even when another clip uses the other frame of the very same file.
#[test]
fn a_take_keeps_the_file_frame_of_the_piece_that_played() {
    for (other, wanted) in [(12_345, 12_346), (12_346, 12_345)] {
        let mut song = empty();
        let one = sound(1, "One.wav", 96_000, 1_000_000);
        add(&mut song, &one, Onto::Slot { track: 0, row: 0 });
        add(&mut song, &one, SLOT);
        song.clips[0].sounds[0].reading.from = Exact::whole(other);
        song.clips[1].sounds[0].reading.from = Exact::whole(wanted);
        let model = song.song(48_000).unwrap();
        assert_eq!(model.clips()[0].cuts()[0].from, 6_173);
        assert_eq!(model.clips()[1].cuts()[0].from, 6_173);

        let mut performance = Performance::new(&model);
        let scene = song.scene(0).unwrap();
        performance.commit(&model, &scene, q(4, 1)).unwrap();
        let end = Occurrence::new(192_000);
        performance.press(1, end, timing::Latency::ZERO, model::NoteEvent::on(60));
        performance.play(&model, 1, end).unwrap();
        let take = performance.capture(&model, q(12, 1)).unwrap();
        let took = song.with_take(&take);
        assert_eq!(took.clips.len(), 3);
        let from = took.clips[2].sounds[0].reading.from;
        assert_eq!(from, Exact::whole(wanted));
        let opened = Project::from_text(&took.to_text()).unwrap();
        let again = opened.song(96_000).unwrap();
        let frame = again.clips()[2].cuts()[0].from;
        assert_eq!(u64::try_from(frame), Ok(wanted));
    }
}

/// The player can follow an edit that is silent at this rate. Sorting the cuts
/// and taking part of the first must both leave the right frame on each piece.
#[test]
fn a_silent_edit_is_kept_even_when_the_original_changes_again_before_capture() {
    let mut song = empty();
    add(&mut song, &sound(1, "One.wav", 96_000, 1_000_000), SLOT);
    let first = song.clips[0].sounds[0].clone();
    let piece = |beat| Cut {
        reading: Reading::new(first.reading.sound, 12_345),
        at: q(beat, 1),
        ..first.clone()
    };
    song.clips[0].sounds = vec![piece(2), piece(6), piece(0)];
    let before = song.song(48_000).unwrap();
    let mut performance = Performance::new(&before);
    let scene = song.scene(0).unwrap();
    performance.commit(&before, &scene, q(4, 1)).unwrap();
    song.clips[0].sounds[0].reading.from = Exact::whole(12_346);
    let after = song.song(48_000).unwrap();
    assert_eq!(before.clips(), after.clips());
    performance
        .follow(&before, &after, Occurrence::new(120_000))
        .unwrap();
    let end = Occurrence::new(192_000);
    performance.press(1, end, timing::Latency::ZERO, model::NoteEvent::on(60));
    performance.play(&after, 1, end).unwrap();
    let take = performance.capture(&after, q(12, 1)).unwrap();
    song.clips[0].sounds[0].reading.from = Exact::whole(12_345);
    let took = song.with_take(&take);
    let cuts = &took.clips[1].sounds;
    let from = [0, 1].map(|cut: usize| cuts[cut].reading.from);
    assert_eq!(from, [12_346, 12_345].map(Exact::whole));
}

#[test]
fn only_a_song_that_plays_sounds_has_them() {
    let mut song = empty();
    song.apply(&Edit::NewClip { track: 0, row: 0 });
    let text = |song: &Project| serde_json::from_str::<Value>(&song.to_text()).unwrap();
    assert_eq!(text(&song).get("sounds"), None);
    assert_eq!(text(&song)["clips"][0].get("sounds"), None);
    add(&mut song, &sound(1, "One.wav", 48_000, 100), Onto::Clip(0));
    assert_eq!(text(&song).get("needs"), None);
    let reading = json!({"sound": song.sounds[0].id, "from": "0"});
    let cut = json!([{"number": 1, "at": "0", "reading": reading}]);
    assert_eq!(text(&song)["clips"][0]["sounds"], cut);
    assert_eq!(Project::from_text(&song.to_text()), Ok(song.clone()));
    song.apply(&Edit::RemoveSounds(0));
    assert_eq!(text(&song)["clips"][0].get("sounds"), None);
}

#[test]
fn a_song_has_its_sounds_where_they_were() {
    let song = Project::from_text(include_str!("songs/4-sounds.json")).unwrap();
    let cuts = song.song(48_000).unwrap().clips()[0].cuts().to_vec();
    assert_eq!(cuts.len(), 2);
    assert_eq!((cuts[0].at, cuts[0].length), (q(0, 1), Some(q(3, 2))));
    assert_eq!((cuts[1].at, cuts[1].offset), (q(2, 1), q(1, 4)));
    assert_eq!(cuts[1].from, 48_000);
}

#[test]
fn a_sound_that_makes_no_sense_is_kept_and_said() {
    let mut song = empty();
    add(&mut song, &sound(1, "One.wav", 48_000, 100), SLOT);
    let mut text: Value = serde_json::from_str(&song.to_text()).unwrap();
    let good = text["clips"][0]["sounds"][0].clone();
    let with = |name: &str, value: Value| {
        let mut bad = good.clone();
        bad[name] = value;
        bad
    };
    text["clips"][0]["sounds"] = json!([
        with("reading", json!({"sound": "00000000000000aa", "from": "0"})),
        with("at", json!("-1")),
        with("length", json!("0")),
        with("offset", json!("-1/2")),
        good,
    ]);
    let Opened { project, mended } = Project::read(&text.to_string()).unwrap();
    assert_eq!(project.clips, song.clips);
    assert_eq!(
        mended,
        ["a sound in One, which can't be played and is kept (4 times)"]
    );
}

/// A song can come from anyone, and says what its files are called.
#[test]
fn a_sound_is_never_looked_for_outside_the_folder() {
    let song = Path::new("songs/jam.song");
    let mut one = sound(0xab, "One.wav", 48_000, 100);
    let there = Path::new("songs").join("Sounds").join("One-abababab.wav");
    assert_eq!(one.beside(song), Some(there));
    for file in [
        "",
        ".",
        "..",
        "../One.wav",
        "/One.wav",
        "a/b.wav",
        "a\\b.wav",
        "C:One.wav",
        "./One.wav",
        "One.wav/",
    ] {
        one.file = file.into();
        assert_eq!(one.beside(song), None, "{file:?}");
    }
}

#[test]
fn a_file_gets_a_name_that_every_system_can_have() {
    for (called, name, file) in [
        ("Take 1.wav", "Take 1", "Take 1-abababab.wav"),
        // The folder keeps Windows from reading a: as a drive prefix.
        ("folder/a:b?.WAV", "a:b?", "a_b_-abababab.wav"),
        ("Größe é.wav", "Größe é", "Größe é-abababab.wav"),
        ("...wav", "..", "-abababab.wav"),
        // It is one of ours, from another song.
        ("Kick-abababab.wav", "Kick", "Kick-abababab.wav"),
        ("Kick-abababababababab.wav", "Kick", "Kick-abababab.wav"),
        (
            "Kick-cdcdcdcd.wav",
            "Kick-cdcdcdcd",
            "Kick-cdcdcdcd-abababab.wav",
        ),
    ] {
        let one = sound(0xab, called, 48_000, 100);
        assert_eq!((&*one.name, &*one.file), (name, file));
    }
    let long = sound(1, &format!("{}.wav", "é".repeat(500)), 48_000, 100);
    assert!(long.file.len() < 200 && long.name.chars().count() <= 100);
}

/// `WebAssembly` has no files to try this on.
#[cfg(not(target_family = "wasm"))]
mod files {
    use std::{fs, path::PathBuf, time::Duration};

    use project::{Checked, Gathered, Id, SoundFile, save};

    use super::*;

    /// A folder of its own, removed afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
            fs::create_dir_all(&folder).expect("a folder");
            Self(folder)
        }

        fn write(&self, name: &str, what: &str) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, what).expect("there is room");
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).expect("its own folder");
        }
    }

    /// What saving a song does first. Returns what is not there afterwards.
    fn gather(
        song: &Project,
        path: &Path,
        find: impl Fn(&Sound) -> Vec<PathBuf>,
    ) -> Vec<(String, String)> {
        let gathered = gather_with(&Checked::default(), song, path, find);
        assert_eq!(gathered.moved, []);
        gathered.left
    }

    fn gather_with(
        checked: &Checked,
        song: &Project,
        path: &Path,
        find: impl Fn(&Sound) -> Vec<PathBuf>,
    ) -> Gathered {
        let sounds = song.heard_sounds();
        let sounds: Vec<_> = sounds.map(|sound| (sound.clone(), find(sound))).collect();
        project::gather(&sounds, path, checked)
    }

    fn of(path: &Path) -> Sound {
        let hash = sound::hash(&fs::read(path).expect("it is there"));
        Sound::new(path, hash, (48_000, 100, 1))
    }

    #[test]
    fn a_read_only_recording_can_be_saved_beside_the_song() {
        let (from, to) = (Folder::new("original"), Folder::new("copy"));
        let one = from.write("One.wav", "one");
        let mut song = empty();
        add(&mut song, &of(&one), SLOT);
        let path = to.0.join("jam.song");
        let original = fs::metadata(&one).unwrap().permissions();
        let mut locked = original.clone();
        locked.set_readonly(true);
        fs::set_permissions(&one, locked).unwrap();
        let missing = gather(&song, &path, |_| vec![one.clone()]);
        let still_locked = fs::metadata(&one).unwrap().permissions().readonly();
        fs::set_permissions(&one, original).unwrap();
        assert!(still_locked);
        assert_eq!(missing, []);
        let there = song.sounds[0].beside(&path).unwrap();
        assert_eq!(fs::read_to_string(there).unwrap(), "one");
    }

    #[test]
    fn a_song_is_saved_with_its_sounds_beside_it() {
        let (from, to) = (Folder::new("from"), Folder::new("to"));
        let one = from.write("One.wav", "one");
        let mut song = empty();
        add(&mut song, &of(&one), SLOT);
        let path = to.0.join("jam.song");
        let find = |_: &Sound| vec![one.clone()];
        assert_eq!(gather(&song, &path, find), []);
        save(&path, &song).unwrap();
        let there = song.sounds[0].beside(&path).unwrap();
        assert_eq!(fs::read_to_string(&there).unwrap(), "one");
        let count = || fs::read_dir(to.0.join("Sounds")).unwrap().count();
        assert_eq!(count(), 1, "nothing half done is left");

        // What is there stays as it is, and nobody has to have it any more.
        fs::remove_file(&one).unwrap();
        assert_eq!(gather(&song, &path, |_| vec![]), []);
        // Another song in the same folder shares it.
        assert_eq!(gather(&song, &to.0.join("other.song"), |_| vec![]), []);
    }

    #[test]
    fn a_sound_that_can_not_be_brought_is_named() {
        let folder = Folder::new("missing");
        let one = folder.write("One.wav", "one");
        let mut song = empty();
        add(&mut song, &of(&one), SLOT);
        let path = folder.0.join("jam.song");
        let missing = |find: &dyn Fn(&Sound) -> Vec<PathBuf>| gather(&song, &path, find);
        let why = |why: &str| vec![("One".to_owned(), why.to_owned())];
        assert_eq!(missing(&|_| vec![]), why("it isn't there any more"));
        // Somebody has changed it meanwhile, so that is another sound.
        let changed = folder.write("One.wav", "two");
        let find = |_: &Sound| vec![folder.0.join("nowhere"), changed.clone()];
        assert_eq!(missing(&find), why("the file has changed since"));
        assert_eq!(
            missing(&|_| vec![folder.0.clone()]),
            why("this is not a file")
        );
        assert_eq!(fs::read_dir(folder.0.join("Sounds")).unwrap().count(), 0);
        // One that nothing plays is nobody's business.
        song.apply(&Edit::RemoveSounds(0));
        assert_eq!(gather(&song, &path, |_| vec![]), []);
    }

    /// The SHA-256 of "one", as `shasum` has it.
    const ONE: &str = "7692c3ad3540bb803c020b3aee66cd8887123234ea0c6e7143c0add73ff431ed";

    /// A song that plays "one", the folder that it is saved in, and the sound's id.
    fn with_one(folder: &Folder) -> (Project, PathBuf, PathBuf, Id) {
        let sounds = folder.0.join("Sounds");
        fs::create_dir_all(&sounds).expect("there is room");
        let mut song = empty();
        let one = Sound::new(Path::new("One.wav"), ONE.into(), (48_000, 100, 1));
        let id = one.id;
        add(&mut song, &one, SLOT);
        (song, folder.0.join("jam.song"), sounds, id)
    }

    fn moved(id: Id, file: &str) -> Gathered {
        Gathered {
            moved: vec![(id, file.into())],
            left: vec![],
        }
    }

    #[test]
    fn a_file_with_the_name_of_a_sound_is_never_changed() {
        let folder = Folder::new("taken");
        let one = folder.write("One.wav", "one");
        let (mut song, path, sounds, id) = with_one(&folder);
        let has = |name: &str| fs::read_to_string(sounds.join(name)).unwrap();
        // As long as the right one, so nothing but its content tells.
        fs::write(sounds.join("One-7692c3ad.wav"), "two").unwrap();
        let find = |_: &Sound| vec![one.clone()];
        let checked = Checked::default();
        let gathered = gather_with(&checked, &song, &path, find);
        assert_eq!(gathered, moved(id, "One-7692c3ad3540bb80.wav"));
        assert_eq!(has("One-7692c3ad.wav"), "two");
        assert_eq!(has("One-7692c3ad3540bb80.wav"), "one");

        // Another song of the folder finds it there, and nobody needs the first any more.
        fs::remove_file(&one).unwrap();
        assert_eq!(
            gather_with(&Checked::default(), &song, &path, find),
            gathered
        );
        song.move_sounds(&gathered.moved);
        assert_eq!(
            gather_with(&checked, &song, &path, find),
            Gathered::default()
        );
        assert_eq!(
            fs::read_dir(&sounds).unwrap().count(),
            2,
            "nothing is left over"
        );

        // It can happen again, and a folder is in the way like anything else.
        let one = folder.write("One.wav", "one");
        fs::write(sounds.join("One-7692c3ad3540bb80.wav"), "three").unwrap();
        let longer = "One-7692c3ad3540bb803c020b3aee66cd88.wav";
        fs::create_dir(sounds.join(longer)).unwrap();
        let gathered = gather_with(&checked, &song, &path, |_| vec![one.clone()]);
        assert_eq!(gathered, moved(id, &format!("One-{ONE}.wav")));
        assert_eq!(has("One-7692c3ad3540bb80.wav"), "three");
        assert!(sounds.join(longer).is_dir());

        // Then there are no more names, and the song says why it has to do without.
        song.move_sounds(&gathered.moved);
        fs::write(sounds.join(&song.sounds[0].file), "four").unwrap();
        let gathered = gather_with(&checked, &song, &path, |_| vec![one.clone()]);
        let why = "the file has something else in it now";
        assert_eq!(gathered.left, [("One".to_owned(), why.to_owned())]);
        assert_eq!(gathered.moved, []);
        assert_eq!(has(&song.sounds[0].file), "four");
    }

    /// A large file takes a while, and it was read when the song was opened.
    #[test]
    fn a_file_is_not_read_again_until_it_changes() {
        let folder = Folder::new("known");
        let (song, path, sounds, _) = with_one(&folder);
        let there = sounds.join("One-7692c3ad.wav");
        fs::write(&there, "one").unwrap();
        let checked = Checked::default();
        assert_eq!(checked.known(&there), None);
        let left = || gather_with(&checked, &song, &path, |_| vec![]).left.len();
        assert_eq!(left(), 0);
        assert_eq!(checked.known(&there).as_deref(), Some(ONE));

        // Nobody can see this without reading it, so whoever says it is right has not.
        let time = fs::metadata(&there).unwrap().modified().unwrap();
        let change = |what: &str, time| {
            fs::write(&there, what).unwrap();
            let file = fs::File::options().write(true).open(&there).unwrap();
            file.set_modified(time).unwrap();
        };
        change("two", time);
        assert_eq!(left(), 0);
        // Another time is seen, and so is another size.
        change("two", time + Duration::from_secs(1));
        assert_eq!(
            (left(), checked.known(&there).as_deref() == Some(ONE)),
            (1, false)
        );
        change("one", time);
        assert_eq!(left(), 0);
        change("none", time);
        assert_eq!(left(), 1);
        fs::remove_file(&there).unwrap();
        assert_eq!(checked.known(&there), None);
    }

    /// Whoever writes a sound there knows what is in it, and so does everybody after that.
    #[test]
    fn a_file_that_was_just_written_is_known() {
        let folder = Folder::new("written");
        let one = folder.write("One.wav", "one");
        let (song, path, sounds, _) = with_one(&folder);
        let checked = Checked::default();
        let gathered = gather_with(&checked, &song, &path, |_| vec![one.clone()]);
        assert_eq!(gathered, Gathered::default());
        let there = sounds.join("One-7692c3ad.wav");
        assert_eq!(checked.clone().known(&there).as_deref(), Some(ONE));
        let other = folder.write("Two.wav", "two");
        checked.remember(
            &other,
            &SoundFile::open(&other).unwrap(),
            "what the writer says",
        );
        assert_eq!(checked.hash_of(&other).unwrap(), "what the writer says");
        assert!(checked.hash_of(&folder.0).is_err(), "that is no file");
    }

    /// Nothing that anybody does will change that while the song is saved.
    #[test]
    fn a_song_is_saved_without_its_sounds_if_there_is_no_folder_for_them() {
        let folder = Folder::new("plain");
        let one = folder.write("One.wav", "one");
        let (song, path, sounds, _) = with_one(&folder);
        let why = [("One".to_owned(), "Sounds is not a folder".to_owned())];
        fs::remove_dir(&sounds).unwrap();
        fs::write(&sounds, "a plain file").unwrap();
        assert_eq!(gather(&song, &path, |_| vec![one.clone()]), why);
        assert_eq!(fs::read_to_string(&sounds).unwrap(), "a plain file");
        fs::remove_file(&sounds).unwrap();
        // A link that leads nowhere is in the way as well, and looks as if nothing was.
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(folder.0.join("nowhere"), &sounds).unwrap();
            assert_eq!(gather(&song, &path, |_| vec![one.clone()]), why);
            fs::remove_file(&sounds).unwrap();
        }
        assert_eq!(gather(&song, &path, |_| vec![one.clone()]), []);
    }

    /// A program that stops in the middle of saving leaves half a file behind.
    #[test]
    fn what_a_crash_has_left_behind_is_in_nobodys_way() {
        let folder = Folder::new("half");
        let one = folder.write("One.wav", "one");
        let (song, path, sounds, _) = with_one(&folder);
        let half = sounds.join("One-7692c3ad.wav.0123456789abcdef.part");
        fs::write(&half, "on").unwrap();
        assert_eq!(gather(&song, &path, |_| vec![one.clone()]), []);
        let has = |name: &str| fs::read_to_string(sounds.join(name)).unwrap();
        assert_eq!(has("One-7692c3ad.wav"), "one");
        assert_eq!(fs::read_to_string(&half).unwrap(), "on");
    }

    /// Nobody could play it, and nobody has to read all of it to know that.
    #[test]
    fn a_file_that_is_too_large_for_a_sound_is_not_read() {
        let folder = Folder::new("huge");
        let one = folder.write("One.wav", "one");
        let (song, path, sounds, id) = with_one(&folder);
        let there = sounds.join("One-7692c3ad.wav");
        let huge = fs::File::create(&there).unwrap();
        // It takes no room on the disk.
        huge.set_len((4 << 30) + 8).unwrap();
        let checked = Checked::default();
        let why = checked.hash_of(&there).unwrap_err().to_string();
        assert_eq!(why, "the file is too large");
        assert_eq!(checked.read(&there).unwrap_err().to_string(), why);
        assert_eq!(SoundFile::open(&there).unwrap_err().to_string(), why);
        assert_eq!(
            gather(&song, &path, |_| vec![]),
            [("One".to_owned(), why.clone())]
        );
        // Nor is it copied from somewhere else.
        let elsewhere = folder.0.join("elsewhere").join("jam.song");
        let left = gather(&song, &elsewhere, |_| vec![there.clone()]);
        assert_eq!(left, [("One".to_owned(), why)]);
        let gathered = gather_with(&checked, &song, &path, |_| vec![one.clone()]);
        assert_eq!(gathered, moved(id, "One-7692c3ad3540bb80.wav"));
    }

    /// A stranger's song can call its hash anything.
    #[test]
    fn a_hash_can_not_lead_out_of_the_folder() {
        let folder = Folder::new("way");
        let (mut song, path, sounds, _) = with_one(&folder);
        song.sounds[0].hash = "/../../a/../../b/../../c/../../d".into();
        fs::write(sounds.join("One-7692c3ad.wav"), "two").unwrap();
        assert!(
            song.sounds[0]
                .places(&path)
                .all(|place| place.parent() == Some(&sounds))
        );
        let find = |_: &Sound| vec![sounds.join("One-7692c3ad.wav")];
        assert_eq!(gather(&song, &path, find).len(), 1);
    }
}

#[test]
fn a_longer_clip_is_heard_for_longer() {
    let mut song = empty();
    add(&mut song, &sound(1, "One.wav", 48_000, 480_000), SLOT);
    let clip = Clip::clone(&song.clips[0]);
    song.apply(&Edit::Length {
        clip: 0,
        length: q(1, 1),
    });
    song.apply(&Edit::Length {
        clip: 0,
        length: clip.length,
    });
    assert_eq!(song.clips[0], clip);
}
