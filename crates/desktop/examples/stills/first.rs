//! Real edits in a quiet rehearsal. No preset music in New.

use super::{
    Command, Edit, Gesture, Note, Quarters, Rehearsal, Studio, Velocity, Window, jam, listen,
};

/// For a hands-on review, the scopes, playhead and Stop need an advancing
/// rehearsal. Discard its output here. No real audio device is involved.
pub(super) fn review() {
    let room = Rehearsal::default();
    let stage = room.clone();
    let mut last = None;
    let mut due = 0_u128;
    desktop::app(move || Window::new(Studio::new(project::Project::default(), Box::new(stage))))
        .on_frame_encoded(move |frame| {
            if !room.is_on() {
                last = None;
                due = 0;
                return;
            }
            // Keep the remainder. wait renders only whole blocks, and
            // their size can change. Never catch up a long hidden window.
            let now = frame.at();
            let Some(then) = last.replace(now) else {
                return;
            };
            let nanos = now
                .saturating_duration_since(then)
                .as_nanos()
                .min(100_000_000);
            due += nanos * u128::from(Rehearsal::SAMPLE_RATE);
            room.wait(usize::try_from(due / 1_000_000_000).unwrap_or_default());
            due -= room.heard().len() as u128 * 1_000_000_000;
        })
        .run();
}

pub(super) fn still(name: &str) -> Window {
    let room = Rehearsal::default();
    let mut window = Window::new(Studio::new(jam(), Box::new(room.clone())));
    window.act(Command::New);
    if name == "first-arrangement" {
        window.show_arrangement();
    }
    if name.starts_with("first-manual") {
        window.edit();
        for edit in [
            Edit::AddTrack,
            Edit::AddScene,
            Edit::NewClip { track: 0, row: 0 },
        ] {
            window.act(Command::Edit(edit));
        }
        window.show_notes(0, false);
    } else {
        window.first_clip();
    }
    if name == "first-clip" || name == "first-manual" {
        return window;
    }
    let step = |n| Quarters::new(n, 4).expect("sixteenths");
    let positions = [
        (0, 3, 57, 98),
        (3, 1, 60, 73),
        (4, 2, 64, 94),
        (6, 1, 62, 56),
        (8, 3, 57, 102),
        (11, 1, 55, 70),
        (12, 1, 60, 86),
        (14, 2, 59, 94),
    ];
    let add = positions
        .into_iter()
        .take(if name == "first-note" {
            1
        } else {
            positions.len()
        })
        .map(|(at, length, key, attack)| Note {
            at: step(at),
            length: step(length),
            key,
            velocity: Velocity::from_7_bits(attack),
            ..Note::default()
        })
        .collect();
    window.act(Command::Edit(Edit::Notes {
        clip: 0,
        remove: vec![],
        add,
    }));
    if name == "first-play" {
        window.act(Command::Perform(Gesture::LaunchScene(0)));
        listen(&mut window, &room, 91);
    } else if matches!(name, "first-note" | "first-notes" | "first-manual-notes") {
        window.show_notes(0, true);
    }
    window
}
