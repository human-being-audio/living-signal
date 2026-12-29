//! One clip editor in both views, regardless of how the song began.

use super::{Desk, Key, Mods, jam};

const ROLL: &str = "Notes of Clip 1";
const EXPAND: &str = "Expand piano roll";
const DOCK: &str = "Dock piano roll";

fn toggle(d: &mut Desk) {
    d.key(
        Key::Command('e'),
        Mods {
            cmd: true,
            alt: true,
            ..Mods::NONE
        },
    );
}

fn check_fit(d: &Desk, clip: &str) {
    let [x, _, width, _] = d.get(&format!("Notes of {clip}")).bounds;
    let [start, _, bar, _] = d.get(&format!("Note grid of {clip}")).bounds;
    assert!(d.get("Fit clip").checked);
    assert!(
        (start - x - 44.).abs() < 0.5,
        "keyboard at {start}, left {x}"
    );
    assert!((bar - width + 45.).abs() < 0.5, "{bar} on {width} points");
}

#[test]
fn reopening_a_bar_keeps_the_keyboard_and_fits_the_same_phrase() {
    let mut d = Desk::with(jam(), (1100., 640.));
    d.key(Key::Command('n'), Mods::CMD);
    d.click("New clip");
    d.key(Key::Enter, Mods::NONE);
    let note = "C3 at 1, 1/4 beat";
    let song = d.screen.state.studio.project().clone();
    let size = d.get(ROLL).bounds;
    check_fit(&d, "Clip 1");
    d.click("Close notes");
    d.press("Select Track 1, Clip 1", 30., 2);
    check_fit(&d, "Clip 1");
    assert!(d.get(ROLL).bounds[3] < size[3]);
    d.click(note);
    d.click("Show Chance");
    d.click(EXPAND);
    assert_eq!(d.get(ROLL).bounds, size);
    check_fit(&d, "Clip 1");
    assert!(d.get(note).selected);
    d.get(&format!("Chance of {note}"));
    d.click(DOCK);
    d.get("Select Track 1, Clip 1");
    assert!(d.get(note).selected);
    assert_eq!(d.screen.state.studio.project(), &song);
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn expanding_a_later_slot_uses_its_own_launch_button() {
    let mut d = Desk::with(jam(), (1280., 760.));
    d.press("Select Bass, Stabs", 32., 2);
    d.click(EXPAND);
    d.get("Bass, Stabs");
    assert!(d.find("Drums, Rolling").is_none());
    assert!(!d.screen.state.studio.is_playing());
    d.click("Bass, Stabs");
    d.wait(12000);
    assert!(d.screen.state.studio.is_playing());
    d.click("Close notes");
    assert!(d.get("Select Bass, Stabs").focused);
    assert!(d.screen.state.studio.undo_step().is_none());
}

#[test]
fn the_shortcut_never_splits_the_placement_and_keeps_the_note_selection() {
    let mut d = Desk::arrangement();
    let placed = "Drums, Two step at 1, 4 bars";
    d.click(placed);
    d.key(Key::Enter, Mods::NONE);
    let initial = d.screen.state.studio.project().clone();
    toggle(&mut d);
    d.get(DOCK);
    assert!(d.find("Arrangement grid").is_none());
    assert!(d.find("Drums, Two step").is_none());
    let notes = d.notes();
    assert_eq!(notes.len(), 2);
    d.key(Key::Command('a'), Mods::CMD);
    toggle(&mut d);
    d.get(EXPAND);
    d.get(placed);
    assert!(notes.iter().all(|n| d.get(n).selected));
    assert_eq!(d.screen.state.studio.project(), &initial);
    assert!(d.screen.state.studio.undo_step().is_none());
    d.key(Key::Escape, Mods::NONE);
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get(placed).focused);
}

fn check_visible(d: &Desk, clip: &str, names: &[&str]) {
    let [_, top, _, height] = d.get(&format!("Notes of {clip}")).bounds;
    for &name in names {
        let [_, y, _, h] = d.get(name).bounds;
        assert!(
            y >= top + 24. && y + h <= top + height - 56.,
            "{name} at {y} with height {h} between {} and {}",
            top + 24.,
            top + height - 56.
        );
    }
}

#[test]
fn docking_keeps_the_entire_selected_phrase_when_it_fits() {
    let mut song = jam();
    for (note, key) in song.clips[3].notes.iter_mut().zip([57, 64, 55]) {
        note.key = key;
    }
    let mut d = Desk::with(song, (1100., 640.));
    d.press("Select Bass, Reese", 32., 2);
    d.click(EXPAND);
    d.key(Key::Command('a'), Mods::CMD);
    let notes = d.notes();
    assert_eq!(notes.len(), 3);
    for action in [DOCK, EXPAND, DOCK] {
        d.click(action);
        d.screen.frame(0.);
        let names: Vec<_> = notes.iter().map(String::as_str).collect();
        check_visible(&d, "Reese", &names);
        assert!(notes.iter().all(|name| d.get(name).selected));
    }
}

#[test]
fn a_second_open_in_the_same_space_reframes_the_new_pitch_and_length() {
    let mut song = jam();
    song.clips[3].notes[0].key = 77;
    song.clips[3].notes[1].key = 79;
    song.clips[3].notes[2].key = 81;
    song.clips[3].length = timing::Quarters::whole(8);
    let mut d = Desk::with(song, (1100., 640.));
    d.press("Select Drums, Fours", 32., 2);
    d.click("Zoom in on clip");
    d.press("Select Bass, Reese", 32., 2);
    check_fit(&d, "Reese");
    check_visible(
        &d,
        "Reese",
        &["F4 at 1, 3/4 beat", "A4 at 1.2.3, 5/2 beats"],
    );
    assert!(d.get("Notes of Reese").focused);
    d.key(Key::Command('a'), Mods::CMD);
    assert!(d.notes().iter().all(|n| d.get(n).selected));
    assert!(d.screen.state.studio.undo_step().is_none());
}

/// A player's pass from an empty song to revisiting one late hit.
#[test]
fn write_extend_soften_and_return_to_the_ending() {
    use timing::Quarters;
    let mut d = Desk::with(jam(), (1280., 760.));
    d.key(Key::Command('n'), Mods::CMD);
    d.click("New clip");
    d.key(Key::Enter, Mods::NONE);
    let first = "C3 at 1, 1/4 beat";
    let [x, y, width, height] = d.get(first).bounds;
    for step in [4., 8., 12.] {
        d.pull((x + width * (step + 0.35), y + height / 2.), (0., 0.));
    }
    assert_eq!(d.notes().len(), 4);
    d.key(Key::Command('a'), Mods::CMD);
    d.key(Key::Command('d'), Mods::CMD);
    let notes = d.notes();
    assert_eq!(notes.len(), 8);
    let song = d.screen.state.studio.project();
    assert_eq!(song.clips[0].length, Quarters::whole(8));
    for (beat, n) in notes.iter().enumerate() {
        assert_eq!(d.get(n).selected, beat >= 4);
    }
    check_fit(&d, "Clip 1");
    d.key(Key::Escape, Mods::NONE);
    d.click(&notes[5]);
    d.hold(Mods::SHIFT);
    d.click(&notes[7]);
    d.hold(Mods::NONE);
    d.press("Velocity", 40., 1);
    d.letters("40");
    d.key(Key::Enter, Mods::NONE);
    let mut soft: Vec<_> = d.screen.state.studio.project().clips[0]
        .notes
        .iter()
        .filter(|n| n.velocity.get() == 26_214)
        .map(|n| n.at)
        .collect();
    soft.sort();
    assert_eq!(soft, [Quarters::whole(5), Quarters::whole(7)]);
    d.click(DOCK);
    d.key(Key::Escape, Mods::NONE);
    d.set_note_scale(8.);
    d.hold(Mods::ALT);
    d.pull(d.spot(&notes[7], 5.), (11., 0.));
    d.hold(Mods::NONE);
    let late = Quarters::new(57, 8).unwrap();
    let before = d.screen.state.studio.project().clone();
    assert!(
        before.clips[0]
            .notes
            .iter()
            .any(|n| n.at == late && n.key == 60)
    );
    toggle(&mut d);
    assert!(!d.get("Fit clip").checked);
    assert_eq!(d.get("Note cursor").bounds[2], 704.);
    d.click("Close notes");
    d.press("Select Track 1, Clip 1", 30., 2);
    check_fit(&d, "Clip 1");
    d.click(EXPAND);
    let last = d.notes().pop().unwrap();
    d.click(&last);
    d.key(Key::Up, Mods::NONE);
    let changed = &d.screen.state.studio.project().clips[0].notes;
    assert_eq!(changed.iter().filter(|n| n.key != 60).count(), 1);
    assert!(
        changed
            .iter()
            .any(|n| n.at == late && n.key == 61 && n.velocity.get() == 26_214)
    );
    d.key(Key::Command('z'), Mods::CMD);
    assert_eq!(d.screen.state.studio.project(), &before);
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn both_sources_fit_and_their_controls_stay_in_reach_in_a_short_window() {
    let mut d = Desk::with(jam(), (1064., 320.));
    d.click("Show Arrangement");
    d.key(Key::Command('a'), Mods::CMD);
    d.key(Key::Enter, Mods::NONE);
    d.key(Key::Command('a'), Mods::CMD);
    let selection = d.get("Active clip").value;
    assert!(!selection.ends_with(", 0 notes selected"));
    let before = d.screen.state.studio.project().clone();
    for layout in [EXPAND, DOCK] {
        d.get(layout);
        check_fit(&d, "Two step");
        assert_eq!(d.get("Active clip").value, selection);
        let [lane, _, _, _] = d.get("Show Velocity").bounds;
        for name in ["Clip grid", "Choose a sound for Two step"] {
            let [x, _, w, _] = d.get(name).bounds;
            assert!(
                x >= 0. && x + w <= lane,
                "{layout} {name} ends at {}, lane starts at {lane}",
                x + w
            );
        }
        toggle(&mut d);
    }
    d.click("Active clip");
    d.key(Key::Down, Mods::NONE);
    d.key(Key::Enter, Mods::NONE);
    let other = d.get("Active clip").value;
    assert!(other.starts_with("Clip time, 2 of 2, Bass · Long, "));
    toggle(&mut d);
    check_fit(&d, "Long");
    assert_eq!(d.get("Active clip").value, other);
    assert_eq!(d.screen.state.studio.project(), &before);
}
