//! No cut keeps the file in this song. Only the keys do.
#[path = "sampler/editor.rs"]
mod editor;
#[path = "sampler/presets.rs"]
mod presets;

use super::{
    Command, Folder, Frame, Project, RATE, Rehearsal, Studio, empty, find, fs, q, read, second,
    studio,
};
use project::{Clip, Device, Exact, Note, Placement, Reading, Sound};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn written(folder: &Folder, frames: usize) -> (PathBuf, Vec<Frame>) {
    let (path, noise) = folder.noise("Attack.wav", 731, frames);
    let hash = sound::hash(&fs::read(&path).expect("original"));
    let file = Sound::new(&path, hash, (RATE, frames as u64, 2));
    let song = folder.0.join("Keys.song");
    fs::create_dir(folder.0.join("Sounds")).expect("media");
    fs::rename(path, file.beside(&song).expect("relative")).expect("place it");
    let mut p = empty();
    p.speed = q(120, 1);
    let length = q(2, 1);
    p.clips.push(Clip {
        length,
        notes: vec![Note {
            key: 60,
            length,
            ..Note::default()
        }],
        ..Clip::default()
    });
    p.tracks[0].placements.push(Placement {
        length,
        ..Placement::default()
    });
    let mut r = Reading::new(file.id, frames as u64 - 13_000);
    r.to = Some(Exact::whole(frames as u64 - 1000));
    r.backwards = true;
    p.tracks[0].devices.push(Device::sampler(r));
    p.sounds.push(file);
    project::save(&song, &p).expect("write song");
    let picked = noise[frames - 13_000..frames - 1000]
        .iter()
        .copied()
        .rev()
        .collect();
    (song, picked)
}

fn open(song: &Path) -> (Studio, Rehearsal) {
    let (mut s, room) = studio(Project::default());
    s.act(Command::Open(song.to_owned()));
    read(&mut s);
    (s, room)
}

fn plays(s: &mut Studio, room: &Rehearsal, expected: &[Frame]) {
    assert_eq!(s.missing(), []);
    assert_eq!(s.problem(), None);
    s.act(Command::PlayFrom(q(0, 1)));
    second(s, room);
    let actual = room.heard();
    assert!(
        find(&actual, expected).is_some(),
        "{} frames, {:?}",
        actual.len(),
        s.problem()
    );
    s.act(Command::Stop);
    second(s, room);
    drop(room.heard());
}

fn finished(s: &mut Studio) {
    let now = Instant::now();
    while s.bounce_progress().is_some() || s.exporting().is_some() || s.reads() > 0 {
        assert!(now.elapsed() < Duration::from_secs(30));
        s.look();
        std::thread::yield_now();
    }
}

fn export(s: &mut Studio, folder: &Path) -> Vec<Frame> {
    let dest = folder.join("Print");
    fs::create_dir(&dest).expect("destination");
    s.act(Command::Export(dest));
    finished(s);
    let mix = fs::read(s.exported().expect("export").join("Mix.wav")).expect("mix");
    sound::Recording::read(&mix).expect("wav").frames
}

#[test]
fn the_keys_alone_can_keep_a_sound_after_moving_the_song() {
    let source = Folder::new("keys-alone");
    let to = Folder::new("moved-keys");
    let (song, expected) = written(&source, 1_200_000);
    let (mut s, room) = open(&song);
    assert_eq!(s.project().samples().count(), 1);
    assert_eq!(s.project().clips[0].sounds, []);
    plays(&mut s, &room, &expected);
    let moved = to.0.join("Moved.song");
    s.act(Command::SaveAs(moved.clone()));
    read(&mut s);
    assert_eq!(s.problem(), None);
    drop(s);
    drop(source);
    let (mut s, room) = open(&moved);
    plays(&mut s, &room, &expected);
    assert_eq!(export(&mut s, &to.0)[..expected.len()], expected);
    assert_eq!(s.problem(), None);
}

#[test]
fn a_sample_prints_just_the_strike_and_undo_gives_back_the_keys() {
    let source = Folder::new("keys-bounced");
    let (song, expected) = written(&source, 14_000);
    let (mut s, room) = open(&song);
    s.keep_in(project::Vault::open(&source.0.join("vault")).unwrap());
    let before = s.project().clone();
    let which = before.tracks[0].placements[0];
    s.act(Command::Bounce(vec![(0, which)]));
    finished(&mut s);
    assert_eq!(s.problem(), None);
    assert_eq!(s.undo_name(), Some("Bounce in place"));
    let placed = s.project().tracks[0].placements[0];
    assert_eq!(s.project().clips[placed.clip as usize].sounds.len(), 1);
    plays(&mut s, &room, &expected);
    s.act(Command::Undo);
    read(&mut s);
    assert_eq!(s.project(), &before);
    plays(&mut s, &room, &expected);
}

#[test]
fn a_missing_sample_cannot_be_bounced_to_silence_and_the_export_names_it() {
    let source = Folder::new("keys-missing");
    let (song, _) = written(&source, 20_000);
    fs::remove_dir_all(source.0.join("Sounds")).unwrap();
    let (mut s, _room) = open(&song);
    assert_eq!(s.missing(), [(0, 0)]);
    assert!(s.problems().any(|reason| reason.contains("Attack")));
    let before = s.project().clone();
    let which = before.tracks[0].placements[0];
    s.act(Command::Bounce(vec![(0, which)]));
    finished(&mut s);
    assert_eq!(s.project(), &before);
    assert!(
        s.problems()
            .any(|reason| reason.contains("Nothing was bounced"))
    );
    let mix = export(&mut s, &source.0);
    assert!(mix.iter().flatten().all(|v| v.abs() == 0.));
    assert!(
        s.problems()
            .any(|reason| reason.contains("without") && reason.contains("Sampler"))
    );
}

#[test]
fn a_sample_that_cannot_be_prepared_is_named_even_if_the_file_is_readable() {
    let folder = Folder::new("keys-headroom");
    let (song, _) = written(&folder, 16_384);
    let mut p = Project::from_text(&fs::read_to_string(&song).unwrap()).unwrap();
    let file = p.sounds[0].beside(&song).unwrap();
    let mut data = vec![[0.125; 2]; 16_384];
    data[12345][0] = f32::MAX / 512.;
    let bytes = sound::write(RATE, &data);
    fs::write(&file, &bytes).unwrap();
    p.sounds[0].hash = sound::hash(&bytes);
    project::save(&song, &p).unwrap();
    let (mut s, _) = open(&song);
    assert_eq!(s.missing(), [(0, 0)]);
    assert!(matches!(
        s.reading_id(p.sounds[0].id),
        Some(studio::Reading::Ready(_))
    ));
    assert!(
        s.problems()
            .any(|why| why.contains("Sampler could not prepare") && why.contains("Attack"))
    );
    s.act(Command::Edit(project::Edit::Chain {
        track: 0,
        change: project::Chain::Remove(0),
    }));
    read(&mut s);
    assert_eq!(s.problem(), None);
    assert_eq!(s.missing(), []);
}
