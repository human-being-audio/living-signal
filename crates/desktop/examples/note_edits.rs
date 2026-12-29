//! Wall time from a key press through the next headless piano roll frame.
//! `cargo run --release -p desktop --example note_edits`

#![expect(clippy::print_stdout, reason = "the example reports elapsed times")]

use std::time::Instant;

use desktop::{NoteLane, Window, app, jam};
use project::Note;
use rune::{Env, Key, KeyEvent, Mods};
use studio::{Buffer, Command, Gesture, Rehearsal, Studio, Venue};
use timing::Quarters;

fn measure(count: u32) {
    let mut song = jam();
    let clip = &mut song.clips[3];
    // Four notes on each sixteenth. One bar to 64 bars.
    clip.length = Quarters::new(i64::from(count), 16).expect("whole bars");
    clip.notes = (0..count)
        .map(|i| Note {
            at: Quarters::new(i64::from(i / 4), 4).expect("sixteenths"),
            key: [36, 39, 43, 46][i as usize % 4],
            length: Quarters::new(1, 8).expect("half a step"),
            ..Note::default()
        })
        .collect();
    let mut room = Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let mut window = Window::new(Studio::new(song, Box::new(room.clone())));
    window.act(Command::Perform(Gesture::LaunchScene(0)));
    window.show_notes(3, true);
    window.show_note_lane(NoteLane::Tuning);
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut screen = app(move || window).headless_runtime((1400.0, 900.0), env);
    screen.frame(0.0);
    let mut samples = Vec::new();
    for index in 0..24 {
        let up = index % 2 == 0;
        let key = if up { Key::Up } else { Key::Down };
        // 48 kHz at 60 Hz, in whole buffers.
        room.wait(if index % 8 == 7 { 1_024 } else { 768 });
        let begin = Instant::now();
        screen.key(KeyEvent {
            key,
            mods: Mods::CMD,
        });
        screen.frame(1.0 / 60.0);
        let total = begin.elapsed();
        if index >= 4 {
            samples.push(total);
        }
        let studio = &screen.state.studio;
        assert_eq!(studio.problem(), None);
        assert!(studio.is_playing());
        let expected = if up { 1_677_722 } else { 0 };
        let notes = &studio.project().clips[3].notes;
        assert_eq!(notes.len(), count as usize);
        assert!(notes.iter().all(|note| note.tuning.get() == expected));
    }
    samples.sort_unstable();
    let [a, b, worst] = [9, 10, 19].map(|at| samples[at].as_secs_f64() * 1_000.0);
    let median = f64::midpoint(a, b);
    println!("{count} notes, median {median:.2} ms, worst {worst:.2} ms");
}

fn main() {
    for n in [64, 512, 2048, 4096] {
        measure(n);
    }
}
