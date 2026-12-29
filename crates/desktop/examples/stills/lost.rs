//! Sound that never arrived: on a take, its passes, the clip that is made of it and that clip
//! when it is open.

use std::{thread, time::Duration};

use desktop::Window;
use project::{Edit, Region};
use studio::{Command, Rehearsal, Studio};
use timing::Quarters;

use super::{arranged, listen};

/// `lost-take`, `lost-passes`, `lost` with the clip, and `lost-open`. Of the recording 400,
/// 10 and 60 ms are missing.
pub(super) fn still(name: &str) -> Window {
    let room = Rehearsal::default();
    let mut window = Window::new(Studio::new(arranged(), Box::new(room.clone())));
    let choice = window.studio.choices().get(2).cloned();
    window.act(Command::Listen { track: 1, choice });
    if name == "lost-passes" {
        window.act(Command::Edit(Edit::Loop(Region {
            at: Quarters::ZERO,
            length: Quarters::whole(4),
            on: true,
        })));
    }
    window.act(Command::Play);
    for lost in [19_200, 480, 2_880] {
        listen(&mut window, &room, 80);
        room.lose(lost);
    }
    listen(&mut window, &room, 80);
    window.act(Command::Stop);
    listen(&mut window, &room, 50);
    while window.studio.finishing_recording() || !is_known(&window) {
        thread::sleep(Duration::from_millis(5));
        window.look();
    }
    window.act(Command::Dismiss);
    window.show_arrangement();
    let take = window.studio.takes().list[0].id;
    match name {
        "lost-take" => window.show_takes(true),
        "lost-passes" => {
            window.show_takes(true);
            window.show_passes(take);
        }
        _ => {
            let before = window.studio.project().clips.len();
            window.act(Command::Capture);
            while window.studio.is_capturing() || window.studio.reads() > 0 {
                thread::sleep(Duration::from_millis(5));
                window.look();
            }
            if name == "lost-open" {
                window.show_notes(before, false);
            }
        }
    }
    window
}

fn is_known(window: &Window) -> bool {
    let takes = window.studio.takes().list;
    let mut passes = takes.iter().flat_map(|take| &take.passes);
    takes.iter().any(|take| take.lost.is_some()) || passes.any(|pass| pass.lost.is_some())
}
