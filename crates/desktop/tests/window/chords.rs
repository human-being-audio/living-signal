//! Chords across source clips in the same piano roll.

mod expression;
mod pages;

use project::{Note, Project};
use rune::{Key, Mods, a11y::Action};
use timing::Quarters;
use touch::Velocity;

use crate::Desk;

const UP: &str = "Drums · Two step, C3 at 1, 1/2 beat";
const LOW: &str = "Bass · Long, D3 at 1, 1/2 beat";
const UNISON: &str = "Bass · Long, C3 at 1, 1/2 beat";

/// A half beat on two tracks one bar apart. The clips have different lengths.
fn pair(unison: bool) -> Project {
    let mut song = desktop::jam();
    for (i, key, bits) in [(0, 60, 16_384), (1, if unison { 60 } else { 62 }, 49_151)] {
        song.clips[i].notes = vec![Note {
            key,
            at: Quarters::ZERO,
            length: Quarters::new(1, 2).expect("half a beat"),
            velocity: Velocity::new(bits),
            ..Note::default()
        }];
        song.tracks[i].placements[0].at = Quarters::whole(if i == 0 { 0 } else { 4 });
    }
    song
}

fn roll(song: Project) -> Desk {
    let mut desk = Desk::with(song, (1100.0, 680.0));
    desk.click("Show Arrangement");
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Enter, Mods::NONE);
    desk.get("Active clip");
    desk
}

fn select_both(desk: &mut Desk) {
    desk.click(UP);
    desk.hold(Mods::SHIFT);
    desk.click(LOW);
    desk.hold(Mods::NONE);
    assert!(desk.get(UP).selected && desk.get(LOW).selected);
}

fn both(desk: &Desk, keys: [u8; 2], at: Quarters, length: Quarters) {
    let song = desk.screen.state.studio.project();
    for (i, key) in keys.into_iter().enumerate() {
        let notes = &song.clips[i].notes;
        assert_eq!(notes.len(), 1);
        let note = &notes[0];
        assert_eq!((note.key, note.at, note.length), (key, at, length));
    }
}

#[test]
fn moving_across_tracks_while_playing_has_one_undo_and_preserves_selection() {
    let mut desk = roll(pair(false));
    let before = desk.screen.state.studio.project().clone();
    assert_eq!(desk.get(UP).bounds[0], desk.get(LOW).bounds[0]);
    desk.click("Play");
    desk.wait(4096);
    select_both(&mut desk);
    desk.key(Key::Right, Mods::NONE);
    desk.wait(4096);
    both(
        &desk,
        [60, 62],
        Quarters::new(1, 4).unwrap(),
        Quarters::new(1, 2).unwrap(),
    );
    assert_eq!(desk.screen.state.studio.project().tracks, before.tracks);
    assert!(desk.screen.state.studio.is_playing());
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert!(desk.get(UP).selected && desk.get(LOW).selected);
    desk.key(Key::Up, Mods::NONE);
    both(
        &desk,
        [61, 63],
        Quarters::ZERO,
        Quarters::new(1, 2).unwrap(),
    );
    assert!(desk.screen.state.studio.redo_step().is_none());
}

#[test]
fn pulling_two_notes_shows_a_preview_then_makes_one_edit() {
    let mut desk = roll(pair(false));
    select_both(&mut desk);
    desk.set_note_scale(8.);
    let semitone = desk.get(UP).bounds[3];
    let (x, y) = desk.spot(UP, 6.0);
    let before = desk.screen.state.studio.project().clone();
    desk.screen.pointer_down(x, y);
    desk.screen.pointer_move(x + 44.0, y + semitone);
    desk.screen.frame(0.0);
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert!(desk.get("Drums · Two step, B2 at 1.1.3, 1/2 beat").selected);
    assert!(desk.get("Bass · Long, C#3 at 1.1.3, 1/2 beat").selected);
    desk.screen.pointer_up(x + 44.0, y + semitone);
    desk.screen.frame(0.0);
    let half = Quarters::new(1, 2).unwrap();
    both(&desk, [59, 61], half, half);
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn the_same_pitch_on_two_instruments_stays_separate_for_keys_and_a_reader() {
    let mut desk = roll(pair(true));
    assert_eq!(desk.get(UP).bounds, desk.get(UNISON).bounds);
    assert!(
        desk.screen
            .accessibility_action_by_role("option", UNISON, Action::Click, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    assert!(desk.get(UNISON).selected && !desk.get(UP).selected);
    desk.key(Key::Up, Mods::NONE);
    both(
        &desk,
        [60, 61],
        Quarters::ZERO,
        Quarters::new(1, 2).unwrap(),
    );
    desk.key(Key::Command('z'), Mods::CMD);
    assert!(desk.get(UNISON).selected && !desk.get(UP).selected);
    desk.key(Key::Command('a'), Mods::CMD);
    assert!(desk.get(UNISON).selected && desk.get(UP).selected);
    desk.key(Key::Delete, Mods::NONE);
    for clip in desk.screen.state.studio.project().clips.iter().take(2) {
        assert_eq!(clip.notes, []);
    }
    desk.key(Key::Command('z'), Mods::CMD);
    assert!(desk.get(UNISON).selected && desk.get(UP).selected);
}

#[test]
fn stretching_clamps_at_the_shorter_clip_and_a_typed_velocity_sets_both() {
    let mut song = pair(false);
    for clip in song.clips.iter_mut().take(2) {
        clip.notes[0].at = Quarters::new(13, 4).unwrap();
    }
    let mut desk = roll(song);
    desk.key(Key::Command('a'), Mods::CMD);
    assert_eq!(desk.get("Velocity").value, "25%–75%");
    desk.key(Key::Right, Mods::SHIFT);
    let before = desk.screen.state.studio.undo_step();
    desk.key(Key::Right, Mods::SHIFT);
    both(
        &desk,
        [60, 62],
        Quarters::new(13, 4).unwrap(),
        Quarters::new(3, 4).unwrap(),
    );
    assert_eq!(desk.screen.state.studio.undo_step(), before);
    desk.press("Velocity", 40.0, 1);
    desk.letters("40");
    desk.key(Key::Enter, Mods::NONE);
    for clip in desk.screen.state.studio.project().clips.iter().take(2) {
        assert_eq!(clip.notes[0].velocity, Velocity::new(26_214));
    }
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.get("Velocity").value, "25%–75%");
}

#[test]
fn duplicate_and_delete_work_on_the_whole_box_and_keep_the_originals() {
    let mut desk = roll(pair(false));
    let [x, y, w, h] = desk.get(UP).bounds;
    let top = desk.get(LOW).bounds[1];
    desk.hold(Mods::SHIFT);
    desk.screen.pointer_down(x + w + 6.0, y + h + 2.0);
    desk.screen.pointer_move(x + 3.0, top + 2.0);
    desk.screen.pointer_up(x + 3.0, top + 2.0);
    desk.hold(Mods::NONE);
    desk.screen.frame(0.0);
    assert!(desk.get(UP).selected && desk.get(LOW).selected);
    let original = desk.screen.state.studio.project().clone();
    desk.key(Key::Command('d'), Mods::CMD);
    let copied = desk.screen.state.studio.project().clone();
    for clip in copied.clips.iter().take(2) {
        assert_eq!(clip.notes.len(), 2);
        assert_eq!(clip.notes[1].at, Quarters::new(1, 2).unwrap());
    }
    desk.key(Key::Delete, Mods::NONE);
    assert_eq!(desk.screen.state.studio.project(), &original);
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &copied);
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &original);
    assert!(desk.get(UP).selected && desk.get(LOW).selected);
}

#[test]
fn a_chord_that_fits_opens_fully_in_sight() {
    let mut song = pair(false);
    song.clips[1].notes[0].key = 72;
    let desk = roll(song);
    let [_, top, _, _] = desk.get("Notes of Two step").bounds;
    let [_, pin, _, _] = desk.get(&format!("Velocity of {UP}")).bounds;
    for name in [UP, "Bass · Long, C4 at 1, 1/2 beat"] {
        let [_, y, _, height] = desk.get(name).bounds;
        assert!(
            (top..pin).contains(&y) && y + height <= pin,
            "{top} ≤ {y} + {height} ≤ {pin}"
        );
    }
}

#[test]
fn drawing_stays_in_the_active_clip_even_where_only_the_longer_one_can_play() {
    let mut desk = roll(pair(false));
    desk.set_note_scale(8.);
    let (x, y) = desk.spot(UP, 6.0);
    let put = |desk: &mut Desk| desk.pull((x + 88.0 * 5.0, y), (0.0, 0.0));
    let step = desk.screen.state.studio.undo_step();
    put(&mut desk);
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    desk.click("Active clip");
    desk.click("2 · Bass · Long");
    put(&mut desk);
    let song = desk.screen.state.studio.project();
    assert_eq!(song.clips[0].notes.len(), 1);
    assert_eq!(song.clips[1].notes.len(), 2);
    assert_eq!(song.clips[1].notes[1].at, Quarters::whole(5));
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.undo_step(), step);
}

#[test]
fn moving_a_velocity_pin_keeps_differences_between_instruments() {
    let mut desk = roll(pair(false));
    select_both(&mut desk);
    let pin = format!("Velocity of {UP}");
    let from = desk.spot(&pin, 4.0);
    desk.pull(from, (0.0, -5.0));
    assert_eq!(desk.get(&pin).value, "35%");
    assert_eq!(desk.get(&format!("Velocity of {LOW}")).value, "85%");
    assert_eq!(desk.get("Velocity").value, "35%–85%");
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.get("Velocity").value, "25%–75%");
    assert!(desk.get(UP).selected && desk.get(LOW).selected);
}

#[test]
fn a_sheet_that_fills_the_window_has_no_hidden_controls_behind_it() {
    let mut desk = Desk::with(pair(false), (840.0, 320.0));
    desk.click("Show Arrangement");
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Enter, Mods::NONE);
    desk.get("Active clip");
    assert!(desk.find("Arrangement grid").is_none());
    assert!(desk.find("Clip actions").is_none());
    desk.click("Close notes");
    desk.get("Arrangement grid");
}

#[test]
fn return_gives_the_keys_to_a_single_clip_too() {
    let mut desk = Desk::arrangement();
    desk.click("Drums, Two step at 1, 4 bars");
    desk.key(Key::Enter, Mods::NONE);
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Delete, Mods::NONE);
    let song = desk.screen.state.studio.project();
    assert_eq!(song.tracks[0].placements.len(), 1);
    assert_eq!(song.tracks[1].placements.len(), 1);
    assert_eq!(song.clips[0].notes, []);
    assert_eq!(song.clips[1].notes.len(), 3);
}
