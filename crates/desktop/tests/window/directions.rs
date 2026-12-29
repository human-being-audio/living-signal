//! A review has to compare the same edit, even during a performance.

use super::{Desk, Env, Key, Mods, Project, Rehearsal, Studio, Window, crowd, jam};

const CMD: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};
const ROLL: &str = "Notes of Clip 1";
const LOOKS: [&str; 5] = ["Original", "Relay", "Folio", "Folio II", "Orbit"];

fn rehearsal(size: (f32, f32), index: usize) -> (Desk, impl Fn() -> usize) {
    let mut rooms = Vec::new();
    let mut pages = Vec::new();
    for name in ["New", "Clip", "Break", "Devices", "64 tracks", "Inputs"] {
        let room = Rehearsal::default();
        let song = match name {
            "New" | "Clip" => Project::default(),
            "64 tracks" => crowd(),
            _ => jam(),
        };
        let mut page = Window::new(Studio::new(song, Box::new(room.clone())));
        if name == "Clip" {
            page.first_clip();
        } else if name == "Devices" {
            page.show_devices(1);
        } else if name == "Inputs" {
            let choice = page.studio.choices().first().cloned();
            page.act(super::Command::Listen { track: 1, choice });
        }
        rooms.push(room);
        pages.push((name, page));
    }
    let (app, current) = desktop::compare(pages, index, "orbit", false);
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut screen = app.headless_runtime(size, env);
    screen.frame(0.);
    screen.frame(0.);
    (
        Desk {
            screen,
            room: rooms[index].clone(),
        },
        current,
    )
}

#[test]
fn the_ordinary_window_starts_in_orbit_without_rehearsal_controls() {
    let mut desk = Desk::with(jam(), (1100., 640.));
    assert_eq!(desk.get("Play").bounds[2..], [40., 40.]);
    assert!(desk.find("Silent rehearsal").is_none());
    assert!(desk.find("Original").is_none());
    desk.click("Play");
    desk.wait(24_000);
    assert_eq!(desk.get("Stop").bounds[2..], [40., 40.]);
    assert!(desk.screen.state.studio.is_playing());
    desk.click("Stop");
}

#[test]
fn a_different_drawing_keeps_the_keys_the_selection_and_one_undo() {
    let (mut desk, current) = rehearsal((1100., 676.), 0);
    desk.click("New clip");
    desk.click("Add note");
    let before = desk.get(ROLL);
    assert!(before.focused);
    for name in LOOKS {
        desk.key(Key::Command(']'), CMD);
        assert_eq!(current(), 0);
        assert!(desk.get(name).checked, "{name}");
        let roll = desk.get(ROLL);
        assert!(roll.focused, "{name}");
        assert_eq!(roll.value, before.value, "{name}");
        let inspector = desk.get("One bar longer");
        assert_eq!(
            roll.bounds[0] < inspector.bounds[0],
            matches!(name, "Folio" | "Folio II")
        );
        assert_eq!(desk.screen.state.studio.project().clips[0].notes.len(), 1);
    }
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project().clips[0].notes.len(), 0);
    desk.key(Key::Command('['), CMD);
    assert!(desk.get("Folio II").checked);
    assert!(desk.find("Contrast").is_some());
    desk.key(Key::Command('\\'), CMD);
    assert!(desk.find("Contrast").is_none());
    assert!(desk.get(ROLL).focused);
    assert!(desk.get(ROLL).bounds[3] > before.bounds[3]);
    desk.key(Key::Command('\\'), CMD);
    assert!(desk.get("Folio II").checked);
    assert!(desk.get(ROLL).focused);
}

#[test]
fn each_song_keeps_its_own_edits_and_the_same_lighting() {
    let (mut desk, selected) = rehearsal((1100., 676.), 1);
    desk.click("One semitone higher");
    desk.click("Add note");
    desk.click("Light");
    desk.click("Contrast");
    desk.click("Folio");
    desk.click("Devices");
    assert_eq!(selected(), 3);
    assert!(desk.get("Folio").checked);
    assert!(desk.get("Light").checked);
    assert!(desk.get("Contrast").checked);
    assert!(desk.find("New device").is_some());
    desk.click("New");
    assert_eq!(selected(), 0);
    assert!(desk.screen.state.studio.project().can_begin_clip());
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.find(ROLL).is_some());
    desk.click("Add note");
    desk.click("Clip");
    assert_eq!(selected(), 1);
    assert_eq!(desk.screen.state.studio.project().clips[0].notes[0].key, 61);
    desk.click("New");
    assert_eq!(desk.screen.state.studio.project().clips[0].notes[0].key, 60);
}

#[test]
fn comparing_a_playing_set_keeps_the_transport_running() {
    let (mut desk, _) = rehearsal((1100., 676.), 4);
    desk.click("Play");
    desk.wait(24_000);
    let at = desk.screen.state.studio.position();
    assert!(at > timing::Quarters::ZERO);
    for look in LOOKS {
        desk.click(look);
        assert!(desk.get(look).checked);
        assert!(desk.screen.state.studio.is_playing());
        assert_eq!(desk.screen.state.studio.position(), at);
    }
    desk.wait(9_600);
    assert!(desk.screen.state.studio.position() > at);
    desk.click("Stop");
    desk.wait(9_600);
    assert!(desk.find("Play").is_some());
}

#[test]
fn track_numbers_do_not_launch_the_clip_beneath_the_mixer() {
    let (mut desk, _) = rehearsal((1100., 676.), 4);
    desk.click("Folio II");
    desk.click("Launch Scene 2");
    desk.wait(96_000);
    let clip = "Sub 1, Stabs in Scene 2";
    assert_eq!(desk.get(clip).value, "playing");

    // Scene 13 lies directly behind the pinned number. A gap in hit
    // testing would launch Reese instead, even though Stop is clear.
    let [x, y, _, h] = desk.get("Stop Sub 1").bounds;
    let (x, y) = (x - 15., y + h / 2.);
    let [left, top, w, h] = desk.get("Sub 1, Reese in Scene 13").bounds;
    assert!((left..left + w).contains(&x) && (top..top + h).contains(&y));
    desk.screen.pointer_down(x, y);
    desk.screen.pointer_up(x, y);
    desk.screen.frame(0.0);
    desk.wait(96_000);
    assert_eq!(desk.get(clip).value, "playing");
    desk.click("Stop Sub 1");
    desk.wait(96_000);
    assert_ne!(desk.get(clip).value, "playing");
}

#[test]
fn the_same_fader_moves_the_same_distance_and_keeps_its_gain() {
    let (mut desk, _) = rehearsal((1100., 676.), 4);
    desk.click("Folio");
    let bass = "Sub 1 volume";
    let first = desk.get(bass);
    assert_eq!(first.value, "0.0 dB");
    desk.key(Key::Command(']'), CMD);
    assert!(desk.get("Folio II").checked);
    assert_eq!(desk.get(bass).bounds, first.bounds);
    let stop = desk.get("Stop Sub 1").bounds;
    assert!(stop[0] >= first.bounds[0] + 30.);
    assert!(stop[2] >= 24. && stop[3] >= 24.);
    let spot = desk.spot(bass, 21.);
    // The scale spans +6 to −60 dB between the two seven-point ends.
    desk.pull(spot, (0., (first.bounds[3] - 14.) * 12. / 66.));
    assert_eq!(desk.get(bass).value, "−12.0 dB");
    assert_eq!(desk.get("Kick 1 volume").value, "0.0 dB");
    desk.key(Key::Command('['), CMD);
    assert!(desk.get("Folio").checked);
    assert_eq!(desk.get(bass).value, "−12.0 dB");
    desk.click("Undo");
    assert_eq!(desk.get(bass).value, "0.0 dB");
}

#[test]
fn the_transport_and_choices_stay_in_reach() {
    for (w, h) in [(1064., 320.), (1100., 640.), (1680., 1050.)] {
        let (mut desk, _) = rehearsal((w, h), 1);
        for name in LOOKS {
            desk.click(name);
            assert!(desk.get(name).checked);
            let timer = desk
                .all()
                .into_iter()
                .find(|(name, item)| name == "Position" && item.role == "timer")
                .expect("transport position")
                .1;
            assert!(timer.bounds[1] >= 0. && timer.bounds[1] + timer.bounds[3] <= 50.);
            let mut edge = 0.;
            for label in [
                "Play",
                "Show Launcher",
                "Show Arrangement",
                "Capture",
                "Project",
            ] {
                let [x, y, width, height] = desk.get(label).bounds;
                assert!(
                    x >= edge && x + width <= w + 0.5 && y >= 0. && y + height <= 50.,
                    "{name} {w} {label} starts at {x}, {y}, measures {width} by {height}, preceding end {edge}"
                );
                edge = x + width;
            }
            for label in [
                "Play",
                "Capture",
                "New",
                "64 tracks",
                "Inputs",
                "Contrast",
                "Add note",
                "Close notes",
            ] {
                let [x, y, width, height] = desk.get(label).bounds;
                assert!(
                    x >= 0. && y >= 0. && x + width <= w + 0.5 && y + height <= h + 0.5,
                    "{name} {label} at {x}, {y} at {w} by {h}"
                );
                assert!(
                    width >= 24. && height >= 24.,
                    "{name} {label} {width}x{height}"
                );
            }
        }
    }
}

#[test]
fn return_to_the_same_place_on_the_roll_and_in_a_large_set() {
    let (mut desk, _) = rehearsal((1100., 676.), 1);
    desk.click("Add note");
    let note = "C3 at 1, 1/4 beat";
    let start = desk.get(note).bounds;
    assert!((180.0..500.0).contains(&start[1]), "{start:?}");
    desk.click("64 tracks");
    desk.screen
        .update(|_, tx| tx.scroll_to_instant("grid", 354., 48.));
    desk.screen.frame(0.);
    let track = "Keys play Reese 1";
    let moved = desk.get(track).bounds;
    assert!((250.0..500.0).contains(&moved[0]), "{moved:?}");
    desk.click("Clip");
    assert_eq!(desk.get(note).bounds, start);
    desk.click("64 tracks");
    assert_eq!(desk.get(track).bounds, moved);
}

#[test]
fn recording_and_the_whole_transport_fit_while_comparing_at_minimum_size() {
    let (mut desk, _) = rehearsal((1064., 320.), 5);
    for state in ["Listening", "Recording"] {
        if state == "Recording" {
            desk.click("Play");
            desk.wait(9_600);
        }
        super::until(&mut desk, |d| d.find(state).is_some());
        for name in LOOKS {
            desk.click(name);
            assert!(desk.get(name).checked);
            super::strip::fits(&desk, 1064., name);
            assert_eq!(desk.get(state).role, "status");
        }
    }
    desk.click("Stop");
    desk.wait(9_600);
    super::until(&mut desk, |d| d.find("Listening").is_some());
}
