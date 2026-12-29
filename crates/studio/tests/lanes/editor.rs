//! Exercise the actual rehearsal, the player and the song. No
//! installed plugin, native editor or audio device is involved.

use engine::{
    Gesture, Movement,
    Movement::{Begin, End, Value},
    Origin,
};
use project::{Id, Project};
use studio::{Automation, Command, Rehearsal, Studio, Understudies};

use super::{automate, setting, steps, studio};

struct Room {
    studio: Studio,
    time: Rehearsal,
    rack: Understudies,
    plugin: u64,
    lane: Id,
}

impl Room {
    fn new() -> Self {
        let (mut studio, time, rack) = studio();
        let plugin = studio.project().plugged(1, 1).expect("the filter");
        studio.act(automate(&setting(&studio, "Cutoff")));
        let lane = studio.project().controls[0].id;
        Self {
            studio,
            time,
            rack,
            plugin,
            lane,
        }
    }

    fn move_knob(&mut self, moves: &[Movement]) {
        let turns: Vec<_> = moves
            .iter()
            .map(|&movement| Gesture {
                at: 17,
                setting: 10,
                origin: Origin::Process,
                movement,
            })
            .collect();
        self.rack.editor(self.plugin, &turns);
        self.play_on();
    }

    fn play_on(&mut self) {
        self.time.wait(12_288);
        self.studio.look();
    }

    fn mode(&mut self, mode: Automation) {
        self.studio.act(Command::Mode {
            lane: self.lane,
            mode,
        });
    }

    fn values(&self) -> Vec<f64> {
        steps(&self.studio, 0)
            .into_iter()
            .map(|(_, value)| value)
            .collect()
    }
}

#[test]
fn the_editor_can_take_over_from_a_fader_and_give_the_lane_back_in_the_take() {
    let mut room = Room::new();
    let original = room.studio.project().clone();
    room.mode(Automation::Touch);
    room.studio.act(Command::Play);
    room.play_on();
    let fader = room.studio.touch(0).unwrap();
    room.studio.act(Command::Touch {
        hand: fader,
        value: 500.0,
    });
    room.play_on();
    room.move_knob(&[Begin, Value(800.0)]);
    assert_eq!(room.studio.control_value(0), Some(800.0));
    room.studio.act(Command::Lift(fader));
    room.play_on();
    assert!(room.studio.is_held(0));
    room.move_knob(&[Value(900.0), End]);
    assert_eq!(room.studio.problem(), None);
    assert_eq!(room.studio.control_value(0), Some(1_000.0));
    assert!(!room.studio.is_held(0));
    assert!(room.studio.can_capture());
    assert_eq!(room.studio.project(), &original);
    room.studio.act(Command::Capture);
    room.play_on();
    // Cutoff starts a line. Its arrival and the fader's departure
    // form a jump on one beat, so the preceding sound cannot change.
    assert!(original.controls[0].steps[0].line);
    assert_eq!(
        room.values(),
        [1_000.0, 1_000.0, 500.0, 800.0, 900.0, 1_000.0]
    );
    let written = steps(&room.studio, 0);
    assert_eq!(written[1].0, written[2].0);
    let after = room.studio.project();
    assert_eq!(
        Project::from_text(&after.to_text()).unwrap().controls,
        after.controls
    );
    room.studio.act(Command::Undo);
    assert_eq!(room.studio.project(), &original);
}

#[test]
fn latch_write_and_touch_follow_changes_of_mode_during_playback() {
    let mut room = Room::new();
    room.studio.act(Command::Play);
    room.play_on();
    room.move_knob(&[Begin, End]);
    assert!(!room.studio.can_capture());
    room.move_knob(&[Begin, Value(300.0), End]);
    assert!(room.studio.is_held(0));
    assert_eq!(room.studio.control_value(0), Some(300.0));
    room.studio.act(Command::Return(None));
    room.play_on();
    assert!(!room.studio.is_held(0));
    room.mode(Automation::Write);
    room.move_knob(&[Begin, Value(450.0), End]);
    assert!(room.studio.is_held(0));
    room.mode(Automation::Touch);
    room.move_knob(&[Begin, Value(600.0), End]);
    assert!(!room.studio.is_held(0));
    assert_eq!(room.studio.control_value(0), Some(1_000.0));
}

#[test]
fn a_stopped_editor_turn_is_one_edit_even_when_the_editor_turns_twice() {
    let mut room = Room::new();
    room.studio.act(Command::ShowPlugin {
        track: 1,
        device: 1,
    });
    room.play_on();
    room.move_knob(&[Begin, Value(125.0)]);
    assert_eq!(room.values(), [125.0]);
    room.move_knob(&[Value(180.0), End]);
    assert_eq!(room.values(), [180.0]);
    room.move_knob(&[Begin, Value(215.0), End]);
    assert_eq!(room.values(), [215.0]);
    assert!(!room.studio.can_capture());
    room.studio.act(Command::Undo);
    assert_eq!(room.values(), [180.0]);
    room.studio.act(Command::Undo);
    assert_eq!(room.values(), [1_000.0]);
}

#[test]
fn an_unlisted_or_impossible_value_never_makes_it_into_the_take() {
    let mut room = Room::new();
    room.studio.act(Command::Play);
    room.play_on();
    let unbound = Gesture {
        at: 0,
        setting: 99,
        origin: Origin::Controller,
        movement: Value(500.0),
    };
    room.rack.editor(room.plugin, &[unbound]);
    room.play_on();
    assert!(!room.studio.can_capture());
    room.move_knob(&[Begin, Value(19.0), End]);
    assert!(!room.studio.can_capture());
    assert_eq!(
        room.studio.problem(),
        Some("Some plugin movements could not be recorded.")
    );
}
