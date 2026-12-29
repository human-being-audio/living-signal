//! One gesture can be about several notes. It only edits the clip on release.

use desktop::jam;
use project::{Edit, Note};
use rune::{Key, Mods};
use studio::Command;
use timing::Quarters;

use crate::Desk;

const NOTES: [&str; 4] = [
    "C1 at 1, 1/4 beat",
    "C1 at 1.2, 1/4 beat",
    "C1 at 1.3, 1/4 beat",
    "C1 at 1.4, 1/4 beat",
];

fn fours() -> Desk {
    let mut desk = Desk::with(jam(), (1_100.0, 640.0));
    desk.click("Edit");
    desk.click("Drums, Fours");
    assert_eq!(desk.notes(), NOTES);
    desk
}

/// From below the third note, left and up to above the second. Both notes
/// are only partly in the box.
fn mark(desk: &mut Desk) -> (f32, f32) {
    let (left, y) = desk.spot(NOTES[1], 14.0);
    let (right, _) = desk.spot(NOTES[2], 5.0);
    desk.hold(Mods::SHIFT);
    desk.screen.pointer_down(right, y + 16.0);
    desk.screen.pointer_move(left, y - 16.0);
    desk.screen.frame(0.0);
    (left, y - 16.0)
}

#[test]
fn pulling_on_the_sheet_with_shift_extends_the_selection() {
    let mut desk = fours();
    desk.click(NOTES[3]);
    let end = mark(&mut desk);
    assert_eq!(
        NOTES.map(|name| desk.get(name).selected),
        [false, true, true, true]
    );
    desk.screen.pointer_up(end.0, end.1);
    desk.hold(Mods::NONE);
    assert_eq!(desk.notes(), NOTES, "nothing was drawn");
    desk.key(Key::Up, Mods::NONE);
    assert_eq!(
        desk.notes(),
        [
            NOTES[0],
            "C#1 at 1.2, 1/4 beat",
            "C#1 at 1.3, 1/4 beat",
            "C#1 at 1.4, 1/4 beat",
        ]
    );
}

#[test]
fn escape_restores_what_was_selected_before_the_box() {
    let mut desk = fours();
    desk.click(NOTES[0]);
    let end = mark(&mut desk);
    desk.key(Key::Escape, Mods::NONE);
    desk.screen.pointer_up(end.0, end.1);
    desk.hold(Mods::NONE);
    desk.key(Key::Delete, Mods::NONE);
    assert_eq!(desk.notes(), NOTES[1..]);
}

#[test]
fn the_focused_note_is_selected_with_enter() {
    let mut desk = fours();
    desk.click(NOTES[0]);
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.get(NOTES[0]).focused);
    desk.key(Key::Enter, Mods::NONE);
    desk.key(Key::Tab, Mods::NONE);
    assert!(desk.get(NOTES[1]).focused);
    desk.key(Key::Enter, Mods::SHIFT);
    desk.key(Key::Delete, Mods::NONE);
    assert_eq!(desk.notes(), NOTES[2..]);
}

#[test]
fn alt_moves_and_shortens_a_note_between_steps() {
    let mut desk = fours();
    desk.set_note_scale(4.);
    // A sixteenth is 22 points. Move by half of that.
    desk.hold(Mods::ALT);
    desk.pull(desk.spot(NOTES[0], 4.0), (11.0, 0.0));
    let first = desk.notes()[0].clone();
    desk.pull(desk.spot(&first, 19.0), (-11.0, 0.0));
    desk.hold(Mods::NONE);
    let eighth = Quarters::new(1, 8).unwrap();
    let first = desk.screen.state.studio.project().clips[4]
        .notes
        .iter()
        .min_by_key(|note| note.at)
        .unwrap();
    assert_eq!((first.at, first.length), (eighth, eighth));
    desk.key(Key::Right, Mods::NONE);
    let first = desk.screen.state.studio.project().clips[4]
        .notes
        .iter()
        .min_by_key(|note| note.at)
        .unwrap();
    assert_eq!(first.at, Quarters::new(3, 8).unwrap());
}

#[test]
fn the_grid_applies_to_a_copy_and_undo_puts_the_selection_back() {
    let mut desk = fours();
    desk.click("Clip grid");
    desk.click("1/8");
    desk.click(NOTES[0]);
    desk.key(Key::Command('d'), Mods::CMD);
    assert_eq!(desk.notes()[1], "C1 at 1.1.3, 1/4 beat");
    desk.key(Key::Command('z'), Mods::CMD);
    desk.key(Key::Up, Mods::NONE);
    assert_eq!(
        desk.notes(),
        ["C#1 at 1, 1/4 beat", NOTES[1], NOTES[2], NOTES[3]]
    );
}

#[test]
fn shift_toggles_one_note_at_a_time() {
    let mut desk = fours();
    desk.click(NOTES[0]);
    desk.hold(Mods::SHIFT);
    desk.click(NOTES[1]);
    assert_eq!(
        NOTES.map(|name| desk.get(name).selected),
        [true, true, false, false]
    );
    desk.click(NOTES[0]);
    desk.hold(Mods::NONE);
    assert_eq!(
        NOTES.map(|name| desk.get(name).selected),
        [false, true, false, false]
    );
    desk.key(Key::Delete, Mods::NONE);
    assert_eq!(desk.notes(), [NOTES[0], NOTES[2], NOTES[3]]);
}

#[test]
fn drawing_free_keeps_the_chosen_grid_and_undo_recovers_the_previous_selection() {
    let mut desk = fours();
    desk.set_note_scale(4.);
    desk.click("Clip grid");
    desk.click("1/8 triplet");
    desk.click(NOTES[2]);
    let first = desk.spot(NOTES[0], 11.0);
    desk.hold(Mods::ALT);
    desk.pull(
        (first.0, first.1 - desk.get(NOTES[0]).bounds[3]),
        (11.0, 0.0),
    );
    desk.hold(Mods::NONE);
    let drawn = desk.screen.state.studio.project().clips[4]
        .notes
        .iter()
        .find(|note| note.key == 37)
        .unwrap();
    assert_eq!(drawn.at, Quarters::new(1, 8).unwrap());
    // One step plus the eighth of a beat the pointer moved.
    assert_eq!(drawn.length, Quarters::new(11, 24).unwrap());
    assert_eq!(drawn.number, 5);
    desk.key(Key::Up, Mods::NONE);
    let notes = &desk.screen.state.studio.project().clips[4].notes;
    let moved = notes.iter().find(|note| note.number == 5).unwrap();
    assert_eq!(moved.key, 38, "the arrows are for the one that was drawn");
    desk.key(Key::Command('z'), Mods::CMD);
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(
        NOTES.map(|name| desk.get(name).selected),
        [false, false, true, false]
    );
    desk.key(Key::Left, Mods::NONE);
    let old = &desk.screen.state.studio.project().clips[4].notes;
    assert!(
        old.iter()
            .any(|note| note.at == Quarters::new(5, 3).unwrap())
    );
}

#[test]
fn assistive_technology_can_choose_a_note_by_name() {
    let mut desk = fours();
    let chose = desk.screen.accessibility_action_by_role(
        "option",
        NOTES[1],
        rune::a11y::Action::Click,
        None,
    );
    assert!(chose.unwrap());
    desk.screen.frame(0.0);
    assert_eq!(
        NOTES.map(|name| desk.get(name).selected),
        [false, true, false, false]
    );
    desk.key(Key::Delete, Mods::NONE);
    assert_eq!(desk.notes(), [NOTES[0], NOTES[2], NOTES[3]]);
}

#[test]
fn notes_on_the_finest_grid_can_be_moved_and_stretched() {
    let mut desk = fours();
    desk.set_note_scale(4.);
    desk.click("Clip grid");
    desk.click("1/64");
    let (x, y) = desk.spot(NOTES[0], 1.0);
    desk.pull((x, y - desk.get(NOTES[0]).bounds[3]), (0.0, 0.0));
    let note = "C#1 at 1, 1/16 beat";
    desk.pull(desk.spot(note, 1.0), (5.5, 0.0));
    let moved = &desk.notes()[1];
    desk.pull(desk.spot(moved, 4.5), (11.0, 0.0));
    let drawn = desk.screen.state.studio.project().clips[4]
        .notes
        .iter()
        .find(|note| note.key == 37)
        .unwrap();
    assert_eq!(drawn.at, Quarters::new(1, 16).unwrap());
    assert_eq!(drawn.length, Quarters::new(3, 16).unwrap());
}

#[test]
fn selected_notes_stop_stretching_together_at_the_edge_of_the_clip() {
    let mut desk = Desk::with(jam(), (1_100.0, 640.0));
    desk.click("Edit");
    desk.click("Bass, Reese");
    desk.set_note_scale(4.);
    let before = desk.notes();
    // The third ends at the bar. The first has plenty of space left.
    desk.click(&before[0]);
    desk.hold(Mods::SHIFT);
    desk.click(&before[2]);
    desk.hold(Mods::NONE);
    desk.key(Key::Right, Mods::SHIFT);
    assert_eq!(desk.notes(), before);
    desk.pull(desk.spot(&before[0], 64.0), (-22.0, 0.0));
    assert_eq!(
        desk.notes(),
        ["F1 at 1, 1/2 beat", &before[1], "D#1 at 1.2.3, 9/4 beats"]
    );
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.notes(), before);
    assert!(desk.get(&before[0]).selected);
    assert!(desk.get(&before[2]).selected);
}

/// Change the notes of the clip without the window, as a script would.
fn elsewhere(desk: &mut Desk, change: impl FnOnce(&Note) -> (Vec<u32>, Vec<Note>)) {
    let clips = &desk.screen.state.studio.project().clips;
    let clip = clips.iter().position(|clip| clip.name == "Fours");
    let clip = clip.expect("the clip");
    let second = &clips[clip].notes[1];
    assert_eq!((second.number, second.at), (2, Quarters::whole(1)));
    let (remove, add) = change(second);
    let edit = Edit::Notes { clip, remove, add };
    desk.screen.state.act(Command::Edit(edit));
    desk.screen.frame(0.0);
}

/// Another note has its old beat and pitch now, and looks just like it.
#[test]
fn a_note_that_is_moved_elsewhere_stays_selected_and_the_one_in_its_place_is_not() {
    const MOVED: &str = "C#1 at 1.2, 1/4 beat";
    let mut desk = fours();
    desk.click(NOTES[1]);
    elsewhere(&mut desk, |second| {
        let moved = Note {
            key: second.key + 1,
            ..second.clone()
        };
        (vec![2], vec![moved, second.clone()])
    });
    assert!(desk.get(MOVED).selected && !desk.get(NOTES[1]).selected);
    desk.key(Key::Delete, Mods::NONE);
    assert_eq!(
        desk.notes(),
        NOTES,
        "only the one that was selected is gone"
    );
    desk.key(Key::Command('z'), Mods::CMD);
    assert!(desk.get(MOVED).selected && !desk.get(NOTES[1]).selected);
}

#[test]
fn a_selected_note_that_another_one_cuts_short_stays_selected() {
    const SHORT: &str = "C1 at 1.2, 1/8 beat";
    let mut desk = fours();
    desk.click(NOTES[1]);
    elsewhere(&mut desk, |second| {
        let at = Quarters::new(9, 8).expect("a beat");
        (
            vec![],
            vec![Note {
                at,
                ..second.clone()
            }],
        )
    });
    assert!(desk.get(SHORT).selected);
    desk.key(Key::Up, Mods::NONE);
    assert!(desk.get("C#1 at 1.2, 1/8 beat").selected);
}
