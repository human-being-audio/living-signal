//! Save must remember which version it can replace, even after recovery.

use std::path::Path;

use super::{Folder, Rehearsal, Studio, begin, capture, check_audio, fs, setup, stop, until};
use crate::Command;
use project::Vault;
use timing::Quarters;

fn fresh() -> Studio {
    setup(&Rehearsal::default())
}

fn read(song: &Path) -> Quarters {
    project::open(song).expect("saved").project.speed
}

fn save_as(s: &mut Studio, song: &Path) {
    s.act(Command::SaveAs(song.to_owned()));
    until(s, |s| s.path() == Some(song) && !s.is_unsaved());
}

#[test]
fn a_saved_song_and_its_backup_survive_a_stale_window_even_with_matching_file_metadata() {
    let home = Folder::passing().unwrap();
    let song = home.path().join("Dawn.song");
    let backup = home.path().join("Dawn.song.bak");
    let mut first = fresh();
    save_as(&mut first, &song);
    let saved = fs::read(&song).unwrap();
    let written = fs::metadata(&song).unwrap().modified().unwrap();
    let mut other = fresh();
    other.act(Command::Open(song.clone()));
    assert_eq!(other.path(), Some(&*song));
    first.act(Command::Tempo(Quarters::whole(132)));
    first.act(Command::Save);
    assert_eq!(read(&song), Quarters::whole(132));
    let latest = fs::read(&song).unwrap();
    assert_eq!(saved.len(), latest.len());
    let file = fs::OpenOptions::new().write(true).open(&song).unwrap();
    file.set_modified(written).unwrap();
    drop(file);
    assert_eq!(fs::metadata(&song).unwrap().modified().unwrap(), written);

    other.act(Command::Tempo(Quarters::whole(148)));
    other.act(Command::Save);
    assert_eq!(read(&song), Quarters::whole(132));
    assert_eq!(fs::read(&song).unwrap(), latest);
    assert_eq!(fs::read(&backup).unwrap(), saved);
    assert!(other.problems().any(|p| p.contains("Save As")));
    assert_eq!(other.path(), None);
    assert!(other.is_unsaved());
    assert_eq!(other.project().speed, Quarters::whole(148));
    other.act(Command::Dismiss);
    other.act(Command::Save);
    assert_eq!(read(&song), Quarters::whole(132));
    let copy = home.path().join("Later.song");
    save_as(&mut other, &copy);
    assert_eq!(read(&copy), Quarters::whole(148));
    other.act(Command::Tempo(Quarters::whole(149)));
    other.act(Command::Save);
    assert_eq!(read(&copy), Quarters::whole(149));
    assert_eq!(fs::read(&song).unwrap(), latest);
    assert_eq!(fs::read(&backup).unwrap(), saved);
}

#[test]
fn the_other_performance_survives_two_restarts_without_taking_the_newer_songs_name() {
    let home = Folder::passing().unwrap();
    let folder = Folder::passing().unwrap();
    let song = home.path().join("Dawn.song");
    let backup = home.path().join("Dawn.song.bak");
    let vault = || Vault::open(folder.path()).expect("vault");
    let room = Rehearsal::default();
    let mut first = setup(&room);
    first.keep_in(vault());
    save_as(&mut first, &song);
    let original = fs::read(&song).unwrap();
    begin(&mut first, &room);
    stop(&mut first, &room);
    assert!(first.settle());
    first.close();

    let mut second = fresh();
    second.keep_in(vault());
    second.act(Command::Open(song.clone()));
    second.act(Command::Tempo(Quarters::whole(132)));
    second.close();
    let mut next = fresh();
    let newer = vault()
        .lost()
        .into_iter()
        .find(|r| r.read().unwrap().take.is_none())
        .unwrap();
    next.resume(newer, vault());
    assert_eq!(next.path(), Some(&*song));
    next.act(Command::Save);
    next.close();
    assert_eq!(read(&song), Quarters::whole(132));
    let latest = fs::read(&song).unwrap();

    let resume = || {
        let mut s = fresh();
        let mut records = vault().lost();
        assert_eq!(records.len(), 1);
        s.resume(records.remove(0), vault());
        s
    };
    let mut old = resume();
    assert!(old.can_capture());
    assert_eq!(old.project().speed, Quarters::whole(120));
    assert!(old.problems().any(|p| p.contains("Save As")));
    assert_eq!(old.path(), None);
    old.act(Command::Dismiss);
    capture(&mut old);
    check_audio(&old, false);
    old.act(Command::Save);
    assert!(old.is_unsaved());
    old.act(Command::Tempo(Quarters::whole(141)));
    assert!(old.settle());
    old.close();

    let mut again = resume();
    assert_eq!(again.path(), None);
    assert_eq!(again.project().speed, Quarters::whole(141));
    check_audio(&again, false);
    again.act(Command::Save);
    assert_eq!(fs::read(&song).unwrap(), latest);
    assert_eq!(fs::read(backup).unwrap(), original);
    again.act(Command::Dismiss);
    let copy = home.path().join("Old.song");
    save_as(&mut again, &copy);
    assert_eq!(read(&copy), Quarters::whole(141));
    assert_eq!(
        project::open(&copy).unwrap().project.tracks[0]
            .placements
            .len(),
        1
    );
    assert_eq!(fs::read(&song).unwrap(), latest);
    again.close();
}
