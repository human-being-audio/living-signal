//! What it costs to draw sixty-four tracks while they play. The graphics card's
//! part is not counted.
//!
//! `cargo run --release -p desktop --example redraw`

#![expect(clippy::print_stdout, reason = "printing is what this example is for")]

use std::time::{Duration, Instant};

use desktop::{Window, app, crowd};
use rune::Env;
use studio::{Command, Gesture, Rehearsal, Studio};

fn main() {
    measure(false);
    measure(true);
}

fn measure(arranged: bool) {
    let room = Rehearsal::default();
    let mut window = Window::new(Studio::new(crowd(), Box::new(room.clone())));
    window.act(Command::Play);
    if arranged {
        window.show_arrangement();
    }
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut screen = app(move || window).headless_runtime((1_400.0, 900.0), env);
    // Each time something changes, and one frame of the screen goes by.
    let mut frames = |what: &str, frames: i64, change: Option<fn(i64) -> Command>| {
        let mut spent = vec![];
        for number in 0..frames {
            if let Some(change) = change {
                screen.update(|window, _| window.act(change(number)));
            }
            room.wait(800);
            let began = Instant::now();
            screen.frame(1.0 / 60.0);
            spent.push(began.elapsed());
        }
        spent.sort_unstable();
        let [middle, worst] = [spent[spent.len() / 2], spent[spent.len() - 1]]
            .map(|time: Duration| time.as_secs_f64() * 1_000.0);
        println!("{what}: {middle:.2} ms, worst {worst:.2} ms");
    };
    let launch = |_| Command::Perform(Gesture::LaunchScene(3));
    let nudge = |microseconds| Command::Nudge {
        track: 0,
        microseconds,
    };
    if arranged {
        frames("Arrangement, first", 1, Some(nudge));
        frames("Arrangement, playing", 200, None);
        frames("Arrangement, changing all the time", 100, Some(nudge));
    } else {
        frames("Launcher, first", 1, Some(launch));
        frames("Launcher, playing", 200, None);
        frames("Launcher, launching all the time", 100, Some(launch));
    }
}
