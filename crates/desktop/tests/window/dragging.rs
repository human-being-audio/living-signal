//! Real presses through Rune. Nothing touches the song until release.
use super::{Desk, Key, Mods, jam};
use project::{Edit, Slot};
use studio::Command;

const SOURCE: &str = "Select Drums, Rolling";
const EMPTY: &str = "Empty slot on Drums in Break";

fn centre(d: &Desk, name: &str) -> (f32, f32) {
    let [x, y, width, height] = d.get(name).bounds;
    (x + width / 2., y + height / 2.)
}

fn carry(d: &mut Desk, from: (f32, f32), to: (f32, f32)) {
    d.screen.pointer_down(from.0, from.1);
    d.screen
        .pointer_move(f32::midpoint(from.0, to.0), f32::midpoint(from.1, to.1));
    d.screen.frame(0.);
    d.screen.pointer_move(to.0, to.1);
    d.screen.frame(0.);
}

fn release(d: &mut Desk, to: (f32, f32)) {
    d.screen.pointer_up(to.0, to.1);
    d.screen.frame(0.);
}

#[test]
fn a_clip_moves_on_release_and_undo_restores_both_slots() {
    let mut d = Desk::with(jam(), (1100., 640.));
    let original = d.screen.state.studio.project().clone();
    let from = centre(&d, SOURCE);
    let to = centre(&d, EMPTY);
    carry(&mut d, from, to);
    assert_eq!(d.screen.state.studio.project(), &original);
    release(&mut d, to);
    let studio = &d.screen.state.studio;
    assert_eq!(studio.slot(0, 0), Slot::Empty);
    assert_eq!(studio.slot(0, 2), Slot::Clip(2));
    assert!(!studio.is_playing());
    assert!(d.get(SOURCE).checked);
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &original);
    d.click("Redo");
    assert_eq!(d.screen.state.studio.slot(0, 2), Slot::Clip(2));
}

#[test]
fn escape_an_occupied_target_and_an_intervening_edit_all_cancel_the_move() {
    let mut d = Desk::with(jam(), (1100., 640.));
    let original = d.screen.state.studio.project().clone();
    let from = centre(&d, SOURCE);
    let to = centre(&d, EMPTY);
    carry(&mut d, from, to);
    d.key(Key::Escape, Mods::NONE);
    release(&mut d, to);
    assert_eq!(d.screen.state.studio.project(), &original);
    let occupied = centre(&d, "Select Bass, Stabs");
    carry(&mut d, from, occupied);
    release(&mut d, occupied);
    assert_eq!(d.screen.state.studio.project(), &original);
    assert!(!d.screen.state.studio.is_playing());
    carry(&mut d, from, to);
    d.screen.state.act(Command::Edit(Edit::AddTrack));
    d.screen.frame(0.);
    release(&mut d, to);
    assert_eq!(d.screen.state.studio.slot(0, 0), Slot::Clip(2));
    assert_eq!(d.screen.state.studio.slot(0, 2), Slot::Empty);
}

#[test]
fn an_empty_slot_can_receive_a_selection_without_dragging() {
    let mut d = Desk::with(jam(), (1100., 640.));
    d.click(SOURCE);
    let (x, y) = centre(&d, EMPTY);
    d.screen.secondary_down(x, y);
    d.screen.secondary_up(x, y);
    d.screen.frame(0.);
    d.click("Move selected clip here");
    assert_eq!(d.screen.state.studio.slot(0, 0), Slot::Empty);
    assert_eq!(d.screen.state.studio.slot(0, 2), Slot::Clip(2));
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn drag_an_effect_past_a_neighbour_without_changing_any_settings() {
    let mut d = Desk::with(jam(), (1250., 740.));
    d.click("Devices of Mix");
    d.click("New device");
    d.click("Drive");
    let before = d.screen.state.studio.project().clone();
    let [x, y, _, _] = d.get("Drive 2").bounds;
    let [left, top, _, h] = d.get("Soft clipper 1").bounds;
    let to = (left + 16., top + h / 2.);
    carry(&mut d, (x + 24., y + 16.), to);
    assert_eq!(d.get("Devices of Mix").value, "Soft clipper, Drive");
    release(&mut d, to);
    assert_eq!(d.get("Devices of Mix").value, "Drive, Soft clipper");
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn an_effect_can_cross_two_neighbours_and_never_cross_the_instrument() {
    let mut d = Desk::with(jam(), (1400., 740.));
    d.click("Devices of Mix");
    for effect in ["Drive", "Echo"] {
        d.click("New device");
        d.click(effect);
    }
    let [x, y, _, _] = d.get("Soft clipper 1").bounds;
    let [left, top, width, h] = d.get("Echo 3").bounds;
    let to = (left + width - 14., top + h / 2.);
    carry(&mut d, (x + 24., y + 16.), to);
    release(&mut d, to);
    assert_eq!(d.get("Devices of Mix").value, "Drive, Echo, Soft clipper");
    d.click("Devices of Bass");
    let before = d.screen.state.studio.project().clone();
    let [x, y, _, _] = d.get("Drive 2").bounds;
    let [left, top, _, h] = d.get("Bass 1").bounds;
    let to = (left + 15., top + h / 2.);
    carry(&mut d, (x + 24., y + 16.), to);
    release(&mut d, to);
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn opening_a_copy_cannot_carry_over_the_source_for_a_move() {
    let folder = super::sounds::Folder::new("slot-selection");
    let path = folder.0.join("Copy.song");
    let song = jam();
    project::save(&path, &song).unwrap();
    let mut d = Desk::with(song, (1100., 640.));
    d.click(SOURCE);
    assert!(d.get(SOURCE).checked);
    d.screen.state.act(Command::Open(path.clone()));
    d.screen.frame(0.);
    assert_eq!(d.screen.state.studio.path(), Some(path.as_path()));
    assert!(!d.get(SOURCE).checked);
    let (x, y) = centre(&d, EMPTY);
    d.screen.secondary_down(x, y);
    d.screen.secondary_up(x, y);
    d.screen.frame(0.);
    assert!(d.find("New clip").is_some());
    assert!(d.find("Move selected clip here").is_none());
}

#[test]
fn a_docked_roll_follows_the_dragged_cell_through_undo_even_when_linked() {
    let mut song = jam();
    song.scenes[1].slots[0] = Slot::Clip(2);
    let mut d = Desk::with(song, (1280., 760.));
    let first = "Select Drums, Rolling in Drop";
    d.press(first, 30., 2);
    d.get("Notes of Rolling");
    d.click("Show Chance");
    let from = centre(&d, first);
    let to = centre(&d, EMPTY);
    carry(&mut d, from, to);
    release(&mut d, to);
    assert_eq!(d.screen.state.studio.slot(0, 2), Slot::Clip(2));
    for (action, row) in [(None, 2), (Some("Undo"), 0), (Some("Redo"), 2)] {
        if let Some(name) = action {
            d.click(name);
        }
        assert_eq!(d.screen.state.studio.slot(0, row), Slot::Clip(2));
        d.get("Notes of Rolling");
        assert!(d.get("Show Chance").checked);
    }
    d.click("Expand piano roll");
    d.click("Close notes");
    assert!(d.get("Select Drums, Rolling in Break").focused);
    assert!(!d.screen.state.studio.is_playing());
}
