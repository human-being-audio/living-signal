//! Takes with a recording. They need files before they can be in the song, and somebody else
//! makes those.

use desktop::jam;
use project::Edit;
use rune::Key;
use studio::{Command, Gesture};

use super::{focused, open, press, reasons, rows, run, waiting};
use crate::{Desk, until};

/// The Bass hears an input, so there is a recording in every take.
pub(super) fn listening() -> Desk {
    let mut desk = Desk::with(jam(), (1_064.0, 500.0));
    desk.click("Edit");
    desk.click("Bass input");
    desk.click("Room 1 and 2");
    desk.wait(480);
    desk.click("Edit");
    desk
}

#[test]
fn a_take_on_its_way_says_so_and_the_others_wait() {
    let mut desk = listening();
    run(&mut desk, 0);
    desk.click("Play");
    for _ in 0..100 {
        desk.wait(9_600);
    }
    desk.click("Stop");
    desk.wait(48_000);
    assert_eq!(waiting(&desk), 2);
    desk.click("Takes");
    let room = desk.room.clone();
    let held = room.hold_files();
    desk.click("Capture (take 1)");
    assert_eq!(desk.get("Take 1").value, "Capturing");
    assert_eq!(desk.get("Take 2").value, "");
    let names = [
        "Capture (take 1)",
        "Discard (take 1)",
        "Capture (take 2)",
        "Discard all",
    ];
    for name in names {
        assert!(desk.get(name).disabled, "{name}");
        // Nothing is said, because nothing went wrong.
        desk.click(name);
        assert_eq!(desk.screen.state.studio.problem(), None);
    }
    assert!(!desk.get("Discard (take 2)").disabled);
    assert!(desk.screen.state.studio.is_capturing());
    assert_eq!(waiting(&desk), 2);
    drop(held);
    until(&mut desk, |desk| !desk.screen.state.studio.is_capturing());
    desk.wait(480);
    assert_eq!(rows(&desk), ["Take 1"]);
    assert!(!desk.get("Capture (take 1)").disabled);
}

/// It fitted when its files were begun, and doesn't any more when they are there.
#[test]
fn a_take_that_fails_on_its_way_says_why_in_its_row() {
    let mut desk = listening();
    run(&mut desk, 0);
    run(&mut desk, 1);
    desk.click("Takes");
    let state = &mut desk.screen.state;
    let older = state.studio.waiting_takes().last().expect("two").0;
    let room = desk.room.clone();
    let held = room.hold_files();
    state.act(Command::CaptureTake(older));
    state.act(Command::Edit(Edit::RemoveTrack(0)));
    desk.wait(480);
    assert!(reasons(&desk).is_empty());
    drop(held);
    until(&mut desk, |desk| !desk.screen.state.studio.is_capturing());
    desk.wait(480);
    let why = desk.screen.state.studio.refused_capture();
    let why = why.expect("its track is gone").to_owned();
    let said = reasons(&desk);
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].0, why);
    assert!(said[0].1.bounds[1] > desk.get("Take 2").bounds[1]);
}

/// `Capture` means what is being played then, so no row has anything to say, however often
/// it is pressed.
#[test]
fn a_run_that_fails_on_its_way_says_nothing_about_the_takes() {
    let mut desk = listening();
    run(&mut desk, 0);
    desk.click("Project");
    desk.click("Takes");
    let launch = Command::Perform(Gesture::LaunchScene(1));
    desk.screen.state.act(launch);
    desk.wait(96_000);
    let room = desk.room.clone();
    let held = room.hold_files();
    desk.screen.state.act(Command::Capture);
    desk.wait(480);
    let state = &mut desk.screen.state;
    assert!(state.studio.is_capturing());
    state.act(Command::Capture);
    state.act(Command::Edit(Edit::RemoveTrack(0)));
    drop(held);
    until(&mut desk, |desk| !desk.screen.state.studio.is_capturing());
    desk.wait(480);
    assert!(desk.screen.state.studio.refused_capture().is_some());
    assert_eq!(rows(&desk), ["Take 1"]);
    assert!(reasons(&desk).is_empty());
}

/// The one that somebody was on goes later, while nobody touches anything.
#[test]
fn focus_waits_for_a_take_on_its_way() {
    let mut desk = listening();
    run(&mut desk, 0);
    run(&mut desk, 1);
    open(&mut desk);
    press(&mut desk, Key::Home);
    assert_eq!(focused(&desk).as_deref(), Some("Capture (take 1)"));
    let room = desk.room.clone();
    let held = room.hold_files();
    press(&mut desk, Key::Enter);
    for _ in 0..10 {
        desk.wait(4_800);
        assert!(desk.screen.state.studio.is_capturing());
        assert_eq!(rows(&desk), ["Take 1", "Take 2"]);
        assert_eq!(focused(&desk).as_deref(), Some("Capture (take 1)"));
    }
    drop(held);
    until(&mut desk, |desk| {
        assert_eq!(focused(desk).as_deref(), Some("Capture (take 1)"));
        !desk.screen.state.studio.is_capturing()
    });
    desk.wait(480);
    assert_eq!(rows(&desk), ["Take 1"]);
    assert_eq!(focused(&desk).as_deref(), Some("Capture (take 1)"));
}
