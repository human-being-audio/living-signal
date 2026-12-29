//! A window may already have prepared the show before the vault arrives.

use super::*;

/// Copy the record while the song is still playing. Stop would write the
/// finished take through the studio and hide a broken link from the show.
fn snapshot(folder: &Folder, name: &str) -> Unsaved {
    let copy = Folder::new(name);
    std::fs::create_dir_all(&copy.0).expect("new vault");
    let entries = std::fs::read_dir(&folder.0).expect("live vault");
    for entry in entries {
        let file = entry.expect("file");
        if file.path().extension().is_some_and(|s| s == "kept") {
            std::fs::copy(file.path(), copy.0.join(file.file_name())).expect("copy");
        }
    }
    copy.lost().expect("an edit or a performance")
}

fn check_scene(kept: Unsaved) {
    assert!(kept.take.is_some(), "no checkpoint during playback");
    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.recover(kept).expect("fresh studio");
    assert!(next.can_capture());
    let before = next.project().clone();
    next.act(Command::Capture);
    assert_eq!(next.problem(), None);
    let bass = &next.project().tracks[1].placements[0];
    assert_eq!((bass.clip, bass.at), (3, q(0, 1)));
    next.act(Command::Undo);
    assert_eq!(next.project(), &before);
}

#[test]
fn a_show_prepared_before_recovery_keeps_both_the_edit_and_the_scene() {
    for early in [true, false] {
        let folder = Folder::new(if early { "first-vault" } else { "first-show" });
        let room = Rehearsal::default();
        let mut s = Studio::new(jam(), Box::new(room.clone()));
        if !early {
            s.look();
        }
        s.keep_in(folder.vault());
        s.look();
        s.act(Command::Tempo(q(121, 1)));
        assert!(s.settle());
        s.act(Command::Perform(Gesture::LaunchScene(0)));
        room.wait(200_000);
        s.look();
        assert!(s.is_playing());
        assert!(s.settle(), "{:?}", s.problem());
        let kept = snapshot(&folder, "before-stop");
        assert_eq!(kept.project.speed, q(121, 1));
        check_scene(kept);
    }
}

#[test]
fn switching_vaults_while_playing_keeps_the_performance_in_each() {
    let one = Folder::new("original-vault");
    let two = Folder::new("other-vault");
    let vaults = [(&one, one.vault()), (&two, two.vault())];
    let room = Rehearsal::default();
    let mut s = Studio::new(jam(), Box::new(room.clone()));
    s.act(Command::Perform(Gesture::LaunchScene(0)));
    room.wait(5 * 24_000);
    for (folder, vault) in vaults {
        s.keep_in(vault);
        room.wait(480);
        s.look();
        assert!(s.is_playing());
        assert!(s.settle(), "{:?}", s.problem());
        check_scene(snapshot(folder, "while-running"));
    }
    check_scene(one.lost().unwrap());
    s.act(Command::Perform(Gesture::StopAll));
    room.wait(8 * 24_000);
    s.look();
    assert!(s.settle());
    let kept = snapshot(&two, "further");
    let bass = &kept.take.as_ref().unwrap().tracks[1].placements;
    assert_eq!(bass[0].length, q(8, 1));
    assert_ne!(one.lost().unwrap().take, kept.take);
}

#[test]
fn a_new_vault_after_a_failed_write_ignores_ordinary_playback() {
    let small = Folder::new("small-vault");
    let fresh = Folder::new("new-vault");
    let ready = fresh.vault();
    let room = Rehearsal::default();
    let mut s = Studio::new(jam(), Box::new(room.clone()));
    s.look();
    s.keep_in(small.vault().with_files_up_to(1));
    s.act(Command::Tempo(q(122, 1)));
    assert!(!s.settle());
    assert!(s.problem().is_some());
    s.act(Command::Play);
    room.wait(120_000);
    s.keep_in(ready);
    room.wait(120_000);
    s.look();
    assert!(s.settle());
    assert_eq!(s.problem(), None);
    let song = snapshot(&fresh, "playing-only");
    assert_eq!(song.project.speed, q(122, 1));
    assert!(song.take.is_none());
    assert_eq!(song.takes, []);
    s.act(Command::Stop);
    room.wait(24_000);
    s.look();
    s.act(Command::Perform(Gesture::LaunchScene(0)));
    room.wait(200_000);
    s.look();
    assert!(s.settle());
    check_scene(snapshot(&fresh, "next-run"));
}

#[test]
fn a_refused_copy_can_still_be_used_after_an_edit_or_a_failed_write() {
    let original = Folder::new("older-unsaved");
    let (mut s, _room) = studio(&original);
    s.act(Command::Tempo(q(132, 1)));
    s.close();
    let incoming = original.lost().unwrap();
    let blocked = Folder::new("no-room-to-resume");
    let limited = blocked.vault().with_files_up_to(1);
    let fresh = || Studio::new(jam(), Box::new(Rehearsal::default()));
    let mut active = fresh();
    active.act(Command::Tempo(q(133, 1)));
    let refused = active.recover(incoming.clone()).unwrap_err();
    assert_eq!(*refused, incoming);
    assert_eq!(active.project().speed, q(133, 1));
    active.keep_in(limited);
    assert!(!active.settle());
    active.act(Command::Tempo(q(134, 1)));
    let v = original.vault();
    active.resume(v.lost().into_iter().next().unwrap(), v);
    assert_eq!(active.project().speed, q(134, 1));
    assert_eq!(original.lost().unwrap(), incoming);
    assert!(!active.settle());
    active.close();

    let mut retry = fresh();
    retry.recover(*refused).expect("fresh studio");
    assert_eq!(retry.project().speed, q(132, 1));
}

#[test]
fn a_keeper_with_no_edits_still_belongs_to_its_original_song() {
    let original = Folder::new("incoming-song");
    let (mut other, _room) = studio(&original);
    other.act(Command::Tempo(q(132, 1)));
    other.close();
    let folder = Folder::new("fresh-keeper");
    let (mut active, _room) = studio(&folder);
    let song = active.project().clone();
    let refused = active.recover(original.lost().unwrap()).unwrap_err();
    assert_eq!(*refused, original.lost().unwrap());
    assert_eq!(*active.project(), song);
    active.act(Command::Tempo(q(133, 1)));
    active.close();
    assert_eq!(folder.lost().unwrap().project.speed, q(133, 1));
}
