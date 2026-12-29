//! The same gestures on notes and placements. The step belongs to the window.

use rune::{Key, Mods};
use timing::Quarters;

use crate::Desk;

const DRUMS: &str = "Drums, Two step at 1, 4 bars";
const BASS: &str = "Bass, Long at 5, 4 bars";
const CMD: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};
const SHIFT: Mods = Mods {
    shift: true,
    ..Mods::NONE
};
const REDO: Mods = Mods { shift: true, ..CMD };

fn both(desk: &mut Desk) {
    let (right, low) = desk.spot(BASS, 144.0);
    let (left, high) = desk.spot(DRUMS, 20.0);
    desk.pull((right, low), (left - right, high - low));
    assert!(desk.get(DRUMS).selected);
    assert!(desk.get(BASS).selected);
}

#[test]
fn a_box_selects_across_tracks_and_one_undo_restores_the_group() {
    let mut desk = Desk::arrangement();
    both(&mut desk);
    assert!(desk.screen.state.studio.undo_step().is_none());
    desk.key(Key::Right, Mods::NONE);
    let later = [
        "Drums, Two step at 1.2, 4 bars",
        "Bass, Long at 5.2, 4 bars",
    ];
    assert_eq!(desk.clips(), later);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.clips(), [DRUMS, BASS]);
    assert!(desk.get(DRUMS).selected && desk.get(BASS).selected);
    desk.key(Key::Command('z'), REDO);
    assert!(later.iter().all(|name| desk.get(name).selected));
}

#[test]
fn undo_and_redo_follow_the_copies_and_a_new_branch_forgets_them() {
    let mut desk = Desk::arrangement();
    desk.click(DRUMS);
    desk.hold(SHIFT);
    desk.click(BASS);
    desk.hold(Mods::NONE);
    desk.key(Key::Command('d'), CMD);
    let copies = ["Drums, Two step at 9, 4 bars", "Bass, Long at 13, 4 bars"];
    assert!(copies.iter().all(|name| desk.get(name).selected));
    desk.key(Key::Delete, Mods::NONE);
    assert_eq!(desk.clips(), [DRUMS, BASS]);
    desk.key(Key::Command('z'), CMD);
    assert!(copies.iter().all(|name| desk.get(name).selected));
    desk.key(Key::Command('z'), CMD);
    assert!(desk.get(DRUMS).selected && desk.get(BASS).selected);
    desk.key(Key::Command('z'), REDO);
    assert!(copies.iter().all(|name| desk.get(name).selected));
    desk.key(Key::Command('z'), CMD);
    desk.key(Key::Escape, Mods::NONE);
    desk.click(BASS);
    desk.key(Key::Delete, Mods::NONE);
    desk.key(Key::Command('z'), CMD);
    assert!(!desk.get(DRUMS).selected);
    assert!(desk.get(BASS).selected);
}

fn first(desk: &Desk) -> Quarters {
    desk.screen.state.studio.project().tracks[0].placements[0].at
}

#[test]
fn triplets_are_exact_and_alt_and_command_four_leave_the_keyboard_grid_in_place() {
    let mut desk = Desk::arrangement();
    desk.click("Arrangement grid");
    assert!(desk.get("Auto").checked);
    desk.click("1/8 triplet");
    desk.click(DRUMS);
    let triplet = Quarters::new(1, 3).unwrap();
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(first(&desk), triplet);
    for _ in 0..2 {
        desk.key(Key::Right, Mods::NONE);
    }
    assert_eq!(first(&desk), Quarters::whole(1));
    desk.hold(Mods {
        alt: true,
        ..Mods::NONE
    });
    desk.pull(
        desk.spot("Drums, Two step at 1.2, 4 bars", 10.0),
        (5.0, 0.0),
    );
    desk.hold(Mods::NONE);
    assert_eq!(first(&desk), Quarters::new(13, 8).unwrap());
    desk.key(Key::Command('4'), CMD);
    desk.click("Arrangement grid");
    assert!(!desk.get("Snap to grid").checked);
    assert!(desk.get("1/8 triplet").checked);
    desk.key(Key::Escape, Mods::NONE);
    desk.pull(desk.spot(&desk.clips()[0], 20.0), (7.0, 0.0));
    assert_eq!(first(&desk), Quarters::new(5, 2).unwrap());
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(first(&desk), Quarters::new(17, 6).unwrap());
}

#[test]
fn pulling_over_an_automation_lane_lands_on_the_track_under_the_pointer() {
    let mut song = desktop::jam();
    song.tracks[0].placements[0].length = Quarters::whole(16);
    for _ in 0..2 {
        song.apply(&project::Edit::AddTrack);
    }
    let mut desk = Desk::with(song, (1100.0, 720.0));
    desk.click("Show Arrangement");
    let start = desk.spot(DRUMS, 25.0);
    let end = desk.spot("Mute Track 3", 5.0);
    desk.pull(start, (0.0, end.1 + 10.0 - start.1));
    assert!(desk.get("Track 3, Two step at 1, 4 bars").selected);
    desk.key(Key::Command('z'), CMD);
    assert!(desk.get(DRUMS).selected);
}

#[test]
fn a_box_can_be_cancelled_or_added_to_an_existing_selection() {
    let mut desk = Desk::arrangement();
    desk.click(DRUMS);
    let (x, y) = desk.spot(BASS, 146.0);
    desk.screen.pointer_down(x, y);
    desk.screen.pointer_move(x - 45.0, y - 8.0);
    desk.screen.frame(0.0);
    assert!(desk.get(BASS).selected);
    assert!(!desk.get(DRUMS).selected);
    desk.screen.cancel_pointer();
    desk.screen.frame(0.0);
    assert!(desk.get(DRUMS).selected);
    assert!(!desk.get(BASS).selected);
    desk.hold(SHIFT);
    desk.pull((x, y), (-45.0, 8.0));
    desk.hold(Mods::NONE);
    assert!(desk.get(DRUMS).selected && desk.get(BASS).selected);
    assert!(desk.screen.state.studio.undo_step().is_none());
}

#[test]
fn the_screen_reader_can_select_a_clip_and_keep_focus_while_editing() {
    let mut desk = Desk::arrangement();
    assert!(
        desk.screen
            .accessibility_action_by_role("option", BASS, rune::a11y::Action::Click, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    assert!(desk.get(BASS).selected && desk.get(BASS).focused);
    desk.key(Key::Right, Mods::NONE);
    let moved = "Bass, Long at 5.2, 4 bars";
    assert!(desk.get(moved).selected && desk.get(moved).focused);
    desk.key(Key::Enter, SHIFT);
    assert!(!desk.get(moved).selected);
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.get(moved).selected);
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.find("Notes of Long").is_some());
}

#[test]
fn a_grid_chosen_with_the_keys_applies_in_both_views() {
    let mut desk = Desk::arrangement();
    desk.click("Arrangement grid");
    assert!(desk.get("Snap to grid").focused);
    for _ in 0..3 {
        desk.key(Key::Down, Mods::NONE);
    }
    assert!(desk.get("Beat").focused);
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.get("Arrangement grid").focused);
    assert_eq!(desk.get("Arrangement grid").value, "Beat");
    desk.click(BASS);
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.get("Clip grid").value, "Beat");
    desk.click("Clip grid");
    desk.click("1/16 triplet");
    assert_eq!(desk.get("Arrangement grid").value, "1/16 triplet");
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(
        desk.screen.state.studio.project().tracks[1].placements[0].at,
        Quarters::new(97, 6).unwrap()
    );
}

#[test]
fn the_middle_of_a_tiny_clip_still_moves_it() {
    let mut song = desktop::jam();
    let at = &mut song.tracks[0].placements[0];
    at.at = Quarters::whole(4);
    at.length = Quarters::new(1, 2).unwrap();
    let mut desk = Desk::with(song, (980.0, 550.0));
    desk.click("Show Arrangement");
    desk.pull(desk.spot(&desk.clips()[1], 1.5), (15.0, 0.0));
    let placed = desk.screen.state.studio.project().tracks[0].placements[0];
    assert_eq!(placed.at, Quarters::whole(6));
    assert_eq!(placed.length, Quarters::new(1, 2).unwrap());
}

#[test]
fn every_grid_choice_fits_or_scrolls_into_view_in_a_short_window() {
    let mut desk = Desk::with(desktop::jam(), (1064.0, 320.0));
    desk.click("Show Arrangement");
    desk.click("Arrangement grid");
    let [_, y, _, height] = desk.get("Snap to grid").bounds;
    assert!(y >= 0.0 && y + height <= 320.0);
    desk.key(Key::End, Mods::NONE);
    desk.screen.frame(1.0);
    let choice = desk.get("1/32 triplet");
    let [_, y, _, h] = choice.bounds;
    assert!(choice.focused && y >= 0.0 && y + h <= 320.0, "{choice:?}");
}

#[test]
fn the_same_exact_position_is_spoken_for_a_note_and_a_clip_between_sixteenths() {
    let mut desk = Desk::arrangement();
    desk.click("Arrangement grid");
    desk.click("1/8 triplet");
    desk.click(DRUMS);
    desk.key(Key::Right, Mods::NONE);
    assert!(
        desk.get("Drums, Two step at 1.1 + 1/3 beat, 4 bars")
            .selected
    );
    desk.key(Key::Enter, Mods::NONE);
    desk.click("C1 at 1, 1/4 beat");
    desk.key(Key::Right, Mods::NONE);
    assert!(desk.get("C1 at 1.1 + 1/3 beat, 1/4 beat").selected);
}

#[test]
fn drawing_a_loop_obeys_the_shared_grid_even_when_zoomed_out() {
    let mut desk = Desk::arrangement();
    desk.click("Arrangement grid");
    desk.click("1/8 triplet");
    let anchor = desk.spot("Loop region", 133.5);
    desk.pull(anchor, (21.0, 0.0));
    let region = desk.screen.state.studio.project().region;
    assert_eq!(region.at, Quarters::new(50, 3).unwrap());
    assert_eq!(region.length, Quarters::new(8, 3).unwrap());
}

#[test]
fn resizing_stops_the_whole_group_at_the_first_short_clip() {
    let mut song = desktop::jam();
    song.tracks[0].placements[0].length = Quarters::whole(2);
    song.tracks[1].placements[0].length = Quarters::whole(8);
    let mut desk = Desk::with(song, (1064.0, 550.0));
    desk.click("Show Arrangement");
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Left, SHIFT);
    let first_step = desk.screen.state.studio.undo_step();
    assert!(first_step.is_some());
    desk.key(Key::Left, SHIFT);
    let tracks = &desk.screen.state.studio.project().tracks;
    assert_eq!(tracks[0].placements[0].length, Quarters::whole(1));
    assert_eq!(tracks[1].placements[0].length, Quarters::whole(7));
    assert_eq!(desk.screen.state.studio.undo_step(), first_step);
}

#[test]
fn the_clip_grid_opens_inside_a_short_window() {
    let mut desk = Desk::with(desktop::jam(), (1064.0, 320.0));
    desk.click("Edit");
    desk.click("Drums, Fours");
    desk.click("Clip grid");
    for name in ["Snap to grid", "Bar", "1/16", "1/32 triplet"] {
        let [_, y, _, h] = desk.get(name).bounds;
        assert!(y >= 0.0 && y + h <= 320.0, "{name} at {y}");
    }
}

#[test]
fn a_focused_roll_with_no_notes_selected_cannot_edit_the_placement_behind_it() {
    let mut desk = Desk::arrangement();
    assert!(
        desk.screen
            .accessibility_action_by_role("option", BASS, rune::a11y::Action::Click, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.get("Notes of Long").focused);
    let original = desk.screen.state.studio.project().clone();
    for key in [
        Key::Delete,
        Key::Backspace,
        Key::Left,
        Key::Right,
        Key::Up,
        Key::Down,
    ] {
        desk.key(key, Mods::NONE);
        assert_eq!(desk.screen.state.studio.project(), &original);
        assert!(desk.get(BASS).selected);
    }
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.find("Notes of Long").is_none());
    assert!(desk.get(BASS).focused && desk.get(BASS).selected);
    desk.key(Key::Right, Mods::NONE);
    assert!(desk.get("Bass, Long at 5.2, 4 bars").selected);
}
