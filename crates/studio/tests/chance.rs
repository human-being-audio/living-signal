//! Hearing an Arrangement with chance does not by itself make a take.

mod common;

use common::{jam, q};
use project::{Edit, Id, Project, Region};
use studio::{Command, Gesture, Rehearsal, Studio};

fn rhythm() -> Project {
    let mut song = jam();
    let clip = &mut song.clips[0];
    clip.notes.truncate(1);
    let n = &mut clip.notes[0];
    n.key = 36;
    n.number = 17;
    n.at = q(1, 1);
    n.chance = 400;
    song.tracks[0].placements[0].id = Id::numbered(42);
    song.tracks[1].placements.clear();
    song
}

fn play(s: &mut Studio, room: &Rehearsal, frames: usize) {
    room.wait(frames);
    s.look();
}

fn stop(s: &mut Studio, room: &Rehearsal) {
    s.act(Command::Stop);
    play(s, room, 24_000);
}

fn bars(room: &Rehearsal) -> Vec<bool> {
    room.heard()
        .as_chunks::<96_000>()
        .0
        .iter()
        .map(|bar| {
            bar[24_000..48_000]
                .iter()
                .any(|sample| sample[0].abs() > 0.01)
        })
        .collect()
}

#[test]
fn merely_listening_once_or_in_a_loop_never_creates_a_take() {
    for looped in [false, true] {
        let room = Rehearsal::default();
        let mut s = Studio::new(rhythm(), Box::new(room.clone()));
        if looped {
            s.act(Command::Edit(Edit::Loop(Region {
                at: q(0, 1),
                length: q(4, 1),
                on: true,
            })));
        }
        let step = s.undo_step();
        s.act(Command::Play);
        play(&mut s, &room, 3 * 96_000);
        let expected = if looped {
            [true, false, false]
        } else {
            [true, false, true]
        };
        assert_eq!(bars(&room), expected);
        assert!(!s.can_capture());
        stop(&mut s, &room);
        assert_eq!(s.waiting_takes().count(), 0);
        assert!(!s.can_capture());
        assert_eq!(s.undo_step(), step);
        assert_eq!(s.problem(), None);
    }
}

#[test]
fn an_actual_gesture_keeps_the_chosen_notes_and_the_silent_turn() {
    let room = Rehearsal::default();
    let mut s = Studio::new(rhythm(), Box::new(room.clone()));
    let before = s.project().clone();
    // Leave the drums running while stopping the other track.
    s.act(Command::Perform(Gesture::LaunchScene(1)));
    play(&mut s, &room, 3 * 96_000);
    assert_eq!(bars(&room), [true, false, true]);
    stop(&mut s, &room);
    assert_eq!(s.waiting_takes().count(), 1);
    s.act(Command::Capture);
    assert_eq!(s.problem(), None);
    assert_eq!(s.undo_name(), Some("Capture"));
    let after = s.project().clone();
    let saved = Project::from_text(&after.to_text()).unwrap();
    let first = &saved.tracks[0].placements;
    for (bar, count) in [(0, 1), (1, 0), (2, 1)] {
        let beat = q(4 * bar + 1, 1);
        let n = first
            .iter()
            .find(|p| p.at <= beat && beat < p.at.plus(p.length).unwrap());
        let notes = n.map_or(&[][..], |p| saved.clips[p.clip as usize].notes.as_slice());
        assert_eq!(notes.len(), count);
        for note in notes {
            assert_eq!((note.chance, note.rolls_as, note.key), (1000, None, 36));
        }
    }
    assert_eq!(saved.clips[0].notes[0].chance, 400);
    s.act(Command::Undo);
    assert_eq!(s.project(), &before);
    s.act(Command::Redo);
    assert_eq!(s.project(), &after);
}
