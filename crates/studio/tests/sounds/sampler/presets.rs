//! The only copy of a selection left after a recall is the
//! copy brought back from the rack. The player, exporter and
//! recovered song must all hear it.

use super::{
    Command, Device, Duration, Folder, Frame, Instant, Path, PathBuf, Project, Studio, export,
    find, fs, open, plays, read, studio, written,
};
use crate::computer::Computer;
use project::{Edit, Id, Layer, Vault, racks::INSTRUMENT};
use studio::{Output, RackFile, RackResult, Venue};

fn save(rack: Id, path: &Path) -> Command {
    Command::RackFile(RackFile::Save {
        rack,
        path: path.to_owned(),
    })
}

fn load(track: Id, path: &Path) -> Command {
    Command::RackFile(RackFile::Load {
        on: Some(track),
        path: path.to_owned(),
    })
}

fn done(s: &mut Studio) -> Option<RackResult> {
    let start = Instant::now();
    while s.rack_file().is_some() {
        assert!(start.elapsed() < Duration::from_secs(30));
        s.look();
        std::thread::yield_now();
    }
    read(s);
    s.take_rack_result()
}

fn loaded(s: &mut Studio, at: usize, path: &Path) -> Id {
    let track = s.project().tracks[at].id;
    s.act(load(track, path));
    let result = done(s);
    assert!(result.is_some(), "{:?}", s.problem());
    assert_eq!(
        result,
        Some(RackResult::Loaded {
            on: Some(track),
            rack: s.project().tracks[at].devices[0].id,
            path: path.to_owned(),
        })
    );
    s.project().tracks[at].devices[1]
        .reading
        .as_ref()
        .expect("sample")
        .sound
}

fn source(dir: &Folder, frames: usize) -> (PathBuf, Vec<Frame>) {
    let (song, expected) = written(dir, frames);
    let mut p = project::open(&song).expect("song").project;
    let chain = Layer::new("Attack");
    let rack = Device::rack(INSTRUMENT, vec![chain.clone()]);
    let sample = p.tracks[0].devices.pop().expect("instrument");
    p.tracks[0].devices = vec![rack, sample.inside(&chain)];
    project::save(&song, &p).expect("add a rack");
    (song, expected)
}

fn packed(dir: &Folder, frames: usize) -> (PathBuf, Project, Vec<Frame>) {
    let original = Folder::new("rack-original");
    let (song, expected) = source(&original, frames);
    let (mut s, _) = open(&song);
    let rack = s.project().tracks[0].devices[0].id;
    let path = dir.0.join("Plectrum.rack");
    s.act(save(rack, &path));
    assert!(
        matches!(done(&mut s), Some(RackResult::Saved { .. })),
        "{:?}",
        s.problem()
    );
    let mut p = s.project().clone();
    p.tracks[0].devices.clear();
    p.sounds = project::List::default();
    (path, p, expected)
}

fn copies(dir: &Path) -> Vec<PathBuf> {
    fs::read_dir(dir)
        .expect("recording folder")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|s| s == "wav"))
        .collect()
}

#[test]
fn two_recalls_one_private_copy_then_recovery_and_a_song_on_its_own() {
    let rack = Folder::new("pack-long");
    let (path, p, expected) = packed(&rack, 1_200_000);
    let vault = Folder::new("rack-vault");
    let (mut s, room) = studio(p.clone());
    s.keep_in(Vault::open(&vault.0).unwrap());
    let first = loaded(&mut s, 0, &path);
    assert_eq!(s.undo_name(), Some("Load rack"));
    s.act(Command::Undo);
    assert_eq!(s.project(), &p);
    s.act(Command::Redo);
    read(&mut s);
    let second = loaded(&mut s, 1, &path);
    assert_ne!(first, second);
    assert_eq!(s.project().sounds.len(), 2);
    assert_eq!(s.project().sounds[0].frames, 12_000);
    drop(rack);
    let files = copies(&vault.0);
    assert_eq!(files.len(), 1);
    let bytes = fs::read(&files[0]).unwrap();
    assert_eq!(
        bytes,
        sound::write(48_000, &expected.iter().rev().copied().collect::<Vec<_>>())
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&files[0]).unwrap().permissions().mode() & 0o077,
            0
        );
    }
    plays(&mut s, &room, &expected);
    assert!(s.settle());
    s.close();
    drop(s);

    let reopened = Vault::open(&vault.0).unwrap();
    let lost = reopened.lost().into_iter().next().unwrap().read().unwrap();
    let (mut s, room) = studio(Project::default());
    s.recover(lost).expect("fresh studio");
    read(&mut s);
    plays(&mut s, &room, &expected);
    let target = Folder::new("rack-song");
    let song = target.0.join("Pluck.song");
    let other = s.project().sounds[0].beside(&song).unwrap();
    fs::create_dir_all(other.parent().unwrap()).unwrap();
    fs::write(&other, b"another song").unwrap();
    s.act(Command::SaveAs(song.clone()));
    read(&mut s);
    let renamed = &s.project().sounds[0].file;
    assert_eq!(renamed, &s.project().sounds[1].file);
    let notice = format!(
        "Another file had the name of a sound and was left alone: Attack is saved as {renamed}"
    );
    assert_eq!(s.problem(), Some(notice.as_str()));
    assert!(!s.is_unsaved());
    assert_eq!(fs::read(&other).unwrap(), b"another song");
    assert_eq!(copies(&target.0.join("Sounds")).len(), 2);
    s.close();
    drop((s, reopened, vault));

    let (mut s, room) = open(&song);
    plays(&mut s, &room, &expected);
    assert!(find(&export(&mut s, &target.0), &expected).is_some());
}

#[test]
fn a_cached_recording_cannot_replace_a_missing_or_changed_original_on_save() {
    let folder = Folder::new("changed-sample");
    let (song, _) = source(&folder, 24_000);
    let (mut s, _) = open(&song);
    let file = s.project().sounds[0].beside(&song).unwrap();
    let rack = s.project().tracks[0].devices[0].id;
    let path = folder.0.join("Saved.rack");
    s.act(save(rack, &path));
    assert!(matches!(done(&mut s), Some(RackResult::Saved { .. })));
    let written = fs::read(&path).unwrap();
    for present in [true, false] {
        if present {
            fs::write(&file, sound::write(48_000, &vec![[0.; 2]; 24_000])).unwrap();
        } else {
            fs::remove_file(&file).unwrap();
        }
        s.act(save(rack, &path));
        assert_eq!(done(&mut s), None);
        assert!(
            s.rack_file_problem()
                .is_some_and(|why| why.contains("original recording"))
        );
        assert_eq!(fs::read(&path).unwrap(), written);
    }
}

#[test]
fn a_bad_target_or_a_song_that_changed_keeps_no_files_or_handles() {
    let rack = Folder::new("rack-bad-target");
    let (path, p, expected) = packed(&rack, 24_000);
    let target = p.tracks[0].id;
    let vault = Folder::new("rack-no-draft");
    let (mut s, room) = studio(p.clone());
    s.keep_in(Vault::open(&vault.0).unwrap());
    s.act(load(Id::new(), &path));
    assert_eq!(done(&mut s), None);
    assert_eq!(s.project(), &p);
    assert_eq!(copies(&vault.0), Vec::<PathBuf>::new());
    assert_eq!(s.undo_name(), None);

    s.act(load(target, &path));
    s.act(Command::Edit(Edit::AddTrack));
    s.act(Command::Undo);
    assert_eq!(done(&mut s), None);
    assert!(
        s.rack_file_problem()
            .is_some_and(|why| why.contains("song changed"))
    );
    assert_eq!(s.project(), &p);
    assert_eq!(copies(&vault.0), Vec::<PathBuf>::new());
    loaded(&mut s, 0, &path);
    assert_eq!(copies(&vault.0).len(), 1);
    plays(&mut s, &room, &expected);
}

#[test]
fn a_rate_change_or_a_new_recording_folder_drops_the_draft() {
    let rack = Folder::new("rack-new-rate");
    let (path, p, expected) = packed(&rack, 24_000);
    let target = p.tracks[0].id;
    let vault = Folder::new("rack-new-folder");
    let computer = Computer::new(vec![]);
    let slow = computer
        .outputs()
        .iter()
        .flat_map(Output::pairs)
        .find(|pair| pair.name() == Computer::SLOW)
        .unwrap();
    let mut s = Studio::new(p.clone(), Box::new(computer));
    s.look();
    s.act(load(target, &path));
    s.keep_in(Vault::open(&vault.0).unwrap());
    assert_eq!(done(&mut s), None);
    assert_eq!(s.project(), &p);

    s.act(load(target, &path));
    s.act(Command::Output(slow));
    assert_eq!(s.sample_rate(), 44_100);
    assert_eq!(done(&mut s), None);
    assert_eq!(s.project(), &p);
    assert_eq!(copies(&vault.0), Vec::<PathBuf>::new());

    loaded(&mut s, 0, &path);
    let copies = copies(&vault.0);
    assert_eq!(copies.len(), 1);
    let bytes = fs::read(&copies[0]).unwrap();
    let full = sound::Recording::read(&bytes).unwrap();
    assert_eq!(full.rate, 48_000);
    assert_eq!(
        full.frames,
        expected.iter().rev().copied().collect::<Vec<_>>()
    );
    assert_eq!(s.project().sounds[0].rate, 48_000);
    assert_eq!(s.missing(), []);
}

#[test]
fn a_recall_without_a_vault_keeps_its_audio_through_an_undo() {
    let rack = Folder::new("passing-rack");
    let (path, p, expected) = packed(&rack, 24_000);
    let (mut s, room) = studio(p);
    loaded(&mut s, 0, &path);
    drop(rack);
    s.act(Command::Undo);
    assert!(s.project().sounds.is_empty());
    s.act(Command::Redo);
    read(&mut s);
    plays(&mut s, &room, &expected);
    let dir = Folder::new("passing-song");
    let here = dir.0.join("Here.song");
    s.act(Command::SaveAs(here.clone()));
    read(&mut s);
    assert_eq!(s.problem(), None);
    drop(s);
    let (mut s, room) = open(&here);
    plays(&mut s, &room, &expected);
}

#[test]
fn a_matching_external_import_can_disappear_after_recall() {
    let rack = Folder::new("pack-equal");
    let (path, p, expected) = packed(&rack, 24_000);
    let original = expected.iter().rev().copied().collect::<Vec<_>>();
    let file = rack.0.join("Unrelated.wav");
    fs::write(&file, sound::write(48_000, &original)).unwrap();
    let vault = Folder::new("store-equal");
    let (mut s, room) = studio(p);
    s.keep_in(Vault::open(&vault.0).unwrap());
    crate::add(&mut s, &file, project::Onto::Slot { track: 1, row: 0 });
    assert_eq!(s.project().sounds.len(), 1);
    loaded(&mut s, 0, &path);
    assert_eq!(s.project().sounds[0].hash, s.project().sounds[1].hash);
    assert_eq!(copies(&vault.0).len(), 1);
    drop(rack);
    let save_to = Folder::new("sound-with-equal");
    let song = save_to.0.join("Copy.song");
    s.act(Command::SaveAs(song.clone()));
    read(&mut s);
    assert_eq!(s.problem(), None);
    plays(&mut s, &room, &expected);
    drop((s, vault));
    let (mut s, room) = open(&song);
    plays(&mut s, &room, &expected);
}

#[test]
fn a_refused_recall_leaves_the_known_path_to_equal_bytes_untouched() {
    let rack = Folder::new("pack-refused-equal");
    let (path, p, expected) = packed(&rack, 24_000);
    let original = expected.iter().rev().copied().collect::<Vec<_>>();
    let file = rack.0.join("Other.wav");
    fs::write(&file, sound::write(48_000, &original)).unwrap();
    let (mut s, _) = studio(p);
    crate::add(&mut s, &file, project::Onto::Slot { track: 1, row: 0 });
    s.act(load(Id::new(), &path));
    assert_eq!(done(&mut s), None);
    let dir = Folder::new("rollback-other");
    let here = dir.0.join("Old.song");
    s.act(Command::SaveAs(here.clone()));
    read(&mut s);
    assert!(!s.is_unsaved());
    assert_eq!(copies(&dir.0.join("Sounds")).len(), 1);
    let saved = s.project().sounds[0].beside(&here).unwrap();
    assert_eq!(fs::read(saved).unwrap(), sound::write(48_000, &original));
}
