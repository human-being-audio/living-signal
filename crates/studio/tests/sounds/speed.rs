//! A file can have completely different playback and original samples.

use super::{
    Command, Folder, Frame, RATE, Reading, START, Studio, add, empty, find, fs, q, read, second,
    studio,
};
use model::Speed;
use project::{Edit, SoundChange, SoundSettings};
use std::time::{Duration, Instant};

fn slow(s: &Studio) -> Edit {
    let change = SoundChange::Set(SoundSettings {
        speed: Speed::new(1, 2),
        reverse: Some(true),
        ..SoundSettings::default()
    });
    s.project()
        .edit_sound(0, None, RATE, change)
        .expect("a selected sound")
}

fn mix(s: &mut Studio, folder: &Folder, name: &str) -> Vec<Frame> {
    let out = folder.0.join(name);
    fs::create_dir_all(&out).expect("a new folder");
    s.act(Command::Export(out));
    let start = Instant::now();
    while s.exporting().is_some() {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(2));
        s.look();
    }
    let file = fs::read(s.exported().expect("an export").join("Mix.wav")).expect("the mix");
    sound::Recording::read(&file).expect("a wave file").frames
}

#[test]
fn the_speed_is_heard_undone_and_printed_from_the_saved_original_after_reopening() {
    let folder = Folder::new("actual-speed");
    let (path, noise) = folder.noise("Bell.wav", 878, 48_000);
    fs::write(&path, sound::write(96_000, &noise)).unwrap();
    let (mut s, room) = studio(empty());
    add(&mut s, &path, START);
    let before = s.project().clone();
    let edit = slow(&s);
    s.act(Command::Edit(edit.clone()));
    assert_eq!(s.project(), &before);
    assert!(s.problem().unwrap().contains("loading"));
    read(&mut s);
    s.act(Command::Edit(edit));
    assert_eq!(s.problem(), None);
    let after = s.project().clone();
    // A 96 kHz file at half speed into 48 kHz reads one original
    // per sample, from the far end. Both beats fit inside the bar.
    let expected: Vec<_> = noise.into_iter().rev().collect();
    assert_eq!(s.project().clips[0].length, q(4, 1));
    s.act(Command::Play);
    second(&mut s, &room);
    second(&mut s, &room);
    assert!(find(&room.heard(), &expected).is_some());
    s.act(Command::Undo);
    assert_eq!(s.project(), &before);
    s.act(Command::Redo);
    read(&mut s);
    assert_eq!(s.project(), &after);
    s.act(Command::PlayFrom(q(0, 1)));
    second(&mut s, &room);
    second(&mut s, &room);
    let heard = room.heard();
    assert!(find(&heard, &expected[128..]).is_some());
    s.act(Command::Stop);
    let song = folder.0.join("Take.song");
    s.act(Command::SaveAs(song.clone()));
    read(&mut s);
    assert_eq!(s.problem(), None);
    fs::remove_file(&path).unwrap();
    drop(s);
    let (mut again, _room) = studio(empty());
    again.act(Command::Open(song));
    read(&mut again);
    assert_eq!(again.problem(), None);
    let id = again.project().clips[0].sounds[0].reading.sound;
    let Some(Reading::Ready(view)) = again.reading_id(id) else {
        panic!("the saved file should play")
    };
    assert_eq!(
        view.original(96_000).unwrap().whole().unwrap().len(),
        48_000
    );
    let printed = mix(&mut again, &folder, "heard");
    assert_eq!(find(&printed, &expected), Some(0));
    assert!(printed[48_000..].iter().flatten().all(|x| x.abs() <= 0.0));
}

#[test]
fn replacing_the_original_cannot_let_a_speed_edit_take_over() {
    let folder = Folder::new("wrong-speed");
    let (path, noise) = folder.noise("Bell.wav", 59, 9000);
    fs::write(&path, sound::write(96_000, &noise)).unwrap();
    let (mut s, _room) = studio(empty());
    add(&mut s, &path, START);
    let before = s.project().clone();
    let id = before.clips[0].sounds[0].reading.sound;
    let before_id = match s.reading_id(id) {
        Some(Reading::Ready(view)) => view.id(),
        _ => panic!("a prepared clip"),
    };
    fs::write(&path, sound::write(96_000, &vec![[0.0; 2]; 9000])).unwrap();
    let edit = slow(&s);
    s.act(Command::Edit(edit.clone()));
    read(&mut s);
    s.act(Command::Edit(edit));
    assert!(
        s.problem()
            .is_some_and(|p| p.contains("Bell") && !p.contains("loading"))
    );
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_name(), Some("Add sound"));
    assert!(matches!(s.reading_id(id),Some(Reading::Ready(view)) if view.id()==before_id));
}

fn at_256_frames(project: project::Project) -> (Studio, studio::Rehearsal) {
    use studio::{Buffer, Rehearsal, Venue};
    let mut room = Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let s = Studio::new(project, Box::new(room.clone()));
    assert_eq!(s.sample_rate(), 48_000);
    assert_eq!(s.buffer(), Buffer::Frames256);
    (s, room)
}
fn shared_file() -> (Folder, std::path::PathBuf, Studio) {
    let folder = Folder::new(&format!("shared-speed-{}", project::Id::new()));
    let path = folder.0.join("Bell.wav");
    fs::write(&path, sound::write(96_000, &vec![[0.0; 2]; 24_000])).expect("room for a WAV");
    let (mut s, _) = at_256_frames(empty());
    add(&mut s, &path, START);
    add(
        &mut s,
        &path,
        project::Onto::At {
            track: 1,
            at: q(0, 1),
        },
    );
    assert_eq!(s.project().sounds.len(), 1);
    assert_eq!(s.project().clips.len(), 2);
    assert_eq!(
        s.project().clips[0].sounds[0].reading.sound,
        s.project().clips[1].sounds[0].reading.sound
    );
    (folder, path, s)
}

#[test]
fn every_new_speed_needs_the_original_even_when_another_cut_already_uses_it() {
    let (folder, path, s) = shared_file();
    let original = s.project().clips[0].sounds[0].reading.sound;
    let mut song = s.project().clone();
    song.apply(&slow(&s));
    let file = folder.0.join("Missing.song");
    project::save(&file, &song).unwrap();
    fs::remove_file(path).unwrap();
    let (mut opened, _room) = at_256_frames(empty());
    opened.act(Command::Open(file));
    read(&mut opened);
    assert!(matches!(
        opened.reading_id(original),
        Some(Reading::Missing(_))
    ));
    let old = opened.project().clone();
    let change = |clip, speed| {
        old.edit_sound(
            clip,
            None,
            RATE,
            SoundChange::Set(SoundSettings {
                speed: Some(speed),
                ..SoundSettings::default()
            }),
        )
        .unwrap()
    };
    // Ordinary to double on the other cut, then half to double on the first.
    for clip in [1, 0] {
        opened.act(Command::Edit(change(clip, Speed::new(2, 1).unwrap())));
        assert_eq!(opened.project(), &old);
        assert_eq!(opened.undo_name(), None);
    }
    opened.act(Command::Edit(change(0, Speed::NORMAL)));
    assert!(opened.project().sped_sounds().is_empty());
    opened.act(Command::Undo);
    assert_eq!(opened.project(), &old);
}

#[test]
fn a_verified_drop_retries_a_failed_preview_without_replacing_playback() {
    let (folder, path, mut s) = shared_file();
    let id = s.project().clips[0].sounds[0].reading.sound;
    let Some(Reading::Ready(playback)) = s.reading_id(id) else {
        panic!("ordinary playback")
    };
    let old = playback.id();
    let half = Speed::new(1, 2).unwrap();
    let bytes = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(s.prepare_original(id).unwrap().is_none());
    read(&mut s);
    assert!(s.prepare_original(id).unwrap_err().contains("Bell"));
    assert!(matches!(
        s.reading_at_speed(id, half),
        Some(Reading::Missing(_))
    ));
    assert!(matches!(
        s.reading_at_speed(id, Speed::NORMAL),
        Some(Reading::Ready(_))
    ));
    assert!(matches!(s.reading_id(id), Some(Reading::Ready(_))));
    let good = folder.0.join("Correct.wav");
    fs::write(&good, bytes).unwrap();
    add(
        &mut s,
        &good,
        project::Onto::At {
            track: 0,
            at: q(12, 1),
        },
    );
    assert_eq!(s.project().clips.len(), 3);
    assert_eq!(s.project().sounds.len(), 1);
    assert_eq!(s.project().clips[2].sounds[0].reading.sound, id);
    assert!(s.prepare_original(id).unwrap().is_none());
    read(&mut s);
    let original = s.prepare_original(id).unwrap().unwrap();
    for result in [s.reading_id(id), s.reading_at_speed(id, half)] {
        let Some(Reading::Ready(view)) = result else {
            panic!("prepared preview")
        };
        assert_eq!(view.id(), old);
        assert_eq!(view.original(96_000).unwrap().id(), original.id());
    }
}

#[test]
fn a_batch_prepares_only_new_originals_and_reports_the_whole_change_together() {
    let (folder, _, mut s) = shared_file();
    let other = folder.0.join("Accent.wav");
    fs::write(&other, sound::write(88_200, &vec![[0.5; 2]; 22_050])).unwrap();
    add(
        &mut s,
        &other,
        project::Onto::At {
            track: 1,
            at: q(4, 1),
        },
    );
    let ids = s.project().sounds.iter().map(|file| file.id).collect();
    let before = s.project().clone();
    assert!(
        s.prepare_originals(&std::collections::BTreeSet::new())
            .unwrap()
    );
    assert_eq!(s.reads(), 0);
    assert!(!s.prepare_originals(&ids).unwrap());
    assert_eq!(s.reads(), 2);
    assert!(!s.prepare_originals(&ids).unwrap());
    assert_eq!(s.reads(), 2);
    read(&mut s);
    assert!(s.prepare_originals(&ids).unwrap());
    assert_eq!(s.reads(), 0);
    for file in &before.sounds {
        let Some(Reading::Ready(view)) = s.reading_at_speed(file.id, Speed::new(1, 2).unwrap())
        else {
            panic!("prepared original");
        };
        assert_eq!(view.original(file.rate).unwrap().rate(), file.rate);
    }
    assert_eq!(s.project(), &before);
}
