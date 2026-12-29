//! Only private files made by a rehearsal in this test.

mod startup;
mod versions;

use std::time::{Duration, Instant};

use project::{Project, Track, Vault};
use timing::Quarters;

use super::{Folder, Studio, fs};
use crate::{Command, Rehearsal};

const FIRST: [f32; 2] = [0.125, -0.25];
const NEXT: [f32; 2] = [-0.25, 0.5];

fn setup(room: &Rehearsal) -> Studio {
    let song = Project {
        tracks: vec![Track::default()].into(),
        ..Project::default()
    };
    Studio::new(song, Box::new(room.clone()))
}

fn until(s: &mut Studio, done: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    loop {
        s.look();
        assert_eq!(s.problem(), None);
        if done(s) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "studio did not finish"
        );
        std::thread::yield_now();
    }
}

fn begin(s: &mut Studio, room: &Rehearsal) {
    let choice = Some(s.choices()[2].clone());
    s.act(Command::Listen { track: 0, choice });
    s.look();
    s.act(Command::Play);
    until(s, |s| s.is_recorded(0));
    room.feed(&vec![FIRST; 144_000]);
    until(s, |s| s.recording().is_some_and(|t| t >= 2.));
}

fn stop(s: &mut Studio, room: &Rehearsal) {
    s.act(Command::Stop);
    room.wait(24_000);
    until(s, |s| s.can_capture() && !s.finishing_recording());
}

fn capture(s: &mut Studio) {
    s.act(Command::Capture);
    until(s, |s| s.undo_name() == Some("Capture"));
}

fn check_audio(s: &Studio, longer: bool) {
    let project = s.project();
    let place = project.tracks[0].placements[0];
    assert_eq!(place.at, Quarters::ZERO);
    let cut = &project.clips[place.clip as usize].sounds[0];
    let hash = &project.sound(cut.reading.sound).expect("recording").hash;
    let path = s.library.origins().get(hash).expect("private file");
    let wav = fs::read(path).expect("original");
    let heard = sound::Recording::read(&wav).expect("recording").frames;
    let from = usize::try_from(cut.reading.from.as_whole().expect("start")).expect("short");
    let check = |frames: &[[f32; 2]], expected: [f32; 2]| {
        assert!(
            frames
                .iter()
                .all(|f| f.map(f32::to_bits) == expected.map(f32::to_bits))
        );
    };
    check(&heard[from..from + 120_000], FIRST);
    if longer {
        check(&heard[from + 120_000..from + 144_000], FIRST);
        check(&heard[from + 144_000..from + 264_000], NEXT);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum When {
    Playing,
    Stopped,
    Captured,
}

/// This test owns the temporary recording folder even after recovery takes over.
fn private_folder(s: &Studio) -> Folder {
    let here = s.inputs.folder.as_ref().expect("temporary folder");
    assert!(matches!(here, Folder::Temporary { vault: None, .. }));
    Folder::Temporary {
        original: here.path().to_owned(),
        vault: None,
    }
}

fn attach(when: When) {
    let target = Folder::passing().expect("test vault");
    let vault = || Vault::open(target.path()).expect("room");
    let room = Rehearsal::default();
    let mut s = setup(&room);
    begin(&mut s, &room);
    let tape = s.inputs.tapes.values().next().expect("a tape").clone();
    let _cleanup = private_folder(&s);
    if when != When::Playing {
        stop(&mut s, &room);
    }
    if when == When::Captured {
        capture(&mut s);
        check_audio(&s, false);
    }
    s.keep_in(vault());
    assert!(tape.is_file() && tape.with_extension("tape.moments").is_file());
    if when == When::Playing {
        room.feed(&vec![NEXT; 144_000]);
        s.look();
        assert!(s.settle(), "{:?}", s.problem());
        stop(&mut s, &room);
    }
    if when == When::Captured {
        check_audio(&s, false);
        s.act(Command::Undo);
        assert!(s.can_capture());
        s.act(Command::Redo);
    }
    assert!(s.settle(), "{:?}", s.problem());
    s.close();
    drop(s);

    let mut next = setup(&Rehearsal::default());
    let found = vault();
    let earlier = found.lost().pop().expect("record");
    next.resume(earlier, found);
    if when != When::Captured {
        capture(&mut next);
        check_audio(&next, when == When::Playing);
        next.act(Command::Undo);
        assert!(next.can_capture());
        capture(&mut next);
    }
    check_audio(&next, when == When::Playing);
    next.close();
}

#[test]
fn the_tape_is_still_there_when_recovery_starts_during_recording() {
    attach(When::Playing);
}

#[test]
fn the_tape_is_still_there_when_recovery_starts_after_stop() {
    attach(When::Stopped);
}

#[test]
fn the_private_wave_is_still_there_when_recovery_starts_after_capture() {
    attach(When::Captured);
}

#[test]
fn a_new_recording_uses_the_vault_and_discard_waits_for_close() {
    let room = Rehearsal::default();
    let target = Folder::passing().unwrap();
    let mut s = setup(&room);
    begin(&mut s, &room);
    stop(&mut s, &room);
    let old = s.inputs.tapes.values().next().unwrap().clone();
    let _cleanup = private_folder(&s);
    s.keep_in(Vault::open(target.path()).unwrap());
    s.act(Command::Play);
    until(&mut s, |s| s.is_recorded(0));
    room.feed(&vec![NEXT; 144_000]);
    s.look();
    stop(&mut s, &room);
    assert!(s.settle());
    let tapes = &s.inputs.tapes;
    assert_eq!(tapes.len(), 2);
    let new = tapes.values().find(|t| **t != old).unwrap().clone();
    assert_eq!(new.parent(), Some(target.path()));
    s.act(Command::DiscardTakes);
    assert!(s.settle());
    assert!(old.exists() && new.exists());
    s.act(Command::Undo);
    assert_eq!(s.waiting_takes().count(), 2);
    s.act(Command::Redo);
    s.close();
    for file in [old, new] {
        assert!(!file.exists());
        assert!(!file.with_extension("tape.moments").exists());
    }
}

#[test]
fn only_the_sessions_own_private_folder_can_be_removed() {
    let target = Folder::passing().unwrap();
    let outside = Folder::passing().unwrap();
    let mut s = setup(&Rehearsal::default());
    let initial = Folder::passing().unwrap();
    let oldest = initial.path().to_owned();
    let name = "0000000000000017.tape";
    let foreign = outside.path().join(name);
    fs::write(&foreign, b"another session").unwrap();
    s.inputs.folder = Some(initial);
    s.inputs.tapes.insert(23, foreign.clone());
    s.keep_in(Vault::open(target.path()).unwrap());
    s.forget_tapes();
    s.close();
    drop(s);
    assert_eq!(fs::read(foreign).unwrap(), b"another session");
    assert!(!oldest.exists(), "empty recording folder");
    // Without recovery the folder and its contents leave with the studio.
    let mut plain = setup(&Rehearsal::default());
    let folder = Folder::passing().unwrap();
    let path = folder.path().to_owned();
    fs::write(path.join(name), b"temporary").unwrap();
    plain.inputs.folder = Some(folder);
    drop(plain);
    assert!(!path.exists());
}

#[test]
fn a_second_record_keeps_room_for_a_writer_that_has_yet_to_open_its_tape() {
    let target = Folder::passing().unwrap();
    let second = Folder::passing().unwrap();
    let mut s = setup(&Rehearsal::default());
    let initial = Folder::passing().unwrap();
    let original = initial.path().to_owned();
    // The recorder already has its destination. Hold the file creation
    // itself until both records have taken over.
    let name = "0000000000000017.tape";
    let tape = original.join(name);
    s.inputs.folder = Some(initial);
    s.keep_in(Vault::open(target.path()).unwrap());
    s.keep_in(Vault::open(second.path()).unwrap());
    let current = s.inputs.folder.as_ref().unwrap();
    assert_eq!(current.path(), second.path());
    assert!(!current.owns(&tape, name));
    drop(fs::File::create_new(&tape).unwrap());
    fs::remove_file(tape).unwrap();
    s.close();
    drop(s);
    assert!(!original.exists());
}

#[test]
fn a_replaced_record_keeps_its_tape_after_discard_in_the_new_one() {
    let target = Folder::passing().unwrap();
    let vault = || Vault::open(target.path()).expect("room");
    let room = Rehearsal::default();
    let mut s = setup(&room);
    s.keep_in(vault());
    begin(&mut s, &room);
    stop(&mut s, &room);
    assert!(s.settle());
    s.keep_in(vault());
    assert!(s.settle());
    s.act(Command::DiscardTakes);
    s.close();
    drop(s);
    let mut next = setup(&Rehearsal::default());
    let found = vault();
    let earlier = found.lost().pop().unwrap();
    next.resume(earlier, found);
    capture(&mut next);
    check_audio(&next, false);
    next.close();
}

#[test]
fn a_discard_after_restart_cannot_take_a_different_records_audio() {
    let target = Folder::passing().unwrap();
    let vault = || Vault::open(target.path()).expect("room");
    let room = Rehearsal::default();
    let mut s = setup(&room);
    s.keep_in(vault());
    begin(&mut s, &room);
    stop(&mut s, &room);
    assert!(s.settle());
    s.keep_in(vault());
    let later = Quarters::whole(132);
    s.act(Command::Tempo(later));
    assert!(s.settle());
    s.close();
    drop(s);

    let mut next = setup(&room);
    let v = vault();
    let records = v.lost();
    assert_eq!(records.len(), 2);
    let second = records
        .into_iter()
        .find(|r| r.read().unwrap().project.speed == later)
        .unwrap();
    next.resume(second, v);
    assert!(next.can_capture());
    next.act(Command::DiscardTakes);
    next.close();
    drop(next);

    let mut earlier = setup(&room);
    let v = vault();
    let first = v
        .lost()
        .into_iter()
        .find(|r| r.read().unwrap().project.speed == Quarters::whole(120))
        .unwrap();
    earlier.resume(first, v);
    capture(&mut earlier);
    check_audio(&earlier, false);
    earlier.close();
}

#[test]
fn an_unreadable_record_keeps_the_tape_and_warns_before_and_after_close() {
    let target = Folder::passing().unwrap();
    let vault = || Vault::open(target.path()).expect("room");
    let room = Rehearsal::default();
    let mut s = setup(&room);
    s.keep_in(vault());
    begin(&mut s, &room);
    stop(&mut s, &room);
    assert!(s.settle());
    let tape = s.inputs.tapes.values().next().unwrap().clone();
    let damaged = target.path().join("older.kept");
    fs::write(&damaged, b"{").unwrap();
    s.act(Command::DiscardTakes);
    assert!(s.settle());
    assert!(s.waiting_takes().next().is_none());
    assert!(s.takes().bytes > 0); // Undo still owns it.
    assert_eq!(
        s.problems().filter(|p| p.contains("Private files")).count(),
        1
    );
    assert!(!s.problems().any(|p| p.contains("can't be kept")));
    s.close();
    assert!(s.problems().any(|p| p.contains("Private files")));
    assert!(tape.is_file() && tape.with_extension("tape.moments").is_file());
    let mut next = setup(&Rehearsal::default());
    let v = vault();
    let lost = v.lost().pop().unwrap();
    next.resume(lost, v);
    assert!(next.problems().any(|p| p.contains("can't be read")));
    assert!(next.problems().any(|p| p.contains("Private files")));
    assert_eq!(fs::read(&damaged).unwrap(), b"{");
    next.close();
    assert!(tape.exists());
}

#[test]
fn a_retired_wave_can_be_checked_again_without_losing_a_successful_checkpoint() {
    let target = Folder::passing().unwrap();
    let vault = Vault::open(target.path()).unwrap();
    let mut s = setup(&Rehearsal::default());
    s.keep_in(vault);
    let damaged = target.path().join("unknown.kept");
    fs::write(
        &damaged,
        br#"{"format":"unsaved song","version":300,"project":{},"sounds":{},"tapes":{}}"#,
    )
    .unwrap();
    let file = target.path().join("0000000000000001.wav");
    fs::write(&file, b"ours").unwrap();
    s.inputs.retired.push(file.clone());
    s.settle();
    assert!(file.is_file());
    assert!(s.problems().any(|p| p.contains("Private files")));
    fs::remove_file(damaged).unwrap();
    s.settle();
    assert!(!file.exists());
    assert!(!s.problems().any(|p| p.contains("Private files")));
}

#[test]
fn a_copy_damaged_after_discard_is_reported_even_on_the_last_write() {
    let target = Folder::passing().unwrap();
    let room = Rehearsal::default();
    let mut s = setup(&room);
    s.keep_in(Vault::open(target.path()).unwrap());
    begin(&mut s, &room);
    stop(&mut s, &room);
    s.act(Command::DiscardTakes);
    assert!(s.settle());
    assert_eq!(s.problem(), None);
    fs::write(target.path().join("other.kept"), b"{").unwrap();
    s.close();
    assert!(s.problems().any(|p| p.contains("Private files")));
}

#[test]
fn an_occupied_name_is_left_alone_and_reported_separately_from_a_save_failure() {
    let target = Folder::passing().unwrap();
    let vault = Vault::open(target.path()).unwrap();
    let mut s = setup(&Rehearsal::default());
    s.keep_in(vault);
    let file = target.path().join("0000000000000001.wav");
    fs::create_dir(&file).unwrap();
    fs::write(file.join("proof"), b"leave this").unwrap();
    s.inputs.retired.push(file.clone());
    s.settle();
    assert_eq!(fs::read(file.join("proof")).unwrap(), b"leave this");
    assert!(s.problems().any(|p| p.contains("couldn’t be removed")));
    assert!(!s.problems().any(|p| p.contains("can't be kept")));
    fs::remove_file(file.join("proof")).unwrap();
    fs::remove_dir(file).unwrap();
    s.settle();
    assert_eq!(s.problem(), None);
}

fn warns(studio: &Studio) -> bool {
    studio.problems().any(|p| p.contains("Private files"))
}

#[test]
fn dismissing_a_cleanup_warning_lasts_through_edits_and_retries() {
    let target = Folder::passing().unwrap();
    let room = Rehearsal::default();
    let mut s = setup(&room);
    s.keep_in(Vault::open(target.path()).unwrap());
    begin(&mut s, &room);
    stop(&mut s, &room);
    assert!(s.settle());
    let damaged = target.path().join("unreadable.kept");
    fs::write(&damaged, b"{").unwrap();
    s.act(Command::DiscardTakes);
    assert!(s.settle());
    assert!(warns(&s));
    s.act(Command::Dismiss);
    assert!(!warns(&s));
    s.act(Command::Edit(project::Edit::AddScene));
    assert!(s.settle());
    assert!(!warns(&s));
    s.act(Command::Undo);
    assert!(s.settle());
    assert!(!warns(&s));
    s.act(Command::Undo);
    assert!(s.settle());
    assert_eq!(s.waiting_takes().count(), 1);
    s.act(Command::DiscardTakes);
    assert!(s.settle());
    assert!(warns(&s));
    assert_eq!(fs::read(&damaged).unwrap(), b"{");
}

#[test]
fn undo_withdraws_a_warning_about_a_discard_and_redo_checks_again() {
    let target = Folder::passing().unwrap();
    let room = Rehearsal::default();
    let mut s = setup(&room);
    s.keep_in(Vault::open(target.path()).unwrap());
    begin(&mut s, &room);
    stop(&mut s, &room);
    assert!(s.settle());
    let tape = s.inputs.tapes.values().next().unwrap().clone();
    let damaged = target.path().join("old.kept");
    fs::write(&damaged, br#"{"version":3}"#).unwrap();
    s.act(Command::DiscardTakes);
    assert!(s.settle() && warns(&s));
    s.act(Command::Undo);
    assert!(s.settle());
    assert!(!warns(&s));
    assert!(tape.exists());
    assert_eq!(s.waiting_takes().count(), 1);
    s.act(Command::Redo);
    assert!(s.settle() && warns(&s));
    fs::remove_file(damaged).unwrap();
    assert!(s.settle());
    assert!(!warns(&s));
    s.close();
    assert!(!tape.exists());
}

#[test]
fn a_second_discard_can_warn_again_and_one_undo_still_leaves_the_first() {
    let target = Folder::passing().unwrap();
    let room = Rehearsal::default();
    let mut s = setup(&room);
    s.keep_in(Vault::open(target.path()).unwrap());
    begin(&mut s, &room);
    stop(&mut s, &room);
    s.act(Command::Play);
    until(&mut s, |s| s.is_recorded(0));
    room.feed(&vec![NEXT; 144_000]);
    until(&mut s, |s| s.recording().is_some_and(|t| t >= 2.));
    stop(&mut s, &room);
    assert!(s.settle());
    let tapes: Vec<_> = s.inputs.tapes.values().cloned().collect();
    assert_eq!(tapes.len(), 2);
    let first = s.waiting_takes().find(|(_, newest)| !*newest).unwrap().0;
    let damaged = target.path().join("other.kept");
    fs::write(&damaged, b"{").unwrap();
    s.act(Command::DiscardTake(first));
    assert!(s.settle() && warns(&s));
    s.act(Command::Dismiss);
    assert!(s.settle() && !warns(&s));
    s.act(Command::DiscardTakes);
    assert!(s.settle() && warns(&s));
    s.act(Command::Undo);
    assert!(s.settle() && warns(&s));
    assert_eq!(s.waiting_takes().count(), 1);
    s.act(Command::Undo);
    assert!(s.settle() && !warns(&s));
    assert_eq!(s.waiting_takes().count(), 2);
    assert!(tapes.iter().all(|p| p.exists()));
}

#[test]
fn a_second_resume_leaves_both_the_latest_edit_and_the_other_performance() {
    let folder = Folder::passing().unwrap();
    let vault = || Vault::open(folder.path()).expect("vault");
    let room = Rehearsal::default();
    let mut first = setup(&room);
    first.keep_in(vault());
    begin(&mut first, &room);
    stop(&mut first, &room);
    assert!(first.settle());
    let tape = first.inputs.tapes.values().next().unwrap().clone();
    first.close();
    drop(first);

    let fresh = || setup(&Rehearsal::default());
    let mut second = fresh();
    second.keep_in(vault());
    second.act(Command::Tempo(Quarters::whole(132)));
    second.close();
    drop(second);

    let at = |speed| {
        vault()
            .lost()
            .into_iter()
            .find(|l| l.read().unwrap().project.speed == Quarters::whole(speed))
            .expect("own record")
    };
    let mut active = fresh();
    active.resume(at(132), vault());
    active.act(Command::Tempo(Quarters::whole(133)));
    assert!(active.settle());
    let before = active.undo_step();
    active.resume(at(120), vault());
    assert_eq!(active.project().speed, Quarters::whole(133));
    assert_eq!(active.undo_step(), before);
    assert!(!active.can_capture());
    assert!(active.problems().any(
        |p| p == "Unsaved work wasn't opened. Recover it at startup, before working on a song."
    ));
    assert!(active.settle());
    active.close();
    drop(active);

    assert_eq!(vault().lost().len(), 2);
    assert!(at(133).read().unwrap().take.is_none());
    assert!(tape.is_file() && tape.with_extension("tape.moments").is_file());
    let mut retry = fresh();
    retry.resume(at(120), vault());
    capture(&mut retry);
    check_audio(&retry, false);
    retry.close();
    assert!(at(133).read().unwrap().take.is_none());
}

#[test]
fn even_an_unreadable_second_record_must_leave_the_active_keeper_alone() {
    let folder = Folder::passing().unwrap();
    let vault = || Vault::open(folder.path()).expect("vault");
    let mut current = setup(&Rehearsal::default());
    current.keep_in(vault());
    let damaged = folder.path().join("older.kept");
    fs::write(&damaged, b"{").unwrap();
    let lost = vault().lost().into_iter().next().unwrap();
    current.resume(lost, vault().with_files_up_to(1));
    assert!(current.problems().any(
        |p| p == "Unsaved work wasn't opened. Recover it at startup, before working on a song."
    ));
    current.act(Command::Tempo(Quarters::whole(133)));
    assert!(current.settle());
    current.close();
    assert_eq!(fs::read(damaged).unwrap(), b"{");
    let records = vault().lost();
    assert_eq!(records.len(), 2);
    let saved = records.iter().find_map(|r| r.read().ok()).unwrap();
    assert_eq!(saved.project.speed, Quarters::whole(133));
}

#[test]
fn recovery_waits_for_the_take_after_stop_even_before_the_first_keeper() {
    let folder = Folder::passing().unwrap();
    let vault = || Vault::open(folder.path()).expect("vault");
    let mut older = setup(&Rehearsal::default());
    older.keep_in(vault());
    older.act(Command::Tempo(Quarters::whole(132)));
    older.close();
    let earlier = vault().lost().remove(0).read().unwrap();

    let room = Rehearsal::default();
    let mut current = setup(&room);
    begin(&mut current, &room);
    current.act(Command::Stop);
    // Don't poll between Stop and recovery. The performance hasn't arrived.
    assert!(!current.is_playing());
    assert!(!current.can_capture());
    let refused = current.recover(earlier.clone()).unwrap_err();
    assert_eq!(*refused, earlier);
    assert_eq!(current.project().speed, Quarters::whole(120));
    current.act(Command::Dismiss);
    room.wait(24_000);
    until(&mut current, |s| {
        s.can_capture() && !s.finishing_recording()
    });
    capture(&mut current);
    check_audio(&current, false);
    current.close();
}
