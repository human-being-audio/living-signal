//! The passes of a take that went round a loop, in the list under `Capture`.

use std::{thread, time::Duration};

use desktop::{Window, jam};
use project::{Edit, Region};
use studio::{Command, Rehearsal, Studio};
use timing::Quarters;

use super::{launch, listen};

/// `passes` of a take between two that never looped, `passes-many` with several hundred,
/// `passes-captured` after one was captured, `passes-refused` after another was wanted at the
/// same place, and `passes-closed` before anybody has unfolded them.
pub(super) fn still(name: &str) -> Window {
    let room = Rehearsal::default();
    let mut window = Window::new(Studio::new(jam(), Box::new(room.clone())));
    listen(&mut window, &room, 5);
    run(&mut window, &room, 0, 350);
    let length = if name == "passes-many" { 1 } else { 16 };
    let region = Region {
        at: Quarters::ZERO,
        length: Quarters::whole(length),
        on: true,
    };
    window.act(Command::Edit(Edit::Loop(region)));
    // At 174 BPM. Two whole passes of four bars, and a part of the third.
    let looks = if name == "passes-many" { 11_000 } else { 730 };
    run(&mut window, &room, 1, looks);
    window.act(Command::Edit(Edit::Loop(Region {
        on: false,
        ..region
    })));
    run(&mut window, &room, 0, 900);
    let looped = loop {
        let takes = window.studio.takes().list;
        if let Some(take) = takes.into_iter().find(|take| !take.passes.is_empty()) {
            break take;
        }
        thread::sleep(Duration::from_millis(5));
        window.look();
    };
    window.show_takes(true);
    if name != "passes-closed" {
        window.show_passes(looped.id);
    }
    let captured: &[u64] = match name {
        "passes-captured" => &[0],
        "passes-refused" => &[2, 0],
        _ => &[],
    };
    for &pass in captured {
        window.act(Command::CapturePass {
            take: looped.id,
            pass,
        });
        window.look();
    }
    window
}

fn run(window: &mut Window, room: &Rehearsal, scene: usize, looks: usize) {
    window.act(launch(scene));
    listen(window, room, looks);
    window.act(Command::Stop);
    listen(window, room, looks.min(50));
}
