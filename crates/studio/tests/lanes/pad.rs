//! A gesture has one destination per axis and one entry in history.
use super::{steps, studio};
use project::{Axis, Edit, Format, Id, Project, What};
use studio::{Command, Pad};
use timing::Quarters;

fn assign(part: Id, axis: Axis, what: impl Into<What>) -> Command {
    Command::Pad(Pad::Assign {
        part,
        axis,
        what: Some(what.into()),
    })
}

fn sweep(part: Id, preview: bool) -> Command {
    Command::Pad(Pad::Move {
        part,
        preview,
        values: [Some(("cutoff".into(), 3600.)), Some(("spread".into(), 1.5))],
    })
}

#[test]
fn a_sweep_moves_a_setting_and_a_lane_in_one_edit() {
    let (mut s, _, _) = studio();
    let part = s.project().tracks[1].devices[0].id;
    s.act(Command::Automate {
        track: 1,
        device: 0,
        setting: 1,
    });
    let before = s.project().clone();
    let step = s.undo_step();
    s.act(Command::Pad(Pad::Move {
        part,
        preview: true,
        values: [Some(("cutoff".into(), 3600.)), None],
    }));
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_step(), step);
    s.act(sweep(part, false));
    assert_eq!(s.project().device(part).unwrap().settings["cutoff"], 3600.);
    assert_eq!(steps(&s, 0), [(Quarters::ZERO, 1.5)]);
    s.act(Command::Undo);
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_step(), step);
}

#[test]
fn a_bad_axis_or_a_stale_sweep_cannot_move_the_other_control() {
    let (mut s, _, _) = studio();
    let part = s.project().tracks[1].devices[0].id;
    let before = s.project().clone();
    for value in [("oops", 1.0), ("spread", f64::NAN)] {
        s.act(Command::Pad(Pad::Move {
            part,
            preview: false,
            values: [
                Some(("cutoff".into(), 5500.)),
                Some((value.0.into(), value.1)),
            ],
        }));
        assert_eq!(s.project(), &before);
    }
    s.act(assign(part, Axis::X, "spread"));
    let swapped = s.project().clone();
    assert_eq!(
        swapped.device(part).unwrap().axes(),
        [Some("spread".into()), Some("cutoff".into())]
    );
    assert_eq!(
        swapped.device(part).unwrap().settings,
        before.device(part).unwrap().settings
    );
    assert!(
        swapped
            .device(part)
            .unwrap()
            .wired_like(before.device(part).unwrap())
    );
    s.act(sweep(part, false));
    assert_eq!(s.project(), &swapped);
    s.act(Command::Undo);
    assert_eq!(s.project(), &before);
}

#[test]
fn plugin_axes_use_stable_numbers_and_a_reported_value_or_nothing() {
    let (mut s, _, rack) = studio();
    let part = s.project().tracks[1].devices[1].id;
    let before = s.project().clone();
    rack.turn(Format::Clap, "Sweep", 10, f64::NAN);
    s.act(assign(part, Axis::X, 10u32));
    assert_eq!(s.problem(), Some("The plugin didn't say where Cutoff is"));
    assert_eq!(s.project(), &before);
    rack.turn(Format::Clap, "Sweep", 10, 440.);
    s.act(assign(part, Axis::X, 10u32));
    assert_eq!(steps(&s, 0), [(Quarters::ZERO, 440.)]);
    assert_eq!(
        s.pad_controls(1, 1)[0].as_ref().unwrap().value.to_bits(),
        440f64.to_bits()
    );
    s.act(Command::Undo);
    assert_eq!(s.project(), &before);
    s.act(Command::Redo);
    s.act(assign(part, Axis::Y, 2u32));
    let both = s.project().clone();
    s.act(Command::Pad(Pad::Move {
        part,
        preview: false,
        values: [Some((10u32.into(), 20_555.)), Some((2u32.into(), 4.7))],
    }));
    assert_eq!(steps(&s, 0), [(Quarters::ZERO, 20_000.)]);
    assert_eq!(steps(&s, 1), [(Quarters::ZERO, 5.)]);
    let reopened = Project::from_text(&s.project().to_text()).unwrap();
    assert_eq!(
        reopened.device(part).unwrap().axes(),
        [Some(10u32.into()), Some(2u32.into())]
    );
    s.act(Command::Undo);
    assert_eq!(s.project(), &both);
    s.act(Command::Edit(Edit::RemoveControl(both.controls[1].id)));
    assert!(s.pad_controls(1, 1)[1].is_none());
    assert!(s.pad_controls(1, 1)[0].is_some());
}
