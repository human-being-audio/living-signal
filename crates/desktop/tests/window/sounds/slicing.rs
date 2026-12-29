//! One edit in the song, two ways to play it.
use super::{CMD, Desk, ONE, SHIFT, with_sound};
use rune::{Key, Mods, a11y::Action};
use timing::Quarters;

const MARK: &str = "Slice mark";
const APPLY: &str = "Slice and make pads";

fn open(desk: &mut Desk) {
    desk.key(Key::Command('t'), SHIFT);
    assert_eq!(desk.get("Slice sound").role, "dialog");
    assert!(desk.get(MARK).focused);
    assert_eq!(desk.get(MARK).role, "slider");
    assert!(desk.get(MARK).description.contains("one frame"));
}

#[test]
fn adjust_a_grid_mark_and_apply_then_undo_and_redo_both_results() {
    let (_folder, mut desk) = with_sound("slice-keys", 4);
    let before = desk.screen.state.studio.project().clone();
    open(&mut desk);
    desk.click("Slice into eighth notes");
    assert!(desk.get(MARK).value.ends_with("frame 12000"));
    desk.key(Key::Right, Mods::NONE);
    assert!(desk.get(MARK).value.ends_with("frame 24000"));
    desk.key(
        Key::Left,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    assert!(
        desk.get(MARK).value.ends_with("frame 23999"),
        "{}",
        desk.get(MARK).value
    );
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.get("Slice pads").role, "dialog");
    assert!(desk.get("Slice 1").focused);
    let p = desk.screen.state.studio.project().clone();
    let line = &p.tracks[1].placements;
    assert_eq!(line.len(), 8);
    assert_eq!(line[2].at, Quarters::new(23_999, 24_000).unwrap());
    assert_eq!(p.banks[0].pads.len(), 8);
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.get("Show slice pads").focused);
    assert_eq!(
        desk.all()
            .iter()
            .filter(|(n, e)| e.selected && e.role.ends_with("option") && n.contains("Voice, One"))
            .count(),
        8
    );
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert!(desk.get(ONE).selected);
    assert!(desk.find("Show slice pads").is_none());
    desk.key(Key::Command('z'), SHIFT);
    assert_eq!(desk.screen.state.studio.project(), &p);
    desk.key(Key::Command('p'), SHIFT);
    assert!(desk.get("Slice 1").focused);
    desk.click("Delete slice bank");
    assert!(desk.screen.state.studio.project().banks.is_empty());
    assert_eq!(
        desk.screen.state.studio.project().tracks[1]
            .placements
            .len(),
        8
    );
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &p);
}

#[test]
fn a_reader_can_choose_a_mark_and_a_cancelled_drag_keeps_the_exact_grid_beat() {
    let (_folder, mut desk) = with_sound("slice-pointer", 4);
    let before = desk.screen.state.studio.project().clone();
    desk.click("Clip actions");
    desk.click("Slice sound");
    desk.click("Slice into quarter notes");
    assert!(
        desk.screen
            .accessibility_action_by_role("slider", MARK, Action::Increment, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    assert!(desk.get(MARK).value.ends_with("frame 48000"));
    let [x, y, w, h] = desk.get(MARK).bounds;
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    desk.screen.pointer_down(x, y);
    desk.screen.pointer_move(x + 10.0, y);
    desk.screen.frame(0.0);
    assert!(
        desk.get(MARK).value.ends_with("frame 48640"),
        "{}",
        desk.get(MARK).value
    );
    desk.screen.cancel_pointer();
    desk.screen.frame(0.0);
    assert!(desk.get(MARK).value.ends_with("frame 48000"));
    desk.click("Add slice mark");
    assert!(desk.get(MARK).value.ends_with("frame 60000"));
    desk.click("Remove slice mark");
    desk.click("Slice at beat anchors");
    assert!(desk.get(APPLY).disabled);
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.get("Clip actions").focused);
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn a_pad_key_plays_the_right_page_without_launching_a_scene() {
    let (_folder, mut desk) = with_sound("slice-playing", 4);
    open(&mut desk);
    desk.click("Slice into thirty-second notes");
    desk.click(APPLY);
    desk.click("Next pad page");
    assert!(desk.get("Slice 17").focused);
    assert!(desk.find("Slice 1").is_none());
    let id = desk.screen.state.studio.project().banks[0].pads[21].id;
    desk.click("Map slice pads");
    desk.letter("w");
    assert_eq!(
        desk.screen.state.studio.learning(),
        Some(project::Does::Hit(id))
    );
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(desk.screen.state.studio.learning(), None);
    desk.click("Map slice pads");
    desk.letter("w");
    assert!(desk.screen.state.studio.is_playing());
    desk.wait(960);
    assert_eq!(desk.get("Slice 22").value, "Playing");
    desk.wait(4_800);
    assert_ne!(desk.get("Slice 22").value, "Playing");
    desk.click("Previous pad page");
    desk.click("Slice 1");
    desk.wait(4_800);
    desk.letter(" ");
    desk.wait(9_600);
    assert!(!desk.screen.state.studio.is_playing());
    assert!(!desk.get("Capture").disabled);
    desk.click("Capture");
    assert_eq!(desk.screen.state.studio.undo_name(), Some("Capture"));
}

#[test]
fn the_editor_and_pads_fit_the_shortest_window() {
    let folder = super::Folder::new("slice-compact");
    let mut desk = Desk::for_sounds((1_064.0, 320.0));
    desk.click("Show Arrangement");
    desk.screen.state.act(super::Command::AddSound {
        path: folder.sound("One.wav", 4),
        onto: project::Onto::At {
            track: 1,
            at: Quarters::ZERO,
        },
    });
    desk.read();
    desk.click(ONE);
    open(&mut desk);
    let fits = |desk: &Desk, name: &str| {
        let [x, y, w, h] = desk.get(name).bounds;
        assert!(
            x >= 0.0 && x + w <= 1_064.0 && y >= 0.0 && y + h <= 320.0,
            "{name} {x} {y} {w} {h}"
        );
    };
    for name in ["Slice sound", MARK, APPLY] {
        fits(&desk, name);
    }
    desk.click("Slice into sixteenth notes");
    desk.key(
        Key::Text("A".into()),
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    assert!(desk.get(MARK).value.ends_with("frame 3000"));
    desk.key(Key::Delete, Mods::NONE);
    assert!(desk.get(MARK).value.ends_with("frame 6000"));
    desk.click(APPLY);
    for name in ["Slice pads", "Slice 1", "Slice 16", "Delete slice bank"] {
        fits(&desk, name);
    }
    desk.key(Key::Escape, Mods::NONE);
    fits(&desk, "Show slice pads");
}

#[test]
fn a_shifted_bracket_changes_bank_in_either_spelling() {
    let (_folder, mut desk) = with_sound("slice-banks", 4);
    open(&mut desk);
    desk.click("Slice into quarter notes");
    desk.click(APPLY);
    assert!(desk.find("Slice 5").is_none());
    desk.key(Key::Escape, Mods::NONE);
    open(&mut desk);
    desk.click("Slice into eighth notes");
    desk.click(APPLY);
    assert!(desk.find("Slice 8").is_some());
    let shift = Mods {
        shift: true,
        ..Mods::NONE
    };
    desk.key(Key::Text("{".into()), shift);
    assert!(desk.find("Slice 5").is_none());
    assert!(desk.get("Slice 1").focused);
    desk.key(Key::Text("]".into()), shift);
    assert!(desk.find("Slice 8").is_some());
    assert!(desk.get("Slice 1").focused);
    desk.letter("b");
    assert!(!desk.screen.state.studio.is_playing());
}
