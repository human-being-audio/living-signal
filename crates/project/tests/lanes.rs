//! Controls that turn a setting of a plugin, and edits of their lanes.

use project::{Address, Control, Device, Edit, Format, Id, LaneEdit, Project, Step, Track};
use timing::Quarters;

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

/// A track with two plugins on it.
fn song() -> Project {
    let plugin = || Device::plugin(Format::Clap, "test.synth", "Synth", false);
    Project {
        tracks: vec![Track {
            name: "Lead".into(),
            devices: vec![plugin(), plugin()],
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    }
}

const CUTOFF: u32 = 7_001;

fn automate(song: &Project, device: usize, setting: u32, value: f64) -> Edit {
    let on = song.tracks[0].devices.get(device);
    Edit::Automate {
        at: on.map_or_default(|on| Address::new(on.id, setting)),
        name: "Cutoff".into(),
        value,
        line: false,
    }
}

fn lane(song: &Project, edit: LaneEdit) -> Edit {
    let control = song.controls[0].id;
    Edit::Lane { control, edit }
}

#[test]
fn a_setting_of_a_plugin_gets_a_control_that_starts_where_it_is() {
    let mut song = song();
    let cutoff = automate(&song, 1, CUTOFF, 440.0);
    song.apply(&cutoff);
    let control = &song.controls[0];
    assert_eq!(control.name, "Cutoff");
    assert_eq!(song.device_at(control.turns.part), Some((0, 1)));
    assert_eq!(control.setting(), Some(CUTOFF));
    assert_eq!(control.steps, [Step::new(q(0, 1), 440.0)]);
    let before = song.clone();
    // It has only one for each, and nothing that isn't there.
    for nothing in [
        automate(&before, 1, CUTOFF, 3.0),
        automate(&before, 2, CUTOFF, 3.0),
        automate(&before, 0, CUTOFF, f64::NAN),
        Edit::Automate {
            at: Address::new(before.tracks[0].id, 1),
            name: "Gone".into(),
            value: 0.0,
            line: true,
        },
    ] {
        song.apply(&nothing);
        assert_eq!(song, before);
    }
    song.apply(&automate(&before, 0, CUTOFF, 1.0));
    assert_eq!(song.controls.len(), 2, "another plugin has its own");
    assert_eq!(Project::from_text(&song.to_text()).unwrap(), song);

    song.apply(&Edit::Automate {
        at: Address::new(before.tracks[0].devices[0].id, 9),
        name: " ".into(),
        value: 2.0,
        line: true,
    });
    let last = song.controls.pop().unwrap();
    assert_eq!(
        (last.name.as_str(), last.steps),
        ("Setting", vec![Step::line(q(0, 1), 2.0)])
    );

    let [gone, left] = [0, 1].map(|control| song.controls[control].id);
    song.apply(&Edit::RemoveControl(gone));
    let ids: Vec<Id> = song.controls.iter().map(|control| control.id).collect();
    assert_eq!(ids, [left]);
    song.apply(&Edit::RemoveControl(gone));
    assert_eq!(song.controls.len(), 1);
}

/// Somebody takes the lane of a setting away while a song plays, and makes another one. The
/// song that is kept for Undo takes on what is new, and that setting has a lane already.
#[test]
fn a_song_that_takes_on_newer_parts_still_has_one_lane_for_a_setting() {
    let mut before = song();
    before.apply(&automate(&before.clone(), 0, CUTOFF, 1.0));
    let mut now = before.clone();
    now.apply(&Edit::RemoveControl(before.controls[0].id));
    now.apply(&automate(&before, 0, CUTOFF, 3.0));
    now.apply(&automate(&before, 1, CUTOFF, 5.0));
    let mut whole = before.clone();
    whole.include_destinations(&now);
    let ids = |song: &Project| song.controls.iter().map(|lane| lane.id).collect::<Vec<_>>();
    assert_eq!(ids(&whole), [before.controls[0].id, now.controls[1].id]);
    assert_eq!(whole.controls[0], before.controls[0]);
    assert_eq!(Project::from_text(&whole.to_text()), Ok(whole));
}

#[test]
fn the_steps_of_a_lane_are_added_moved_and_removed() {
    let mut song = song();
    let cutoff = automate(&song, 0, CUTOFF, 1.0);
    song.apply(&cutoff);
    let mut check = |edit: LaneEdit, expected: &[Step]| {
        let edit = lane(&song, edit);
        song.apply(&edit);
        assert_eq!(song.controls[0].steps, expected);
        song.controls[0].clone()
    };
    let first = || Step::new(q(0, 1), 1.0);
    let new = |at, value| LaneEdit::Add(Step::line(q(at, 1), value));
    check(new(8, 3.0), &[first(), Step::line(q(8, 1), 3.0)]);
    check(
        new(4, 2.0),
        &[first(), Step::line(q(4, 1), 2.0), Step::line(q(8, 1), 3.0)],
    );
    let two = [first(), Step::line(q(4, 1), 9.0), Step::line(q(8, 1), 3.0)];
    check(new(4, 9.0), &two);
    check(new(-1, 9.0), &two);
    check(LaneEdit::Add(Step::new(q(2, 1), f64::INFINITY)), &two);
    // It goes no further than the ones beside it.
    let change = |step, at: i64, value| LaneEdit::Change {
        step,
        at: q(at, 1),
        value,
    };
    let there = Step::line(q(8, 1), 5.0);
    check(
        change(1, 20, 5.0),
        &[first(), there, Step::line(q(8, 1), 3.0)],
    );
    let start = || Step::line(q(0, 1), 5.0);
    check(
        change(1, -3, 5.0),
        &[first(), start(), Step::line(q(8, 1), 3.0)],
    );
    check(
        change(2, 30, 3.0),
        &[first(), start(), Step::line(q(30, 1), 3.0)],
    );
    let same = [first(), start(), Step::line(q(30, 1), 3.0)];
    check(change(2, 30, f64::NAN), &same);
    check(change(9, 3, 1.0), &same);
    let held = LaneEdit::Line {
        step: 1,
        line: false,
    };
    let now = [first(), Step::new(q(0, 1), 5.0), Step::line(q(30, 1), 3.0)];
    check(held, &now);
    check(LaneEdit::Remove(1), &[first(), Step::line(q(30, 1), 3.0)]);
    check(LaneEdit::Remove(4), &[first(), Step::line(q(30, 1), 3.0)]);
    // Without any it is up to the plugin.
    check(LaneEdit::Remove(0), &[Step::line(q(30, 1), 3.0)]);
    let empty = check(LaneEdit::Remove(0), &[]);
    assert_eq!(empty.value_at(q(3, 1)), None);
}

#[test]
fn a_lane_says_where_it_is_on_any_beat() {
    let control = Control {
        turns: Address::new(Id::new(), 1),
        steps: vec![
            Step::line(q(2, 1), 1.0),
            Step::new(q(6, 1), 3.0),
            Step::new(q(6, 1), 0.5),
        ],
        ..Control::default()
    };
    let at = |beat| control.value_at(beat);
    assert_eq!(at(q(1, 1)), None, "only the plugin knows");
    assert_eq!(at(q(2, 1)), Some(1.0));
    assert_eq!(at(q(4, 1)), Some(2.0));
    assert_eq!(at(q(6, 1)), Some(0.5));
    assert_eq!(at(q(99, 1)), Some(0.5));
    // One of our own starts at 0.
    let ours = Control {
        turns: Address::default(),
        ..control
    };
    assert_eq!(ours.value_at(q(1, 1)), Some(0.0));
}

#[test]
fn each_of_these_is_one_step_with_a_name() {
    let mut song = song();
    let cutoff = automate(&song, 0, 1, 0.0);
    song.apply(&cutoff);
    let lane = |edit| lane(&song, edit);
    let step = Step::new(q(1, 1), 1.0);
    for (edit, name) in [
        (cutoff, "Automate"),
        (Edit::RemoveControl(song.controls[0].id), "Delete lane"),
        (lane(LaneEdit::Add(step)), "Add point"),
        (
            lane(LaneEdit::Change {
                step: 0,
                at: q(1, 1),
                value: 0.0,
            }),
            "Move point",
        ),
        (
            lane(LaneEdit::Line {
                step: 0,
                line: true,
            }),
            "Line",
        ),
        (lane(LaneEdit::Remove(0)), "Delete point"),
    ] {
        assert_eq!(edit.name(), name);
    }
}

#[test]
fn our_devices_keep_the_base_on_the_device_through_edits_and_reopen() {
    let mut project = song();
    let bass = Device::new("bass", project::Settings::new());
    let id = bass.id;
    project.tracks[0].devices[0] = bass;
    project.apply(&Edit::set(id, "cutoff", 500.0));
    let at = Address::new(id, "cutoff");
    project.apply(&Edit::Automate {
        at: at.clone(),
        name: "Cutoff".into(),
        value: 500.0,
        line: true,
    });
    let lane = &mut project.controls[0];
    assert_eq!(lane.base, None);
    assert_eq!(lane.turns, at);
    lane.steps = vec![Step::new(q(2, 1), 1_500.0)];
    let text = project.to_text();
    assert!(text.contains("device-controls"));
    let mut reopened = Project::from_text(&text).unwrap();
    assert_eq!(project, reopened);
    for (to, expected) in [(500.0, 500.0), (-80.0, 40.0), (10_000.0, 6_000.0)] {
        reopened.apply(&Edit::set(id, "cutoff", to));
        let lane = &reopened.controls[0];
        let play = reopened.song(48_000).unwrap();
        assert_eq!(reopened.control_at(lane, q(1, 1)), Some(expected));
        assert_eq!(play.value_at(0, q(1, 1)), Some(expected));
        assert_eq!(play.value_at(0, q(2, 1)), Some(1_500.0));
    }
    reopened.apply(&Edit::Set { at, value: None });
    let reset = reopened.song(48_000).unwrap();
    assert_eq!(reset.value_at(0, q(0, 1)), Some(700.0));
}

#[test]
fn a_plugin_lane_remembers_its_base_when_the_points_go() {
    let mut project = song();
    project.apply(&automate(&project.clone(), 0, CUTOFF, 830.25));
    let id = project.controls[0].id;
    project.apply(&Edit::Lane {
        control: id,
        edit: LaneEdit::Remove(0),
    });
    let text = project.to_text();
    assert!(text.contains("device-controls"));
    let opened = Project::from_text(&text).unwrap();
    let lane = &opened.controls[0];
    assert_eq!(lane.base, Some(830.25));
    assert_eq!(lane.steps, []);
    assert_eq!(opened.control_at(lane, q(1, 1)), Some(830.25));
    assert_eq!(
        opened.song(48_000).unwrap().value_at(0, q(1, 1)),
        Some(830.25)
    );
}
