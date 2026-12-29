//! A click for whoever plays, in the transport.

use desktop::{crowd, jam};
use rune::{Key, Mods};
use studio::Command;

use crate::{Desk, until};

const METRONOME: &str = "Metronome";

/// The song is as it was: it has no step to undo, and is still saved.
#[test]
fn a_press_or_a_key_turns_it_on_and_off() {
    let mut desk = Desk::with(jam(), (1_064.0, 320.0));
    let is_on = |desk: &Desk, is_on| {
        let found = desk.get(METRONOME);
        assert_eq!((found.role.as_str(), found.checked), ("button", is_on));
        assert!(!found.disabled);
        assert_eq!(desk.screen.state.studio.has_metronome(), is_on);
    };
    is_on(&desk, false);
    desk.click(METRONOME);
    is_on(&desk, true);
    desk.click("Play");
    desk.wait(48_000);
    desk.letter("m");
    is_on(&desk, false);
    assert!(desk.find("Stop").is_some(), "the song plays on");
    desk.letter("m");
    is_on(&desk, true);
    desk.click("Show Arrangement");
    is_on(&desk, true);
    desk.letter("m");
    is_on(&desk, false);
    assert!(desk.get("Undo").disabled);
    assert!(desk.find("Jam").is_some(), "there is nothing to save");
}

/// A letter in a name is only a letter.
#[test]
fn writing_a_name_leaves_it_alone() {
    let mut desk = Desk::with(jam(), (1_064.0, 600.0));
    desk.click("Edit");
    desk.click("Rename Drums");
    desk.letters("mm");
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.screen.state.studio.project().tracks[0].name, "mm");
    assert!(!desk.get(METRONOME).checked);
}

/// The widest that the strip gets: a long latency, an input that is recorded and a song
/// that isn't saved.
#[test]
fn it_fits_in_the_smallest_window_while_an_input_is_recorded() {
    let mut desk = Desk::with(crowd(), (1_064.0, 320.0));
    let choice = desk.screen.state.studio.choices().get(2).cloned();
    assert!(choice.is_some());
    desk.screen.state.act(Command::Listen { track: 5, choice });
    desk.screen
        .state
        .act(Command::Monitor { track: 5, on: true });
    desk.screen.state.act(Command::Nudge {
        track: 0,
        microseconds: 1,
    });
    desk.click("Launch Scene 1");
    for _ in 0..10 {
        desk.wait(9_600);
    }
    until(&mut desk, |desk| desk.find("Recording").is_some());
    let all = desk.all();
    let latency = all.iter().find(|(name, _)| name.starts_with("Monitor 1"));
    let latency = latency.expect("it is monitored").0.as_str();
    let names = [
        "Stop",
        "Loop",
        METRONOME,
        "Position",
        "Tempo",
        "Time signature",
        latency,
        "Show Launcher",
        "Show Arrangement",
        "Capture",
        "Recording",
        "Undo",
        "Redo",
        "Edit",
        "Map",
        "Project",
    ];
    let mut end = 0.0;
    for name in names {
        let [x, _, width, _] = desk.get(name).bounds;
        assert!(x >= end && width > 20.0, "{name} at {x}, {width} wide");
        end = x + width;
    }
    assert!(end <= 1_064.0, "it ends at {end}");
}
