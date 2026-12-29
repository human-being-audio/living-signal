//! The strip along the top of the smallest window, with all in it that can be there at once.

use desktop::jam;
use project::Format;
use studio::{Command, Condition, Rehearsal, Studio, Understudies};

use crate::{Desk, until};

const SMALLEST: f32 = 1_064.0;

/// What is left free beside the last button.
const MARGIN: f32 = 8.0;

const LONG: &str = "A long night in the old warehouse";

/// What an input does, if one is heard.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Input {
    Nothing,
    Listens,
    Records,
}

const INPUTS: [Input; 3] = [Input::Nothing, Input::Listens, Input::Records];

/// What becomes of the export.
#[derive(Clone, Copy, Debug)]
enum Export {
    Runs,
    Waits,
    IsDone,
}

/// A song with a long name that isn't saved, a plugin on the Bass, and three problems.
fn full(width: f32, input: Input, rack: &Understudies) -> Desk {
    let room = Rehearsal::default();
    let mut song = jam();
    song.name = LONG.into();
    // Short, because an export has to end.
    for track in song.tracks.iter_mut() {
        track.placements.truncate(1);
        track.placements[0].length = timing::Quarters::whole(4);
    }
    let studio = Studio::new(song, Box::new(room.clone())).with(Box::new(rack.clone()));
    let mut desk = Desk::around(studio, room, (width, 320.0));
    desk.click("Devices of Bass");
    desk.click("New device");
    desk.letters("silk");
    desk.key(rune::Key::Enter, rune::Mods::default());
    desk.click("Devices of Bass");
    if input != Input::Nothing {
        let choice = desk.screen.state.studio.choices().first().cloned();
        desk.screen.state.act(Command::Listen { track: 1, choice });
    }
    if input == Input::Records {
        // Late enough that latency moves the second to the bar after, and that is said.
        desk.click("Launch Drop");
        desk.wait(65_280);
        desk.click("Launch Break");
        rack.miss(Format::Clap, "Silk", 4);
        desk.wait(480);
        until(&mut desk, |desk| desk.find("Recording").is_some());
        let all = desk.all();
        for said in ["3 · Spectral 85 ms", "Silk 4 gaps"] {
            assert!(all.iter().any(|(name, _)| name == said), "{said}");
        }
    }
    for problem in ["One of them", "Another", "The last"] {
        desk.screen.state.studio.report(problem.into());
    }
    desk.wait(480);
    desk
}

fn silk() -> Understudies {
    Understudies::of(&[("Silk", false)], &[])
}

/// All of the strip that is pressed or read, from left to right.
fn strip(desk: &Desk) -> Vec<(String, String, [f32; 4])> {
    let mut all = desk.all();
    // These two are under others.
    all.retain(|(name, on)| {
        let is_one = ["button", "slider", "text-field", "timer", "status"].contains(&&*on.role);
        is_one && on.bounds[1] < 50.0 && !["Problem", "Takes"].contains(&&**name)
    });
    let all = all.into_iter().map(|(name, on)| (name, on.role, on.bounds));
    let mut all: Vec<_> = all.collect();
    all.sort_by(|(.., one), (.., other)| one[0].total_cmp(&other[0]));
    all
}

/// Nothing leaves the window or lies over something else, and a finger finds everything.
#[track_caller]
pub(super) fn fits(desk: &Desk, window: f32, state: &str) {
    let strip = strip(desk);
    let edge = window - MARGIN;
    let mut end = 0.0;
    for (name, role, [x, y, width, height]) in &strip {
        let at = format!("{state}: {name} at {x}, {width} wide");
        assert!(*x >= end - 0.1 && x + width <= edge + 0.1, "{at}");
        if role == "button" || role == "slider" {
            assert!(*width >= 24.0 && *height >= 24.0 && *y >= 0.0, "{at}");
        }
        end = x + width;
    }
    let names: Vec<_> = strip.iter().map(|(name, ..)| name.as_str()).collect();
    for name in ["Loop", "Metronome", "Position", "Tempo", "Time signature"] {
        assert!(names.contains(&name), "{state}: {name} in {names:?}");
    }
    for name in ["Show Launcher", "Show Arrangement", "Capture", "Undo"] {
        assert!(names.contains(&name), "{state}: {name} in {names:?}");
    }
    for name in ["Redo", "Edit", "Map", "Project"] {
        assert!(names.contains(&name), "{state}: {name} in {names:?}");
    }
}

/// What can be read on a button. All of it is on the button.
#[track_caller]
fn read(desk: &Desk, button: &str) -> String {
    let [x, y, width, height] = desk.get(button).bounds;
    let mut all = desk.all();
    all.retain(|(name, on)| {
        let [left, top, ..] = on.bounds;
        let is_inside = left >= x && left < x + width && top >= y && top < y + height;
        on.role != "button" && is_inside && !name.is_empty()
    });
    assert_eq!(all.len(), 1, "{all:?}");
    let (words, on) = all.remove(0);
    let [left, _, across, _] = on.bounds;
    assert!(
        left >= x + 2.0 && left + across <= x + width - 2.0,
        "{across} of {width}"
    );
    words
}

#[test]
fn everything_fits_beside_an_export_whatever_an_input_does() {
    let folder = std::env::temp_dir().join(format!("strip-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for input in INPUTS {
        for export in [Export::Runs, Export::Waits, Export::IsDone] {
            let rack = silk();
            let mut desk = full(SMALLEST, input, &rack);
            let state = format!("{input:?}, {export:?}");
            fits(&desk, SMALLEST, &format!("{state}, before"));
            let room = desk.room.clone();
            let held = room.hold_files();
            if let Export::Waits = export {
                rack.set(Format::Clap, "Silk", &Condition::Starting);
            }
            desk.screen.state.act(Command::Export(folder.clone()));
            desk.wait(0);
            let (button, told, short) = match export {
                Export::Runs => ("Stop export", "Exporting 0%", "0%"),
                Export::Waits => {
                    drop(held);
                    until(&mut desk, |desk| {
                        desk.get("Stop export").description == "Waiting for Silk"
                    });
                    ("Stop export", "Waiting for Silk", "Waits")
                }
                Export::IsDone => {
                    drop(held);
                    let began = std::time::Instant::now();
                    while desk.find("Dismiss export").is_none() {
                        assert!(began.elapsed().as_secs() < 120, "it never ends");
                        std::thread::sleep(std::time::Duration::from_millis(5));
                        desk.wait(0);
                    }
                    ("Dismiss export", "Exported to ", "Done")
                }
            };
            fits(&desk, SMALLEST, &state);
            let said = desk.get(button).description;
            assert!(said.contains(told), "{state}: {said}");
            // What stands there says something, is whole, and doesn't come and go.
            for _ in 0..3 {
                assert_eq!(read(&desk, button), short, "{state}");
                desk.wait(0);
            }
            if input == Input::Nothing {
                // It has made all of its room before the name has to.
                let [_, _, least, _] = desk.get(button).bounds;
                let [_, _, name, _] = desk.get("Project").bounds;
                assert!(least < 38.0 && name > 100.0, "{state}: {least}, {name}");
            }
            // The mark for problems is under the last button, as always.
            let [x, _, width, _] = desk.get("Problem").bounds;
            assert!(
                (x + width + MARGIN - SMALLEST).abs() < 0.1,
                "{state}: {x}, {width}"
            );
            desk.click(button);
            assert!(desk.find(button).is_none(), "it can be pressed");
        }
    }
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn an_export_has_all_of_its_words_where_there_is_room() {
    let folder = std::env::temp_dir().join(format!("strip-wide-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    for (condition, words) in [
        (Condition::Running, "Exporting 0%"),
        (Condition::Starting, "Waiting for Silk"),
    ] {
        let rack = silk();
        let mut desk = full(1_400.0, Input::Listens, &rack);
        rack.set(Format::Clap, "Silk", &condition);
        let room = desk.room.clone();
        let held = room.hold_files();
        desk.screen.state.act(Command::Export(folder.clone()));
        desk.wait(0);
        if condition == Condition::Starting {
            drop(held);
        }
        until(&mut desk, |desk| {
            desk.get("Stop export").description == words
        });
        for _ in 0..3 {
            assert_eq!(read(&desk, "Stop export"), words);
            desk.wait(0);
        }
        fits(&desk, 1_400.0, words);
        desk.click("Stop export");
    }
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn bounce_and_export_can_be_stopped_separately_while_recording() {
    let folder = std::env::temp_dir().join(format!("strip-bounce-{}", project::Id::new().get()));
    std::fs::create_dir(&folder).unwrap();
    let mut desk = full(SMALLEST, Input::Records, &silk());
    let room = desk.room.clone();
    let held = room.hold_files();
    let source = desk.screen.state.studio.project().tracks[0].placements[0];
    desk.screen.state.act(Command::Export(folder.clone()));
    desk.screen.state.act(Command::Bounce(vec![(0, source)]));
    desk.wait(480);
    desk.wait(480);
    // Unlike one job, these two may share x but never y.
    let buttons = strip(&desk);
    for (i, (name, _, [x, y, w, h])) in buttons.iter().enumerate() {
        assert!(*x >= 0.0 && x + w <= SMALLEST - MARGIN + 0.1, "{name}");
        for (other, _, [left, top, across, high]) in &buttons[..i] {
            assert!(
                *x >= left + across - 0.1 || *y >= top + high || *top >= y + h,
                "{name} and {other}"
            );
        }
    }
    for name in ["Stop export", "Stop bounce"] {
        let [_, y, w, h] = desk.get(name).bounds;
        assert!(
            w >= 24.0 && h >= 24.0 && y >= 0.0 && y + h <= 50.0,
            "{name}"
        );
    }
    assert_eq!(desk.get("Stop bounce").description, "Bouncing 0%");
    assert_eq!(desk.get("Stop export").description, "Exporting 0%");
    desk.click("Stop bounce");
    assert!(desk.find("Stop bounce").is_none());
    assert!(desk.find("Stop export").is_some());
    desk.click("Stop export");
    drop(held);
    assert!(desk.find("Stop export").is_none());
    assert!(desk.find("Recording").is_some());
    std::fs::remove_dir_all(folder).unwrap();
}
