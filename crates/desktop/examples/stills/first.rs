//! Real edits in a quiet rehearsal. No preset music in New.

use super::{
    Command, Edit, Gesture, Note, Quarters, Rehearsal, Studio, Velocity, Window, jam, listen,
};

/// For a hands-on review, the scopes, playhead and Stop need an advancing
/// rehearsal. Discard its output here. No real audio device is involved.
pub(super) fn review() {
    let room = Rehearsal::default();
    let window = Window::new(Studio::new(
        project::Project::default(),
        Box::new(room.clone()),
    ));
    rehearse(desktop::app(move || window), vec![room], || 0);
}

pub(super) fn rehearse(
    app: rune::App<Window>,
    rooms: Vec<Rehearsal>,
    selected: impl Fn() -> usize + 'static,
) {
    let mut last = None;
    let mut active = selected();
    let mut due = 0_u128;
    // A movie can take much less or much more wall time than its duration.
    // Rune reports a frame per virtual tick but stamps it in real time.
    let movie = std::env::args_os().any(|a| a == "--frames" || a == "--video" || a == "--strip");
    let mut count = 0_u32;
    app.on_frame_encoded(move |frame| {
        let at = selected();
        let room = &rooms[at];
        let now = frame.at();
        let previous = last.replace(now);
        if at != active || !room.is_on() {
            active = at;
            last = None;
            count = 0;
            due = 0;
            return;
        }
        // Keep the remainder. wait renders only whole blocks, and
        // their size can change. Never catch up a long hidden window.
        let nanos = if movie && let Some(rate) = frame.refresh_hz() {
            // Round absolute instants, not the length of every frame.
            let time = |n: u32| {
                std::time::Duration::try_from_secs_f64(f64::from(n) / rate)
                    .unwrap_or_default()
                    .as_nanos()
            };
            let before = time(count);
            count = count.saturating_add(1);
            time(count).saturating_sub(before)
        } else {
            now.saturating_duration_since(previous.unwrap_or(now))
                .as_nanos()
        };
        due += nanos.min(100_000_000) * u128::from(Rehearsal::SAMPLE_RATE);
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
    phrase(&mut window, name == "first-note");
    if name == "first-play" {
        window.act(Command::Perform(Gesture::LaunchScene(0)));
        listen(&mut window, &room, 91);
    } else if matches!(name, "first-note" | "first-notes" | "first-manual-notes") {
        window.show_notes(0, true);
    }
    window
}

pub(super) fn phrase(window: &mut Window, single: bool) {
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
        .take(if single { 1 } else { positions.len() })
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
}
