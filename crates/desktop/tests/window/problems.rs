//! The place for problems. It is there in the smallest window too, and takes no room from
//! anything that somebody may be about to press.

use desktop::jam;
use project::Edit;
use rune::{Key, Mods};
use studio::Command;

use crate::{Desk, Found};

const WHY: &str = "A track or control in the take was removed. Undo the removal and try Capture \
                   again.";

/// Everything in the strip but the place for problems.
fn strip(desk: &Desk) -> Vec<(String, [f32; 4])> {
    let mut all = desk.all();
    all.retain(|(name, found)| {
        let is_pressed = ["button", "slider", "text-field", "timer"].contains(&&*found.role);
        is_pressed && found.bounds[1] < 50.0 && name != "Problem"
    });
    let mut all: Vec<_> = all
        .into_iter()
        .map(|(name, on)| (name, on.bounds))
        .collect();
    all.sort_by(|(one, _), (other, _)| one.cmp(other));
    all
}

/// The Bass hears an input, so the strip says `Listening` and has the least room.
fn listening(width: f32) -> Desk {
    let mut desk = Desk::with(jam(), (width, 500.0));
    desk.click("Edit");
    desk.click("Bass input");
    desk.click("Room 1 and 2");
    desk.wait(480);
    desk.click("Edit");
    desk
}

fn report(desk: &mut Desk, count: usize) {
    for problem in 0..count {
        let why = if problem == 0 {
            WHY.into()
        } else {
            format!("Another problem, number {problem}")
        };
        desk.screen.state.studio.report(why);
    }
    desk.wait(480);
}

/// What can be read on it, from left to right.
fn words(desk: &Desk) -> Vec<(String, Found)> {
    let [x, y, width, height] = desk.get("Problem").bounds;
    let mut all = desk.all();
    all.retain(|(name, on)| {
        let [left, top, ..] = on.bounds;
        let is_inside = left >= x && left < x + width && top >= y && top < y + height;
        on.role != "button" && is_inside && !name.is_empty()
    });
    all
}

#[test]
fn nothing_moves_when_a_problem_comes_or_goes() {
    for width in [1_064.0, 1_100.0, 1_150.0, 1_250.0, 1_400.0, 1_800.0] {
        for (hears, count) in [(false, 1), (false, 3), (true, 1), (true, 3)] {
            let mut desk = if hears {
                listening(width)
            } else {
                let mut desk = Desk::with(jam(), (width, 500.0));
                // The name says that this isn't saved, so it is long.
                desk.screen.state.act(Command::Edit(Edit::AddTrack));
                desk.wait(480);
                desk
            };
            let before = strip(&desk);
            assert!(before.len() > 12, "{before:?}");
            report(&mut desk, count);
            assert!(desk.find("Problem").is_some());
            assert_eq!(strip(&desk), before, "{width}, {count} came");
            desk.click("Problem");
            desk.click("Dismiss");
            assert!(desk.find("Problem").is_none());
            assert_eq!(strip(&desk), before, "{width}, {count} went");
        }
    }
}

#[test]
fn the_smallest_window_says_that_there_is_a_problem_and_how_many() {
    for (count, said) in [(1, "Problem"), (3, "3 problems"), (41, "41 problems")] {
        let mut desk = listening(1_064.0);
        report(&mut desk, count);
        let [x, y, width, height] = desk.get("Problem").bounds;
        // All of it is inside the window and the strip.
        assert!(x + width <= 1_064.0 && y + height <= 50.0);
        let words = words(&desk);
        if count == 1 {
            // That is its name too, and a screen reader isn't told the same twice.
            assert_eq!((words.len(), said), (0, "Problem"));
        } else {
            assert_eq!(words.len(), 1);
            assert_eq!(words[0].0, said);
            let [left, _, across, _] = words[0].1.bounds;
            assert!(left > x && left + across < x + width, "{across} of {width}");
        }
        // No letter is cut off: the smallest letters are about 5 wide.
        #[expect(clippy::cast_precision_loss, reason = "a few letters")]
        let least = said.len() as f32 * 5.0;
        assert!(width > least, "{width} for {said}");
        // It is under the name of the song, and nothing else that can be pressed is there.
        for (name, [left, top, across, tall]) in strip(&desk) {
            let is_beside = left >= x + width || left + across <= x;
            assert!(is_beside || top + tall <= y || name == "Takes", "{name}");
        }
        desk.click("Problem");
        assert!(desk.find(WHY).is_some());
        let [left, top, across, tall] = desk.get("Dismiss").bounds;
        assert!(left >= 0.0 && left + across <= 1_064.0 && top + tall <= 500.0);
    }
}

/// The words are there as soon as there is room that nothing else has.
#[test]
fn a_wide_window_says_what_the_problem_is() {
    let mut desk = Desk::with(jam(), (1_800.0, 500.0));
    report(&mut desk, 1);
    assert_eq!(words(&desk)[0].0, WHY);
    let button = desk.get("Problem").bounds;
    assert_eq!(button[3], 24.0);
    assert!(button[0] + button[2] <= desk.get("Undo").bounds[0]);
    report(&mut desk, 2);
    let said = words(&desk);
    assert_eq!(said[0].0, format!("2 problems: {WHY}"));
}

/// A screen reader hears the same whatever there is room for.
#[test]
fn a_problem_is_told_in_full_however_wide_the_window_is() {
    for width in [1_064.0, 1_800.0] {
        let mut desk = Desk::with(jam(), (width, 500.0));
        report(&mut desk, 1);
        assert_eq!(desk.get("Problem").description, WHY);
        report(&mut desk, 2);
        assert_eq!(
            desk.get("Problem").description,
            format!("2 problems: {WHY}")
        );
    }
}

/// What stands under the name is low, so the menu behind the name has it too.
#[test]
fn the_project_menu_shows_the_problems_while_there_are_any() {
    let mut desk = Desk::with(jam(), (1_064.0, 500.0));
    let item = |desk: &Desk| {
        let mut all = desk.all().into_iter();
        all.find(|(name, on)| name == "Problems" && on.role == "menu-item")
    };
    desk.click("Project");
    assert!(item(&desk).is_none());
    desk.key(Key::Escape, Mods::default());
    report(&mut desk, 3);
    desk.click("Project");
    let (_, found) = item(&desk).expect("there are some");
    assert!(found.bounds[3] >= 24.0);
    desk.click("Problems");
    for problem in [WHY, "Another problem, number 2"] {
        assert!(desk.find(problem).is_some(), "{problem}");
    }
}
