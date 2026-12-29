//! What a player does with the faders. Time passes only in whole blocks.

use project::{Address, Edit, Format, Id, LaneEdit, Project, Step};
use studio::{Automation, Command, Gesture, Rehearsal, Studio};

use super::{automate, q, setting, steps, studio};

fn mix() -> (Studio, Rehearsal, [Id; 2]) {
    let (mut studio, room, _) = studio();
    let master = studio.project().master.id;
    let lanes = [("volume", -15.0), ("pan", -0.25)].map(|(key, value)| {
        studio.act(Command::Edit(Edit::Automate {
            at: Address::new(master, key),
            value,
            name: key.into(),
            line: false,
        }));
        studio.project().controls.last().expect("a lane").id
    });
    (studio, room, lanes)
}

fn play_on(studio: &mut Studio, room: &Rehearsal) {
    room.wait(12_288);
    studio.look();
    assert_eq!(studio.problem(), None);
}

#[test]
fn only_the_hand_that_moved_last_can_give_it_back() {
    let (mut studio, room, [lane, _]) = mix();
    let original = studio.project().clone();
    let mode = Automation::Touch;
    studio.act(Command::Mode { lane, mode });
    assert!(studio.touch(0).is_none());
    studio.act(Command::Play);
    let first = studio.touch(0).unwrap();
    let second = studio.touch(0).unwrap();
    studio.act(Command::Lift(first));
    play_on(&mut studio, &room);
    assert!(!studio.can_capture(), "a press does nothing");
    for (hand, value) in [(first, -31.0), (second, -11.0)] {
        studio.act(Command::Touch { hand, value });
        play_on(&mut studio, &room);
        assert_eq!(studio.control_value(0), Some(value));
        assert!(studio.is_held(0));
    }
    studio.act(Command::Lift(first));
    play_on(&mut studio, &room);
    assert!(studio.is_held(0));
    assert_eq!(studio.control_value(0), Some(-11.0));
    studio.act(Command::Lift(second));
    play_on(&mut studio, &room);
    assert_eq!(studio.control_value(0), Some(-15.0));
    assert!(!studio.is_held(0));
    assert_eq!(studio.project(), &original);

    studio.act(Command::Capture);
    play_on(&mut studio, &room);
    let values: Vec<_> = steps(&studio, 0).iter().map(|&(_, v)| v).collect();
    assert_eq!(values, [-15.0, -31.0, -11.0, -15.0]);
    let reopened = Project::from_text(&studio.project().to_text()).unwrap();
    assert_eq!(reopened.controls, studio.project().controls);
    studio.act(Command::Undo);
    assert_eq!(studio.project(), &original);
}

#[test]
fn the_keyboard_or_a_knob_can_take_over_without_a_lift() {
    let (mut studio, room, [lane, pan]) = mix();
    studio.act(Command::Mode {
        lane,
        mode: Automation::Touch,
    });
    studio.act(Command::Play);
    let hand = studio.touch(0).unwrap();
    let other = studio.touch(1).unwrap();
    studio.act(Command::Touch { hand, value: -1.0 });
    studio.act(Command::Touch {
        hand: other,
        value: 0.75,
    });
    studio.act(Command::Lift(other));
    studio.act(Command::Perform(Gesture::Reach {
        control: 0,
        share: 0.5,
    }));
    studio.act(Command::Lift(hand));
    play_on(&mut studio, &room);
    assert!(studio.is_held(0));
    assert_eq!(studio.control_value(0), Some(-27.0));
    assert!(studio.is_held(1), "Latch");
    assert_eq!(studio.control_value(1), Some(0.75));
    studio.act(Command::Return(Some(pan)));
    play_on(&mut studio, &room);
    assert_eq!(studio.control_value(1), Some(-0.25));
    assert!(!studio.is_held(1));
    assert!(studio.is_held(0));
    studio.act(Command::Return(None));
    play_on(&mut studio, &room);
    assert!(!studio.is_held(0));
    assert_eq!(studio.control_value(0), Some(-15.0));
    assert_eq!(studio.automation(0), Automation::Touch);
}

#[test]
fn a_lift_and_a_move_from_a_previous_run_change_nothing() {
    let (mut studio, room, [lane, _]) = mix();
    studio.act(Command::Mode {
        lane,
        mode: Automation::Touch,
    });
    studio.act(Command::Play);
    let hand = studio.touch(0).unwrap();
    studio.act(Command::Touch { hand, value: -51.0 });
    play_on(&mut studio, &room);
    studio.act(Command::Stop);
    play_on(&mut studio, &room);
    studio.act(Command::Play);
    let current = studio.touch(0).unwrap();
    studio.act(Command::Touch {
        hand: current,
        value: -5.0,
    });
    studio.act(Command::Touch { hand, value: -60.0 });
    studio.act(Command::Lift(hand));
    play_on(&mut studio, &room);
    assert!(studio.is_held(0));
    assert_eq!(studio.control_value(0), Some(-5.0));
    studio.act(Command::Lift(current));
    play_on(&mut studio, &room);
    assert!(!studio.is_held(0));
    assert_eq!(studio.control_value(0), Some(-15.0));
}

#[test]
fn removal_releases_just_its_own_hand_even_when_a_lane_changes_number() {
    let (mut studio, room, [volume, pan]) = mix();
    studio.act(Command::Mode {
        lane: volume,
        mode: Automation::Write,
    });
    studio.act(Command::Mode {
        lane: pan,
        mode: Automation::Touch,
    });
    studio.act(Command::Play);
    let hand = studio.touch(1).unwrap();
    studio.act(Command::Turn {
        control: 0,
        value: -24.0,
    });
    studio.act(Command::Touch { hand, value: 0.875 });
    play_on(&mut studio, &room);
    assert_eq!(studio.now().unwrap().held, [true, true]);
    studio.act(Command::Edit(Edit::RemoveControl(volume)));
    assert_eq!(studio.automation(0), Automation::Touch);
    assert_eq!(studio.now().unwrap().held, [true]);
    assert_eq!(studio.control_value(0), Some(0.875));
    studio.act(Command::Touch { hand, value: 0.25 });
    play_on(&mut studio, &room);
    assert_eq!(studio.control_value(0), Some(0.25));
    studio.act(Command::Undo);
    assert_eq!(studio.now().unwrap().held, [false, true]);
    play_on(&mut studio, &room);
    assert_eq!(studio.automation(0), Automation::Latch);
    assert_eq!(studio.now().unwrap().held, [false, true]);
    assert_eq!(studio.control_value(0), Some(-15.0));
    assert_eq!(studio.control_value(1), Some(0.25));
    studio.act(Command::Lift(hand));
    play_on(&mut studio, &room);
    assert_eq!(studio.control_value(1), Some(-0.25));
    studio.act(Command::Capture);
    play_on(&mut studio, &room);
    let values: Vec<_> = steps(&studio, 0).iter().map(|&(_, v)| v).collect();
    assert_eq!(values, [-24.0, -15.0]);
}

#[test]
fn write_begins_on_start_inside_a_line_then_stop_disarms_it() {
    let (mut studio, room, [lane, _]) = mix();
    for step in [Step::line(q(0, 1), -32.0), Step::new(q(8, 1), 0.0)] {
        studio.act(Command::Edit(Edit::Lane {
            control: lane,
            edit: LaneEdit::Add(step),
        }));
    }
    let original = studio.project().clone();
    studio.act(Command::Mode {
        lane,
        mode: Automation::Write,
    });
    studio.act(Command::StartAt(q(2, 1)));
    assert_eq!(studio.automation(0), Automation::Write);
    assert_eq!(studio.control_value(0), Some(-24.0));
    studio.act(Command::Play);
    play_on(&mut studio, &room);
    assert_eq!(studio.now().unwrap().held, [true, false]);
    assert_eq!(studio.control_value(0), Some(-24.0));
    let hand = studio.touch(0).unwrap();
    studio.act(Command::Touch { hand, value: -41.0 });
    studio.act(Command::Lift(hand));
    play_on(&mut studio, &room);
    assert_eq!(studio.control_value(0), Some(-41.0));
    assert_eq!(studio.project(), &original);
    studio.act(Command::Stop);
    play_on(&mut studio, &room);
    assert_eq!(studio.automation(0), Automation::Latch);
    assert_eq!(studio.project(), &original);
    studio.act(Command::Capture);
    play_on(&mut studio, &room);
    let points = steps(&studio, 0);
    assert_eq!(points[0], (q(0, 1), -32.0));
    assert_eq!(points[1], (q(2, 1), -24.0), "{points:?}");
    assert_eq!(points[2].1.to_bits(), (-41.0_f64).to_bits());
    assert_eq!(studio.project().controls[1], original.controls[1]);
    studio.act(Command::Play);
    play_on(&mut studio, &room);
    assert_eq!(studio.now().unwrap().held, [false, false]);
}

#[test]
fn write_picks_up_the_last_turn_even_when_it_has_yet_to_sound() {
    let (mut studio, room, [lane, pan]) = mix();
    studio.act(Command::Play);
    play_on(&mut studio, &room);
    studio.act(Command::Turn {
        control: 0,
        value: -36.0,
    });
    for id in [lane, pan] {
        studio.act(Command::Mode {
            lane: id,
            mode: Automation::Write,
        });
    }
    play_on(&mut studio, &room);
    assert_eq!(studio.now().unwrap().held, [true, true]);
    assert_eq!(studio.control_value(0), Some(-36.0));
    studio.act(Command::Return(Some(lane)));
    play_on(&mut studio, &room);
    assert_eq!(studio.automation(0), Automation::Latch);
    assert_eq!(studio.automation(1), Automation::Write);
    assert_eq!(studio.now().unwrap().held, [false, true]);
    assert_eq!(studio.control_value(0), Some(-15.0));
    studio.act(Command::Return(None));
    play_on(&mut studio, &room);
    assert_eq!(studio.automation(1), Automation::Latch);
    assert!(!studio.is_held(1));
}

#[test]
fn write_can_never_make_up_a_value_for_a_plugin() {
    let (mut studio, room, rack) = studio();
    let cutoff = setting(&studio, "Cutoff");
    rack.turn(Format::Clap, "Sweep", cutoff.id, 532.0);
    studio.act(automate(&cutoff));
    let lane = studio.project().controls[0].id;
    studio.act(Command::Edit(Edit::Lane {
        control: lane,
        edit: LaneEdit::Remove(0),
    }));
    assert_eq!(studio.control_value(0), Some(532.0), "a stored base");
    let mut song = studio.project().clone();
    song.controls[0].base = None;
    let mut studio = Studio::new(song, Box::new(room.clone())).with(Box::new(rack));
    assert_eq!(studio.control_value(0), None);
    let write = Command::Mode {
        lane,
        mode: Automation::Write,
    };
    studio.act(write.clone());
    assert_eq!(studio.automation(0), Automation::Latch);
    studio.act(Command::Play);
    play_on(&mut studio, &room);
    studio.act(write);
    play_on(&mut studio, &room);
    assert_eq!(studio.control_value(0), None);
    assert!(!studio.can_capture());
    assert!(!studio.is_held(0));
}

#[test]
fn cancellation_can_restore_a_latch_but_never_undo_a_later_turn() {
    let (mut studio, room, [_, pan]) = mix();
    studio.act(Command::Mode {
        lane: pan,
        mode: Automation::Touch,
    });
    studio.act(Command::Play);
    let volume = studio.touch(0).unwrap();
    let balance = studio.touch(1).unwrap();
    for hand in [volume, balance] {
        studio.act(Command::Touch { hand, value: 0.5 });
        play_on(&mut studio, &room);
        studio.act(Command::CancelTouch(hand));
    }
    play_on(&mut studio, &room);
    assert_eq!(studio.now().unwrap().held, [true, false]);
    assert_eq!(studio.control_value(0), Some(-15.0));
    assert_eq!(studio.control_value(1), Some(-0.25));

    let hand = studio.touch(0).unwrap();
    studio.act(Command::Touch { hand, value: 3.0 });
    studio.act(Command::Turn {
        control: 0,
        value: -24.0,
    });
    studio.act(Command::CancelTouch(hand));
    play_on(&mut studio, &room);
    assert_eq!(studio.control_value(0), Some(-24.0));
}

#[test]
fn a_midi_knob_owns_the_lane_only_after_it_reaches_the_hand() {
    let (mut studio, room, [lane, _]) = mix();
    studio.act(Command::Mode {
        lane,
        mode: Automation::Touch,
    });
    let knob = |value| studio::Midi::Control {
        channel: 0,
        number: 37,
        value,
    };
    studio.act(Command::Learn(Some(project::Does::Volume(None))));
    let input = studio.controller();
    input.say(knob(0));
    studio.look();
    studio.act(Command::Play);
    for cross in [false, true] {
        let hand = studio.touch(0).unwrap();
        studio.act(Command::Touch { hand, value: -6.0 });
        play_on(&mut studio, &room);
        input.say(knob(1));
        if cross {
            input.say(knob(127));
        }
        studio.look();
        studio.act(Command::Lift(hand));
        play_on(&mut studio, &room);
        assert_eq!(studio.is_held(0), cross);
        assert_eq!(
            studio.control_value(0),
            Some(if cross { 6.0 } else { -15.0 })
        );
    }
}

#[test]
fn a_write_armed_just_after_play_uses_the_lane_at_start_instead_of_the_idle_mix() {
    let (mut studio, room, [lane, _]) = mix();
    studio.act(Command::Edit(Edit::Lane {
        control: lane,
        edit: LaneEdit::Add(Step::new(q(2, 1), -32.0)),
    }));
    studio.act(Command::StartAt(q(2, 1)));
    studio.act(Command::Play);
    studio.act(Command::Mode {
        lane,
        mode: Automation::Write,
    });
    play_on(&mut studio, &room);
    assert!(studio.is_held(0));
    assert_eq!(studio.control_value(0), Some(-32.0));
}

#[test]
fn a_knob_and_a_switch_also_pick_up_the_lane_before_the_first_block() {
    let (mut studio, room, [lane, _]) = mix();
    let at = Address::new(studio.project().master.id, "muted");
    studio.act(Command::Edit(Edit::Automate {
        at,
        value: 1.0,
        name: "Mute".into(),
        line: false,
    }));
    studio.act(Command::Edit(Edit::Lane {
        control: lane,
        edit: LaneEdit::Add(Step::new(q(5, 1), -50.0)),
    }));
    let knob = |value| studio::Midi::Control {
        channel: 0,
        number: 12,
        value,
    };
    studio.act(Command::Learn(Some(project::Does::Volume(None))));
    let controller = studio.controller();
    controller.say(knob(82));
    studio.look();
    studio.act(Command::Play);
    studio.act(Command::StartAt(q(6, 1)));
    controller.say(knob(86)); // −15.31 dB, within one step of the lane.
    studio.act(Command::Perform(Gesture::Switch(2)));
    play_on(&mut studio, &room);
    assert_eq!(studio.now().unwrap().held, [true, false, true]);
    assert_eq!(studio.control_value(2), Some(0.0), "it started muted");
    let level = studio.control_value(0).unwrap();
    assert!((-15.32..-15.30).contains(&level), "{level}");
}

#[test]
fn starting_from_the_ruler_honours_write_only_on_the_armed_run() {
    let (mut studio, room, [lane, _]) = mix();
    studio.act(Command::Edit(Edit::Lane {
        control: lane,
        edit: LaneEdit::Add(Step::new(q(2, 1), -17.0)),
    }));
    studio.act(Command::Mode {
        lane,
        mode: Automation::Write,
    });
    studio.act(Command::PlayFrom(q(2, 1)));
    play_on(&mut studio, &room);
    assert!(studio.is_held(0));
    assert_eq!(studio.control_value(0), Some(-17.0));
    studio.act(Command::PlayFrom(q(1, 1)));
    play_on(&mut studio, &room);
    assert!(!studio.is_held(0));
    assert_eq!(studio.automation(0), Automation::Latch);
    studio.act(Command::Stop);
    play_on(&mut studio, &room);
    studio.act(Command::Mode {
        lane,
        mode: Automation::Write,
    });
    studio.act(Command::Stop);
    assert_eq!(studio.automation(0), Automation::Latch);
}
