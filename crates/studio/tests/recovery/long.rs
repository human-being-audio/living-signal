//! Reach the real limit quickly by repeating a short pattern.

use super::{Command, Folder, Gesture, Rehearsal, Studio, jam, q};
use project::Id;

fn playing(folder: &Folder) -> (Studio, Rehearsal) {
    let mut project = jam();
    let drums = &mut project.clips[0];
    drums.length = q(1, 64);
    drums.notes = (0..52)
        .map(|step| project::Note {
            at: q(step, 3328),
            length: q(1, 3328),
            key: 36,
            chance: if step == 0 { 500 } else { 1000 },
            ..project::Note::default()
        })
        .collect();
    project.tracks[0].placements[0].id = Id::numbered(42);
    let room = Rehearsal::default();
    let mut s = Studio::new(project, Box::new(room.clone()));
    s.keep_in(folder.vault());
    s.act(Command::Perform(Gesture::LaunchScene(1)));
    (s, room)
}

fn wait(s: &mut Studio, room: &Rehearsal, frames: usize) {
    room.wait(frames);
    s.look();
}

#[test]
fn warn_while_a_whole_take_can_still_be_kept() {
    let folder = Folder::new("nearly-full");
    let (mut s, room) = playing(&folder);
    // 256 turns per bar, 53 inspections each. Three bars cost
    // 40,704. Four cost 54,272 and still leave time to stop.
    wait(&mut s, &room, 3 * 96_000 + 12_032);
    assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
    assert_eq!(s.problem(), None);
    wait(&mut s, &room, 96_000);
    assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
    assert_eq!(
        s.problem(),
        Some("This take is nearly full. Stop and capture it soon.")
    );
    assert!(s.is_playing());
    assert!(s.can_capture());
    assert_eq!(s.problems().len(), 1);
    s.act(Command::Stop);
    wait(&mut s, &room, 24_000);
    assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
    assert_eq!(s.problem(), None);
    drop(s);
    let lost = folder.lost().unwrap();
    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.recover(lost);
    assert!(next.can_capture());
    next.act(Command::Capture);
    assert_eq!(next.problem(), None);
    let p = next.project();
    assert!(p.tracks[0].placements.len() > 1024);
    let first = p.tracks[0].placements[0];
    let second = p.tracks[0].placements[1];
    assert_ne!(first.clip, second.clip);
    assert!(
        p.clips[first.clip as usize]
            .notes
            .iter()
            .all(|n| n.chance == 1000)
    );
    next.act(Command::Undo);
    assert_eq!(next.project().tracks[0].placements.len(), 1);
}

#[test]
fn an_exhausted_take_cannot_replace_the_last_verified_checkpoint() {
    let folder = Folder::new("full");
    let (mut s, room) = playing(&folder);
    wait(&mut s, &room, 4 * 96_000 + 12_032);
    assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
    assert_eq!(s.problems().len(), 1);
    s.act(Command::Dismiss);
    assert!(s.settle());
    assert_eq!(s.problem(), None, "one warning per run");
    let read = || {
        let files = std::fs::read_dir(&folder.0).expect("vault");
        let file = files
            .flatten()
            .find(|f| f.path().extension().is_some_and(|e| e == "kept"));
        std::fs::read(file.expect("the full record").path()).expect("a checkpoint")
    };
    let before = read();
    wait(&mut s, &room, 2 * 96_000);
    assert!(!s.settle());
    assert!(s.is_playing());
    assert!(
        s.problems()
            .any(|message| message.contains("can't be captured"))
    );
    assert!(before == read());
    s.act(Command::Stop);
    wait(&mut s, &room, 24_000);
    assert!(!s.settle());
    drop(s);
    let lost = folder.lost().unwrap();
    assert!(lost.take.unwrap().tracks[0].placements.len() >= 1024);
}
