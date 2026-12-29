//! The mark for pasting notes is independent of Start on the song ruler.

use desktop::jam;
use project::MeterChange;
use rune::{Key, Mods, a11y::Action};
use studio::Command;
use timing::Quarters;

use crate::Desk;

const CURSOR: &str = "Note cursor";
const NOTE: &str = "C1 at 1, 1/4 beat";

fn selected() -> Desk {
    let mut desk = Desk::arrangement();
    desk.screen.state.act(Command::StartAt(Quarters::whole(12)));
    desk.screen.state.show_notes(0, true);
    desk.screen.frame(0.0);
    desk.set_note_scale(4.);
    desk
}

fn action(desk: &mut Desk, action: Action) {
    assert!(
        desk.screen
            .accessibility_action_by_role("slider", CURSOR, action, None)
            .expect("the note cursor has a slider of its own")
    );
    desk.screen.frame(0.0);
}

#[test]
fn a_double_click_and_a_drag_change_only_the_note_cursor() {
    let mut desk = selected();
    let song = desk.screen.state.studio.project().clone();
    assert!(desk.get(NOTE).selected);
    assert_eq!(desk.get(CURSOR).value, "1");
    // At the chosen zoom one quarter is 88 points, a sixteenth is 22.
    desk.press(CURSOR, 11.0, 2);
    assert_eq!(desk.get(CURSOR).value, "1.1.2");
    assert!(!desk.screen.state.studio.is_playing());
    desk.pull(desk.spot(CURSOR, 10.0), (121.0, 0.0));
    assert_eq!(desk.get(CURSOR).value, "1.2.3");
    assert!(desk.get(CURSOR).focused);
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(desk.get(CURSOR).value, "1.2.4");
    desk.key(Key::Home, Mods::NONE);
    desk.key(Key::Left, Mods::NONE);
    assert_eq!(desk.get(CURSOR).value, "1");
    desk.key(Key::End, Mods::NONE);
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(desk.get(CURSOR).value, "2");
    assert!(desk.get(NOTE).selected);
    let studio = &desk.screen.state.studio;
    assert_eq!(studio.start(), Quarters::whole(12));
    assert_eq!(studio.project(), &song);
    assert!(studio.undo_step().is_none());
}

#[test]
fn a_note_under_the_guide_can_still_be_dragged() {
    let mut desk = selected();
    desk.hold(Mods {
        alt: true,
        ..Mods::NONE
    });
    desk.press(CURSOR, 11.0, 1);
    desk.hold(Mods::NONE);
    assert_eq!(desk.get(CURSOR).value, "1.1 + 1/8 beat");
    desk.pull(desk.spot(NOTE, 11.0), (22.0, 0.0));
    assert!(desk.get("C1 at 1.1.2, 1/4 beat").selected);
    assert_eq!(desk.get(CURSOR).value, "1.1 + 1/8 beat");
}

#[test]
fn triplets_alt_and_free_use_exact_clip_time_even_after_zoom() {
    let mut desk = selected();
    desk.click("Clip grid");
    desk.click("1/8 triplet");
    desk.press(CURSOR, 29.0, 1);
    assert_eq!(desk.get(CURSOR).value, "1.1 + 1/3 beat");
    action(&mut desk, Action::Increment);
    assert_eq!(desk.get(CURSOR).value, "1.1 + 2/3 beat");
    action(&mut desk, Action::Increment);
    assert_eq!(desk.get(CURSOR).value, "1.2");
    action(&mut desk, Action::Decrement);
    assert_eq!(desk.get(CURSOR).value, "1.1 + 2/3 beat");
    desk.hold(Mods {
        alt: true,
        ..Mods::NONE
    });
    desk.press(CURSOR, 1.0, 1);
    desk.hold(Mods::NONE);
    // 4096 / 88 rounds to 47.
    assert_eq!(desk.get(CURSOR).value, "1.1 + 47/4096 beat");
    desk.click("Zoom in on clip");
    desk.press(CURSOR, 88.0, 1);
    assert_eq!(desk.get(CURSOR).value, "1.1 + 2/3 beat");
    desk.key(Key::Command('4'), Mods::CMD);
    desk.press(CURSOR, 66.0, 1);
    assert_eq!(desk.get(CURSOR).value, "1.1 + 3/8 beat");
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(desk.get(CURSOR).value, "1.1 + 17/24 beat");
    assert!(desk.get(NOTE).selected);
}

#[test]
fn end_reaches_the_longest_source_in_the_first_meter_and_preserves_pitch_scroll() {
    let mut song = jam();
    song.meters = vec![
        MeterChange {
            bar: 0,
            beats: 7,
            unit: 8,
        },
        MeterChange {
            bar: 1,
            beats: 3,
            unit: 4,
        },
    ];
    song.clips[1].length = Quarters::whole(17);
    let mut desk = Desk::with(song, (900.0, 600.0));
    desk.click("Show Arrangement");
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Enter, Mods::NONE);
    desk.click("Clip grid");
    desk.click("Bar");
    desk.set_note_scale(17.);
    action(&mut desk, Action::Focus);
    let opener = desk.get("Note actions").bounds;
    let pitch = desk.screen.scroll_offset_f64("notes").unwrap().1;
    desk.key(Key::Right, Mods::NONE);
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(desk.get(CURSOR).value, "3");
    desk.key(Key::End, Mods::NONE);
    // Four 7/8 bars and six more eighth notes. The active source is shorter.
    assert_eq!(desk.get(CURSOR).value, "5.7");
    let (left, top) = desk.screen.scroll_offset_f64("notes").unwrap();
    assert!(left >= 639.0, "the end should be visible at {left}");
    assert_eq!(pitch, top);
    assert_eq!(desk.get("Note actions").bounds, opener);
    desk.key(Key::Home, Mods::NONE);
    assert_eq!(desk.screen.scroll_offset_f64("notes"), Some((0.0, pitch)));
    assert_eq!(desk.get(CURSOR).value, "1");
    assert!(desk.screen.state.studio.undo_step().is_none());
}

#[test]
fn changing_the_active_clip_keeps_the_cursor_and_transport_running() {
    let mut desk = Desk::arrangement();
    desk.click("Play");
    desk.wait(4_096);
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Enter, Mods::NONE);
    desk.set_note_scale(8.);
    desk.press(CURSOR, 6.0 * 88.0, 2);
    assert_eq!(desk.get(CURSOR).value, "2.3");
    desk.click("Active clip");
    desk.click("2 · Bass · Long");
    assert_eq!(desk.get(CURSOR).value, "2.3");
    desk.click("Active clip");
    desk.click("1 · Drums · Two step");
    assert_eq!(desk.get(CURSOR).value, "2.3");
    desk.wait(4_096);
    assert!(desk.screen.state.studio.is_playing());
    assert_eq!(desk.screen.state.studio.start(), Quarters::ZERO);
    assert!(desk.screen.state.studio.undo_step().is_none());
}
