//! Startup can pass over unreadable work. It cannot spend another song's copy.

mod retry;

use std::{
    collections::BTreeSet,
    path::Path,
    time::{Duration, SystemTime},
};

use super::{Folder, Rehearsal, Studio, begin, capture, check_audio, fs, setup, stop};
use crate::Command;
use project::Vault;
use timing::Quarters;

const EARLIER: &str =
    "Opened earlier work. A newer recovery record can't be read and is still on disk.";

fn fresh() -> Studio {
    setup(&Rehearsal::default())
}

fn mark(file: &Path, stamp: SystemTime) {
    let open = fs::OpenOptions::new()
        .write(true)
        .open(file)
        .expect("fixture");
    open.set_modified(stamp).expect("order");
}

fn at(folder: &Folder, speed: u32, seconds: u64) {
    let records = || {
        fs::read_dir(folder.path())
            .expect("folder")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|p| p.extension().is_some_and(|e| e == "kept"))
            .collect::<BTreeSet<_>>()
    };
    let before = records();
    let mut studio = fresh();
    studio.keep_in(Vault::open(folder.path()).expect("vault"));
    studio.act(Command::Tempo(Quarters::whole(speed)));
    studio.close();
    let after = records();
    let file = after.difference(&before).next().expect("new record");
    mark(file, SystemTime::UNIX_EPOCH + Duration::from_secs(seconds));
}

#[test]
fn skip_two_broken_records_keep_the_take_and_its_samples_after_another_restart() {
    let folder = Folder::passing().unwrap();
    let vault = || Vault::open(folder.path()).expect("vault");
    let room = Rehearsal::default();
    let mut s = setup(&room);
    s.keep_in(vault());
    begin(&mut s, &room);
    stop(&mut s, &room);
    s.close();
    drop(s);
    let broken = [
        folder.path().join("bad.kept"),
        folder.path().join("worse.kept"),
    ];
    let newer = vault().lost()[0].written().unwrap() + Duration::from_secs(300);
    for file in &broken {
        fs::write(file, b"{").unwrap();
        mark(file, newer);
    }
    for pass in 0..2 {
        let mut next = fresh();
        assert_eq!(vault().lost().len(), 3);
        next.resume_latest(vault());
        assert!(next.can_capture());
        assert_eq!(next.problem(), Some(EARLIER));
        next.act(Command::Dismiss);
        assert_eq!(next.problem(), None);
        if pass == 1 {
            capture(&mut next);
            check_audio(&next, false);
        }
        next.close();
        for file in &broken {
            assert_eq!(fs::read(file).unwrap(), b"{");
        }
    }
}

#[test]
fn resume_only_the_newest_available_work_and_release_the_other_copies() {
    let folder = Folder::passing().unwrap();
    let vault = || Vault::open(folder.path()).expect("vault");
    at(&folder, 131, 100);
    at(&folder, 132, 200);
    at(&folder, 133, 300);
    let broken = folder.path().join("bad.kept");
    fs::write(&broken, b"{").unwrap();
    mark(&broken, SystemTime::UNIX_EPOCH + Duration::from_secs(150));
    let locked = vault().lost().remove(0);
    assert_eq!(locked.read().unwrap().project.speed, Quarters::whole(133));
    let mut next = fresh();
    next.resume_latest(vault());
    assert_eq!(next.project().speed, Quarters::whole(132));
    assert_eq!(next.problem(), None);
    let other = vault().lost();
    assert_eq!(other.len(), 2);
    other[0].read().unwrap_err();
    assert_eq!(other[1].read().unwrap().project.speed, Quarters::whole(131));
    drop(other);
    assert_eq!(locked.read().unwrap().project.speed, Quarters::whole(133));
    assert_eq!(fs::read(&broken).unwrap(), b"{");
    next.close();
}

#[test]
fn a_failed_checkpoint_keeps_both_the_selected_and_the_skipped_record() {
    let folder = Folder::passing().unwrap();
    let vault = || Vault::open(folder.path()).expect("vault");
    at(&folder, 131, 100);
    let broken = folder.path().join("bad.kept");
    fs::write(&broken, b"{").unwrap();
    let mut first = fresh();
    first.resume_latest(vault().with_files_up_to(1));
    assert_eq!(first.project().speed, Quarters::whole(131));
    assert!(first.problems().any(|p| p.contains("can't be kept")));
    assert!(first.problems().any(|p| p == EARLIER));
    first.close();
    assert_eq!(vault().lost().len(), 2);
    let mut retry = fresh();
    retry.resume_latest(vault());
    assert_eq!(retry.problem(), Some(EARLIER));
    assert_eq!(retry.project().speed, Quarters::whole(131));
    assert_eq!(fs::read(broken).unwrap(), b"{");
    retry.close();
}

#[test]
fn unreadable_work_stays_on_disk_and_the_new_session_has_its_own_keeper() {
    let folder = Folder::passing().unwrap();
    let vault = || Vault::open(folder.path()).expect("vault");
    let broken = folder.path().join("bad.kept");
    fs::write(&broken, b"{").unwrap();
    let bad = folder.path().join("other.kept");
    fs::write(&bad, b"[").unwrap();
    let mut current = fresh();
    current.resume_latest(vault());
    assert_eq!(current.problems().count(), 1);
    assert!(
        current
            .problem()
            .unwrap()
            .contains("Unsaved work can't be read")
    );
    current.act(Command::Dismiss);
    current.act(Command::Tempo(Quarters::whole(143)));
    current.resume_latest(vault().with_files_up_to(1));
    assert!(
        current
            .problem()
            .unwrap()
            .contains("before working on a song")
    );
    assert!(current.settle());
    current.close();
    let records = vault().lost();
    assert_eq!(records.len(), 3);
    let saved = records.iter().find_map(|l| l.read().ok()).unwrap();
    assert_eq!(saved.project.speed, Quarters::whole(143));
    assert_eq!(fs::read(broken).unwrap(), b"{");
    assert_eq!(fs::read(bad).unwrap(), b"[");
}

#[test]
fn an_empty_startup_keeps_new_work_and_explicit_selection_never_substitutes_it() {
    let folder = Folder::passing().unwrap();
    let vault = || Vault::open(folder.path()).expect("vault");
    let mut s = fresh();
    s.resume_latest(vault());
    assert_eq!(s.problem(), None);
    s.act(Command::Tempo(Quarters::whole(153)));
    s.resume_latest(vault().with_files_up_to(1));
    assert!(s.problem().unwrap().contains("before working on a song"));
    assert!(s.settle());
    s.close();
    let records = vault().lost();
    assert_eq!(records.len(), 1);
    let newer = records[0].written().unwrap() + Duration::from_secs(30);
    drop(records);
    let broken = folder.path().join("later.kept");
    fs::write(&broken, b"{").unwrap();
    mark(&broken, newer);
    let mut explicit = fresh();
    explicit.resume(vault().lost().remove(0), vault());
    assert!(explicit.problem().unwrap().contains("can't be read"));
    assert_eq!(explicit.project().speed, Quarters::whole(120));
    let available = vault().lost();
    assert_eq!(available.len(), 2);
    assert_eq!(
        available[1].read().unwrap().project.speed,
        Quarters::whole(153)
    );
    assert_eq!(fs::read(broken).unwrap(), b"{");
    explicit.close();
}
