//! What it costs the window to look at what is played, with and without the scopes and the
//! spectrum of a chain, also when there is no room to show them.
//!
//! `cargo run --release -p desktop --example looks`

#![expect(clippy::print_stdout, reason = "it is a report")]

use std::time::Instant;

use desktop::{Window, app, crowd, jam};
use project::Project;
use rune::Env;
use studio::{Command, Rehearsal, Studio};

/// Microseconds for each look, and for each hundredth of a second of sound, both from the
/// middle of many.
fn cost(project: Project, is_open: bool, size: (f32, f32)) -> (f64, f64) {
    let room = Rehearsal::default();
    let mut window = Window::new(Studio::new(project, Box::new(room.clone())));
    if is_open {
        window.show_devices(1);
    }
    window.act(Command::Play);
    // It is drawn once, so that it knows what there is room for.
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut screen = app(move || window).headless_runtime(size, env);
    screen.frame(0.0);
    let window = &mut screen.state;
    let (mut looks, mut sounds) = (vec![], vec![]);
    for _ in 0..600 {
        let began = Instant::now();
        room.wait(480);
        sounds.push(began.elapsed().as_secs_f64() * 1e6);
        let began = Instant::now();
        window.look();
        looks.push(began.elapsed().as_secs_f64() * 1e6);
    }
    let middle = |times: &mut Vec<f64>| {
        times.drain(..100);
        times.sort_by(f64::total_cmp);
        times[times.len() / 2]
    };
    (middle(&mut looks), middle(&mut sounds))
}

fn main() {
    for (name, project) in [("The jam", jam as fn() -> Project), ("64 tracks", crowd)] {
        let (small, large) = ((900.0, 500.0), (1_600.0, 900.0));
        for (what, is_open, size) in [
            ("devices closed", false, large),
            ("devices open, no room", true, small),
            ("devices open", true, large),
        ] {
            let (look, sound) = cost(project(), is_open, size);
            println!("{name}, {what:21}: {look:4.0} us a look, {sound:5.0} us for 10 ms of sound");
        }
    }
}
