//! A sound and a chance note in the same repeated clip.

use super::{Command, Edit, Folder, Onto, Vault, add, empty, q, read, studio};

// Two tracks with 768 complete turns apiece. Keeping every candidate on
// each turn used to require 82,944 units. No input or output device.
#[test]
fn a_long_mixed_launch_can_be_recovered_edited_and_undone_one_turn_at_a_time() {
    let folder = Folder::new("mixed-chance");
    let vault = Folder::new("mixed-chance-vault");
    let (path, _) = folder.noise("sound.wav", 93, 700);
    let (mut first, room) = studio(empty());
    first.keep_in(Vault::open(&vault.0).unwrap());
    for clip in 0..2 {
        add(
            &mut first,
            &path,
            Onto::Slot {
                track: clip,
                row: 0,
            },
        );
        first.act(Command::Edit(Edit::Length {
            clip,
            length: q(1, 64),
        }));
        let add = (0..52)
            .map(|i| project::Note {
                at: q(i, 3328),
                length: q(1, 3328),
                key: 36,
                chance: if i == 0 { 500 } else { 1000 },
                ..project::Note::default()
            })
            .collect();
        first.act(Command::Edit(Edit::Notes {
            clip,
            remove: vec![],
            add,
        }));
        assert_eq!(first.project().clips[clip].notes.len(), 52);
        assert_eq!(first.problem(), None);
    }
    first.act(Command::Perform(studio::Gesture::LaunchScene(0)));
    room.wait(3 * 96_000 + 12_032);
    first.look();
    assert!(first.is_playing());
    assert!(first.settle(), "{:?}", first.problem());
    assert_eq!(first.problem(), None);
    assert!(room.heard().iter().any(|pair| pair[0].abs() > 0.1));
    let snapshot = Folder::new("mixed-chance-snapshot");
    vault.snapshot(&snapshot).unwrap();
    drop(first);

    let saved = Vault::open(&snapshot.0).unwrap();
    let lost = saved.lost().pop().expect("a live checkpoint");
    let (mut next, _) = studio(empty());
    next.resume(lost, saved);
    read(&mut next);
    assert!(
        next.can_capture(),
        "{:?}",
        next.problems().collect::<Vec<_>>()
    );
    next.act(Command::Capture);
    read(&mut next);
    assert_eq!(next.problem(), None);
    assert_eq!(next.undo_name(), Some("Capture"));
    let captured = next.project().clone();
    for (i, track) in captured.tracks.iter().enumerate() {
        assert!(track.placements.len() >= 768);
        for p in &track.placements {
            let turn = &captured.clips[p.clip as usize];
            assert_eq!(turn.sounds, captured.clips[i].sounds);
            assert!(turn.notes.iter().all(|n| n.chance == 1000));
        }
    }
    let index = |i: usize| captured.tracks[0].placements[i].clip as usize;
    let first = index(0);
    let again = (1..768)
        .map(index)
        .find(|&i| captured.clips[i].notes == captured.clips[first].notes)
        .unwrap();
    assert_ne!(first, again);
    let n = &captured.clips[first].notes[1];
    next.act(Command::Edit(Edit::Notes {
        clip: first,
        remove: vec![n.number],
        add: vec![],
    }));
    assert_eq!(
        next.project().clips[first].notes.len() + 1,
        captured.clips[first].notes.len()
    );
    assert_eq!(next.project().clips[again], captured.clips[again]);
    next.act(Command::Undo);
    assert_eq!(next.project(), &captured);
    next.act(Command::Undo);
    assert!(
        next.project()
            .tracks
            .iter()
            .all(|t| t.placements.is_empty())
    );
}
