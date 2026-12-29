//! A first write can fail. The next successful one belongs to this keeper alone.

use std::path::PathBuf;

use super::{
    Command, Folder, Quarters, Rehearsal, Vault, at, begin, capture, check_audio, fresh, fs, setup,
    stop,
};

fn files(folder: &Folder, ending: &str) -> std::collections::BTreeSet<PathBuf> {
    fs::read_dir(folder.path())
        .expect("folder")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == ending))
        .collect()
}

/// A directory in place of the new checkpoint blocks only this writer,
/// even on Windows or on a machine where permissions would be ignored.
fn blocked(folder: &Folder) -> (Vault, PathBuf) {
    let before = files(folder, "held");
    let vault = Vault::open(folder.path()).expect("vault");
    let after = files(folder, "held");
    let file = after
        .difference(&before)
        .next()
        .expect("one more lock")
        .with_extension("kept");
    fs::create_dir(&file).expect("block rename");
    (vault, file)
}

#[test]
fn failed_recovery_keeps_the_original_locked_until_close_and_readable_afterwards() {
    let folder = Folder::passing().unwrap();
    let vault = || Vault::open(folder.path()).expect("vault");
    at(&folder, 101, 100);
    let original = files(&folder, "kept").pop_first().unwrap();
    let bytes = fs::read(&original).unwrap();
    let mut s = fresh();
    s.resume_latest(vault().with_files_up_to(1));
    assert_eq!(s.project().speed, Quarters::whole(101));
    for _ in 0..2 {
        assert!(!s.settle());
        assert!(s.problems().any(|p| p.contains("can't be kept")));
        assert!(vault().lost().is_empty(), "a second session must wait");
        assert_eq!(fs::read(&original).unwrap(), bytes);
    }
    s.close();
    let records = vault().lost();
    assert_eq!(records.len(), 1);
    assert_eq!(
        records[0].read().unwrap().project.speed,
        Quarters::whole(101)
    );
    assert_eq!(fs::read(original).unwrap(), bytes);
}

#[test]
fn a_retry_retires_only_the_recovered_record() {
    let folder = Folder::passing().unwrap();
    let vault = || Vault::open(folder.path()).expect("vault");
    at(&folder, 88, 100);
    at(&folder, 101, 200);
    at(&folder, 133, 300);
    let busy = vault().lost().remove(0);
    let (ready, obstacle) = blocked(&folder);
    let mut s = fresh();
    s.resume_latest(ready);
    assert_eq!(s.project().speed, Quarters::whole(101));
    assert!(!s.settle());
    fs::remove_dir(obstacle).unwrap();
    s.act(Command::Tempo(Quarters::whole(150)));
    assert!(s.settle());
    assert_eq!(s.problem(), None);
    assert_eq!(files(&folder, "kept").len(), 3);
    drop(s); // No explicit Studio::close.
    let seen = |lost: project::Lost| lost.read().unwrap().project.speed;
    let speeds: Vec<_> = vault().lost().into_iter().map(seen).collect();
    assert_eq!(speeds, [Quarters::whole(150), Quarters::whole(88)]);
    assert_eq!(seen(busy), Quarters::whole(133));
    assert_eq!(vault().lost().len(), 3);
}

#[test]
fn saving_without_any_successful_checkpoint_never_brings_the_original_back() {
    let folder = Folder::passing().unwrap();
    let home = Folder::passing().unwrap();
    let vault = || Vault::open(folder.path()).expect("vault");
    at(&folder, 101, 100);
    let mut s = fresh();
    s.resume_latest(vault().with_files_up_to(1));
    s.act(Command::Tempo(Quarters::whole(150)));
    assert!(!s.settle());
    let song = home.path().join("Saved.song");
    s.act(Command::SaveAs(song.clone()));
    s.close();
    assert_eq!(
        project::open(&song).unwrap().project.speed,
        Quarters::whole(150)
    );
    assert!(vault().lost().is_empty());
}

#[test]
fn a_recorded_take_survives_retry_capture_and_restart_without_a_duplicate() {
    let folder = Folder::passing().unwrap();
    let vault = || Vault::open(folder.path()).expect("vault");
    let room = Rehearsal::default();
    let mut previous = setup(&room);
    previous.keep_in(vault());
    begin(&mut previous, &room);
    stop(&mut previous, &room);
    let tape = previous.inputs.tapes.values().next().unwrap().clone();
    previous.close();
    drop(previous);
    let (ready, obstacle) = blocked(&folder);
    let mut s = fresh();
    s.resume_latest(ready);
    assert!(s.can_capture());
    assert!(!s.settle());
    fs::remove_dir(obstacle).unwrap();
    assert!(s.settle());
    assert_eq!(s.problem(), None);
    capture(&mut s);
    check_audio(&s, false);
    s.act(Command::Tempo(Quarters::whole(150)));
    s.close();
    let mut next = fresh();
    assert_eq!(vault().lost().len(), 1);
    next.resume_latest(vault());
    assert_eq!(next.project().speed, Quarters::whole(150));
    check_audio(&next, false);
    let recorded = |s: &super::Studio| {
        let p = s.project();
        let clip = &p.clips[p.tracks[0].placements[0].clip as usize];
        clip.sounds[0].reading.sound
    };
    let id = recorded(&next);
    let hash = &next.project().sound(id).unwrap().hash;
    let original = fs::read(&next.library.origins()[hash]).unwrap();
    let home = Folder::passing().unwrap();
    let song = home.path().join("Morning.song");
    next.act(Command::SaveAs(song.clone()));
    super::super::until(&mut next, |s| {
        s.path() == Some(song.as_path()) && !s.is_unsaved()
    });
    next.close();
    assert!(vault().lost().is_empty());
    assert!(!tape.exists());
    assert!(!tape.with_extension("tape.moments").exists());
    let mut opened = fresh();
    opened.act(Command::Open(song));
    assert_eq!(opened.project().speed, Quarters::whole(150));
    assert_eq!(recorded(&opened), id);
    let wav = &opened.project().sound(id).unwrap().file;
    let saved = fs::read(home.path().join("Sounds").join(wav)).unwrap();
    assert!(saved == original, "the whole recording went with the song");
    opened.close();
}

/// A second writer may have succeeded. It cannot vouch for this source.
#[test]
fn attaching_a_different_keeper_cannot_retire_the_first_keepers_source() {
    let original = Folder::passing().unwrap();
    let other = Folder::passing().unwrap();
    let vault = |f: &Folder| Vault::open(f.path()).expect("vault");
    at(&original, 101, 100);
    let mut s = fresh();
    s.resume_latest(vault(&original).with_files_up_to(1));
    assert!(!s.settle());
    s.keep_in(vault(&other));
    s.act(Command::Tempo(Quarters::whole(150)));
    assert!(s.settle());
    s.close();
    for (where_kept, speed) in [(&original, 101), (&other, 150)] {
        let lost = vault(where_kept).lost();
        assert_eq!(lost.len(), 1);
        assert_eq!(
            lost[0].read().unwrap().project.speed,
            Quarters::whole(speed)
        );
    }
}

#[test]
fn a_changed_or_unreadable_source_stays_locked_and_is_not_removed_on_retry() {
    for damage in [true, false] {
        let folder = Folder::passing().unwrap();
        let vault = || Vault::open(folder.path()).expect("vault");
        at(&folder, 101, 100);
        let old = files(&folder, "kept").pop_first().unwrap();
        let before = fs::read(&old).unwrap();
        let different = if damage {
            b"{".to_vec()
        } else {
            let other = Folder::passing().unwrap();
            let mut copy = vault().lost().pop().unwrap().read().unwrap();
            copy.project.speed = Quarters::whole(111);
            Vault::open(other.path()).unwrap().keep(&copy).unwrap();
            let bytes = fs::read(files(&other, "kept").pop_first().unwrap()).unwrap();
            assert_eq!(bytes.len(), before.len());
            bytes
        };
        let (ready, obstacle) = blocked(&folder);
        let mut s = fresh();
        s.resume_latest(ready);
        assert!(!s.settle());
        fs::write(&old, &different).unwrap();
        fs::remove_dir(obstacle).unwrap();
        assert!(s.settle());
        assert!(vault().lost().is_empty());
        assert_eq!(
            s.problem(),
            Some("The earlier recovery copy couldn't be removed. It may appear again.")
        );
        assert_eq!(fs::read(&old).unwrap(), different);
        // A later, explicit retry finds the same bytes again.
        fs::write(&old, &before).unwrap();
        assert!(s.settle());
        assert_eq!(s.problem(), None);
        assert!(!old.exists());
        s.close();
        assert_eq!(vault().lost().len(), 1);
    }
}
