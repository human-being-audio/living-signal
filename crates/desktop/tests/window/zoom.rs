//! A pinch changes the scale around the beat the musician points at.
//! It never changes the song or the pitch under the pointer.

use rune::{GesturePhase, Key, MagnifyEvent, Mods};
use timing::Quarters;

use crate::Desk;

const BASS: &str = "Bass, Long at 5, 4 bars";

pub(super) fn pinch(desk: &mut Desk, around: (f32, f32), factor: f32) {
    use GesturePhase::{Began, Ended, Moved};
    for (phase, delta) in [(Began, 0.0), (Moved, factor - 1.0), (Ended, 0.0)] {
        desk.screen
            .magnify_event(MagnifyEvent::new(delta).at(around.0, around.1).phase(phase));
        desk.screen.frame(0.0);
    }
}

impl Desk {
    /// At 88 points a quarter, an eighth of a beat is exactly eleven
    /// points. Set that scale with a real pinch for precision gestures.
    pub(super) fn set_note_scale(&mut self, quarters: f32) {
        let cursor = "Note cursor";
        let [left, top, width, height] = self.get(cursor).bounds;
        assert!(self.get("Fit clip").checked);
        let wanted = quarters * 88.;
        pinch(self, (left, top + height / 2.), wanted / width);
        close(self.get(cursor).bounds[2], wanted);
        close(self.get(cursor).bounds[0], left);
    }
}

fn close(a: f32, b: f32) {
    assert!((a - b).abs() < 0.1, "expected {b} points, got {a}");
}

#[test]
fn the_time_under_the_pointer_stays_put_across_repeated_pinches() {
    let mut desk = Desk::arrangement();
    desk.click(BASS);
    let spot = desk.spot(BASS, 24.0);
    pinch(&mut desk, spot, 2.0);
    let [x, _, width, _] = desk.get(BASS).bounds;
    close(width, 256.0);
    close(x + 48.0, spot.0);
    pinch(&mut desk, spot, 1.25);
    let [x, _, width, _] = desk.get(BASS).bounds;
    close(width, 320.0);
    close(x + 60.0, spot.0);
    pinch(&mut desk, spot, 0.4);
    let [x, _, width, _] = desk.get(BASS).bounds;
    close(width, 128.0);
    close(x + 24.0, spot.0);
    assert!(desk.get(BASS).selected);
    assert!(desk.screen.state.studio.undo_step().is_none());
}

#[test]
fn the_wheel_can_zoom_during_playback_and_keep_an_explicit_triplet_grid() {
    let mut desk = Desk::arrangement();
    desk.click("Arrangement grid");
    desk.click("1/8 triplet");
    desk.click("Play");
    desk.wait(4096);
    let (x, y) = desk.spot(BASS, 24.0);
    let event = MagnifyEvent::new(0.2)
        .at(x, y)
        .wheel(true)
        .phase(GesturePhase::Began);
    desk.screen.magnify_event(event);
    desk.screen.frame(0.0);
    close(desk.get(BASS).bounds[2], 153.6);
    close(desk.spot(BASS, 28.8).0, x);
    desk.pull(desk.spot(BASS, 12.0), (6.7, 0.0));
    desk.wait(4096);
    let placed = desk.screen.state.studio.project().tracks[1].placements[0];
    assert_eq!(placed.at, Quarters::new(50, 3).unwrap());
    assert!(desk.screen.state.studio.now().is_some());
}

#[test]
fn the_sheet_zooms_around_its_own_origin_and_the_pins_follow() {
    let mut desk = Desk::arrangement();
    desk.click(BASS);
    desk.key(Key::Enter, Mods::NONE);
    desk.set_note_scale(8.);
    let note = "G#0 at 1.2.3, 2 beats";
    let pin = format!("Velocity of {note}");
    let spot = desk.spot(note, 0.0);
    pinch(&mut desk, spot, 3.0);
    let [x, y, width, _] = desk.get(note).bounds;
    close(width, 528.0);
    close(x, spot.0);
    close(desk.spot(note, 0.0).1, spot.1);
    close(desk.get(&pin).bounds[0], x);
    close(desk.get(BASS).bounds[2], 128.0);
    desk.pull((x + 20.0, y + 6.0), (66.0, 0.0));
    let moved = desk.screen.state.studio.project().clips[1]
        .notes
        .iter()
        .find(|n| n.key == 32)
        .unwrap();
    assert_eq!(moved.at, Quarters::new(7, 4).unwrap());
}

#[test]
fn the_zoom_buttons_keep_the_selected_start_in_view() {
    let mut desk = Desk::arrangement();
    desk.click(BASS);
    let spot = desk.spot(BASS, 0.0);
    desk.click("Show fewer bars");
    close(desk.get(BASS).bounds[2], 256.0);
    close(desk.get(BASS).bounds[0], spot.0);
    desk.click(BASS);
    desk.key(Key::Enter, Mods::NONE);
    desk.set_note_scale(8.);
    let note = "G#0 at 1.2.3, 2 beats";
    desk.click(note);
    let note_x = desk.get(note).bounds[0];
    desk.click("Zoom in on clip");
    close(desk.get(note).bounds[0], note_x);
    close(desk.get(note).bounds[2], 352.0);
    desk.click("Zoom out of clip");
    close(desk.get(note).bounds[2], 176.0);
    close(desk.get(BASS).bounds[0], spot.0);
    assert!(desk.screen.state.studio.undo_step().is_none());
}

#[test]
fn the_vertical_scroll_and_a_box_survive_horizontal_zoom() {
    let mut desk = Desk::arrangement();
    desk.click(BASS);
    desk.key(Key::Enter, Mods::NONE);
    desk.set_note_scale(8.);
    let note = "G#0 at 1.2.3, 2 beats";
    let before = desk.screen.scroll_offset_f64("notes").unwrap().1;
    let (x, y) = desk.spot(note, 12.0);
    pinch(&mut desk, (x, y), 2.0);
    assert_eq!(desk.screen.scroll_offset_f64("notes").unwrap().1, before);
    desk.hold(Mods::SHIFT);
    desk.pull((x + 120.0, y + 20.0), (90.0, -35.0));
    desk.hold(Mods::NONE);
    assert!(desk.get(note).selected);
    desk.key(Key::Up, Mods::NONE);
    assert!(desk.get("A0 at 1.2.3, 2 beats").selected);
    desk.key(Key::Command('z'), Mods::CMD);
    assert!(desk.get(note).selected);
}
