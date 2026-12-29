//! Long rolls keep the whole selection even when only a few bars are in view.

use project::{Note, Project};
use rune::{Key, Mods, a11y::Action};
use timing::Quarters;
use touch::Tuning;

use crate::Desk;

const FIRST: &str = "C3 at 1, 1/8 beat";
const END: &str = "C3 at 64.4.3, 1/8 beat";
const LONG: &str = "D3 at 17, 48 bars";

fn phrase() -> Project {
    let mut song = desktop::jam();
    let clip = &mut song.clips[3];
    clip.length = Quarters::whole(256);
    clip.notes = (0..1024)
        .map(|i| Note {
            at: Quarters::new(i, 4).expect("sixteenth"),
            key: 60,
            length: Quarters::new(1, 8).expect("half a step"),
            // A value on a different page from either end.
            tuning: Tuning::new(if i == 512 { 8_388_608 } else { 0 }),
            ..Note::default()
        })
        .collect();
    clip.notes.insert(
        257,
        Note {
            at: Quarters::whole(64),
            key: 62,
            length: Quarters::whole(192),
            ..Note::default()
        },
    );
    song
}

fn roll(song: Project) -> Desk {
    let mut desk = Desk::with(song, (1400.0, 900.0));
    desk.screen.update(|window, _| window.show_notes(3, true));
    desk.screen.frame(0.0);
    desk
}

fn end(desk: &mut Desk) {
    desk.press("Note cursor", 16.0, 1);
    desk.key(Key::End, Mods::NONE);
    desk.screen.frame(0.0);
    let (left, _) = desk.screen.scroll_offset_f64("notes").expect("open roll");
    assert!(left > 21_000.0, "scroll offset {left}");
}

#[test]
fn only_nearby_notes_and_their_controls_need_layout() {
    let mut desk = roll(phrase());
    desk.get(FIRST);
    for pass in 0..2 {
        if pass == 1 {
            end(&mut desk);
            desk.get(END);
            desk.get(LONG);
        }
        let controls = desk.all();
        let count = controls
            .iter()
            .filter(|(_, item)| item.role.contains("option"))
            .count();
        // At most two widths of sixteenths, plus the sustained note.
        assert!((60..=129).contains(&count), "{count} notes");
        let pins = controls
            .iter()
            .filter(|(name, _)| name.starts_with("Velocity of "))
            .count();
        assert_eq!(count, pins);
    }
}

#[test]
fn an_invisible_extreme_still_sets_the_range_and_edits_in_one_undo() {
    let song = phrase();
    let mut desk = roll(song.clone());
    desk.click("Show Tuning");
    assert_eq!(desk.get("Tuning").value, "0 ct–+25 ct");
    desk.key(Key::Up, Mods::CMD);
    let after = &desk.screen.state.studio.project().clips[3].notes;
    assert_eq!(after.len(), 1025);
    for (before, current) in song.clips[3].notes.iter().zip(after) {
        assert_eq!(current.tuning.get(), before.tuning.get() + 1_677_722);
    }
    assert_eq!(desk.get("Tuning").value, "+5 ct–+30 ct");
    end(&mut desk);
    assert!(desk.get(END).selected && desk.get(LONG).selected);
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(&song, desk.screen.state.studio.project());
    assert_eq!(desk.get("Tuning").value, "0 ct–+25 ct");
}

#[test]
fn after_a_jump_the_pins_pointer_and_reader_address_the_same_note() {
    let mut desk = roll(phrase());
    end(&mut desk);
    let [x, y, ..] = desk.get(END).bounds;
    assert!(
        (1250.0..1396.0).contains(&x) && (0.0..900.0).contains(&y),
        "{x}, {y}"
    );
    desk.click(END);
    assert!(desk.get(END).selected);
    assert!(!desk.get(LONG).selected);
    let pin = format!("Velocity of {END}");
    assert!(
        desk.screen
            .accessibility_action_by_role("slider", &pin, Action::Increment, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    assert_eq!(desk.get(END).value, "81%");
    assert_eq!(desk.get(&pin).value, "81%");
    assert_eq!(desk.get(LONG).value, "80%");
}

#[test]
fn tab_and_shift_tab_can_cross_several_empty_screens() {
    let mut song = phrase();
    let clip = &mut song.clips[3];
    // The middle notes have empty space on both sides.
    clip.notes.retain(|note| {
        note.key == 60
            && (note.at < Quarters::whole(1)
                || note.at == Quarters::whole(32)
                || note.at == Quarters::whole(96)
                || note.at >= Quarters::whole(128))
    });
    let mut desk = roll(song);
    let near = "C3 at 1.1.4, 1/8 beat";
    let a = "C3 at 9, 1/8 beat";
    let b = "C3 at 25, 1/8 beat";
    desk.click(near);
    for (name, mods) in [
        (a, Mods::NONE),
        (b, Mods::NONE),
        (a, Mods::SHIFT),
        (near, Mods::SHIFT),
    ] {
        desk.key(Key::Tab, mods);
        desk.wait(0);
        let found = desk.get(name);
        assert!(found.focused, "{name} never got focus");
        assert!(
            (40.0..1400.0).contains(&found.bounds[0]),
            "{name} at {:?}",
            found.bounds
        );
    }
}

#[test]
fn end_home_and_zoom_have_notes_in_the_first_frame_at_the_new_position() {
    let mut desk = roll(phrase());
    desk.press("Note cursor", 16.0, 1);
    desk.key(Key::End, Mods::NONE);
    desk.get(END);
    desk.key(Key::Home, Mods::NONE);
    desk.get("C3 at 1.1.2, 1/8 beat");
    end(&mut desk);
    desk.click(END);
    desk.click("Zoom in on clip");
    let [x, _, w, _] = desk.get(END).bounds;
    assert!(
        (1200.0..1380.0).contains(&x) && (21.0..23.0).contains(&w),
        "{x} {w}"
    );
    desk.get(&format!("Velocity of {END}"));
}

#[test]
fn the_pointer_can_take_a_note_outside_the_page_and_back() {
    let mut song = phrase();
    song.clips[3]
        .notes
        .retain(|note| note.at < Quarters::whole(1) || note.at >= Quarters::whole(64));
    let mut desk = roll(song.clone());
    let name = "C3 at 1.1.4, 1/8 beat";
    desk.click(name);
    desk.wait(48_000);
    let (x, y) = desk.spot(name, 2.0);
    desk.screen.pointer_down(x, y);
    desk.screen.pointer_move(x + 2816.0, y);
    desk.screen.frame(0.0);
    assert_eq!(desk.screen.state.studio.project(), &song);
    desk.screen.pointer_move(x + 44.0, y);
    desk.screen.frame(0.0);
    assert!(desk.get("C3 at 1.2.2, 1/8 beat").selected);
    desk.screen.pointer_up(x + 44.0, y);
    desk.screen.frame(0.0);
    let notes = &desk.screen.state.studio.project().clips[3].notes;
    let to = Quarters::new(5, 4).expect("five sixteenths");
    assert_eq!(notes.len(), song.clips[3].notes.len());
    assert!(
        !notes
            .iter()
            .any(|note| note.at == song.clips[3].notes[3].at)
    );
    assert_eq!(notes.iter().filter(|note| note.at == to).count(), 1);
    assert!(desk.get("C3 at 1.2.2, 1/8 beat").selected);
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &song);
}
