//! The place for problems, while the strip along the top has the least room for it.

use desktop::{Window, jam};
use studio::{Command, Rehearsal, Studio};

use super::listen;

/// `one-problem` and `three-problems`, while an input is heard.
pub(super) fn still(name: &str) -> Window {
    let room = Rehearsal::default();
    let mut window = Window::new(Studio::new(jam(), Box::new(room.clone())));
    let choice = window.studio.choices().first().cloned();
    window.act(Command::Listen { track: 1, choice });
    let all = [
        "A track or control in the take was removed. Undo the removal and try Capture again.",
        "Vital 3 gaps",
        "Damaged and left out or set back: a clip on Drums that isn't there",
    ];
    let count = if name == "three-problems" { 3 } else { 1 };
    for problem in &all[..count] {
        window.studio.report((*problem).into());
    }
    listen(&mut window, &room, 5);
    window
}
