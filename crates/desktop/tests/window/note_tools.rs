//! The clip ruler has a cursor of its own. One clipboard serves both editors.

use project::{Note, Project};
use rune::{Key, Mods};
use timing::Quarters;
use touch::Velocity;

use crate::Desk;

const SHIFT: Mods = Mods {
    shift: true,
    ..Mods::CMD
};

fn q(n: i64, d: u32) -> Quarters {
    Quarters::new(n, d).expect("a small fraction")
}

fn pair(at: Quarters) -> Project {
    let mut song = desktop::jam();
    for (i, key) in [(0, 60), (1, 65)] {
        song.clips[i].notes = vec![Note {
            at,
            key,
            length: q(1, 8),
            velocity: Velocity::new(50_111),
            ..Note::default()
        }];
    }
    song
}

fn roll(at: Quarters) -> Desk {
    let mut desk = Desk::with(pair(at), (1100.0, 680.0));
    desk.click("Show Arrangement");
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Enter, Mods::NONE);
    desk.key(Key::Command('a'), Mods::CMD);
    desk
}

fn times(desk: &Desk, expected: &[Quarters]) {
    let song = desk.screen.state.studio.project();
    for (i, key) in [(0, 60), (1, 65)] {
        // Sources may store notes in any order.
        let mut notes: Vec<_> = song.clips[i].notes.iter().collect();
        notes.sort_by_key(|note| note.at);
        assert_eq!(notes.len(), expected.len());
        for (note, &at) in notes.iter().zip(expected) {
            assert_eq!(
                (note.key, note.at, note.length, note.velocity),
                (key, at, q(1, 8), Velocity::new(50_111))
            );
        }
    }
}

#[test]
fn cut_paste_and_undo_edit_both_sources_at_the_clip_cursor() {
    let mut desk = roll(Quarters::whole(1));
    desk.key(Key::Command('x'), Mods::CMD);
    times(&desk, &[]);
    desk.key(Key::Command('v'), Mods::CMD);
    times(&desk, &[Quarters::ZERO]);
    desk.key(Key::Command('z'), Mods::CMD);
    times(&desk, &[]);
    desk.key(Key::Command('z'), Mods::CMD);
    times(&desk, &[Quarters::whole(1)]);
    desk.key(Key::Command('c'), Mods::CMD);
    assert!(desk.screen.state.studio.redo_step().is_some());
    desk.key(Key::Command('v'), Mods::CMD);
    times(&desk, &[Quarters::ZERO, Quarters::whole(1)]);
    desk.key(Key::Delete, Mods::NONE);
    times(&desk, &[Quarters::whole(1)]);
}

#[test]
fn quantize_moves_a_chord_together_and_one_undo_restores_its_feel() {
    let mut desk = roll(q(3, 5));
    desk.key(Key::Command('u'), Mods::CMD);
    times(&desk, &[q(1, 2)]);
    let step = desk.screen.state.studio.undo_step();
    desk.key(Key::Command('u'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    desk.key(Key::Command('z'), Mods::CMD);
    times(&desk, &[q(3, 5)]);
    desk.key(Key::Command('z'), SHIFT);
    times(&desk, &[q(1, 2)]);
}

#[test]
fn note_actions_can_be_used_without_shortcuts() {
    let mut desk = roll(Quarters::whole(1));
    desk.click("Note actions");
    assert!(desk.get("Paste at cursor").disabled);
    desk.click("Copy notes");
    desk.click("Note actions");
    desk.click("Paste at cursor");
    times(&desk, &[Quarters::ZERO, Quarters::whole(1)]);
    desk.click("Note actions");
    desk.click("Delete notes");
    times(&desk, &[Quarters::whole(1)]);
}

#[test]
fn copying_with_one_source_pastes_into_another_at_one_triplet() {
    let mut desk = Desk::with(pair(Quarters::whole(1)), (1100.0, 680.0));
    desk.screen.state.show_notes(0, true);
    desk.screen.frame(0.1);
    desk.key(Key::Command('c'), Mods::CMD);
    desk.screen.state.show_notes(1, false);
    desk.screen.frame(0.1);
    desk.click("Clip grid");
    desk.click("1/8 triplet");
    desk.press("Note cursor", 28.0, 1);
    desk.key(Key::Command('v'), Mods::CMD);
    let song = desk.screen.state.studio.project();
    assert_eq!(song.clips[0].notes.len(), 1);
    assert_eq!(song.clips[1].notes.len(), 2);
    let pasted = song.clips[1]
        .notes
        .iter()
        .find(|n| n.key == 60)
        .expect("a C");
    assert_eq!(pasted.at, q(1, 3));
    assert!(
        song.clips[1]
            .notes
            .iter()
            .any(|n| n.key == 65 && n.at == Quarters::whole(1))
    );
    assert_eq!(desk.screen.state.studio.start(), Quarters::ZERO);
}

#[test]
fn copying_two_sources_never_pastes_into_an_unseen_clip() {
    let mut desk = roll(Quarters::whole(1));
    desk.key(Key::Command('c'), Mods::CMD);
    desk.screen.state.show_notes(0, false);
    desk.screen.frame(0.1);
    desk.key(Key::Command('v'), Mods::CMD);
    times(&desk, &[Quarters::whole(1)]);
    assert!(desk.screen.state.studio.problem().is_some());
}

#[test]
fn pasting_a_chord_at_the_end_grows_both_sources_and_undo_clamps_the_cursor() {
    let mut song = pair(Quarters::whole(1));
    for i in 0..2 {
        song.clips[i].length = Quarters::whole(4);
    }
    let mut desk = Desk::with(song, (1100.0, 680.0));
    desk.click("Show Arrangement");
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Enter, Mods::NONE);
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Command('c'), Mods::CMD);
    desk.press("Note cursor", 32.0, 1);
    desk.key(Key::End, Mods::NONE);
    desk.key(Key::Command('v'), Mods::CMD);
    times(&desk, &[Quarters::whole(1), Quarters::whole(4)]);
    desk.key(Key::End, Mods::NONE);
    assert_eq!(desk.get("Note cursor").value, "3");
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.get("Note cursor").value, "2");
    times(&desk, &[Quarters::whole(1)]);
}

#[test]
fn one_clipboard_serves_the_two_editors() {
    let mut desk = Desk::with(pair(Quarters::whole(1)), (1100.0, 680.0));
    desk.click("Show Arrangement");
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Command('c'), Mods::CMD);
    desk.key(Key::Enter, Mods::NONE);
    desk.key(Key::Command('a'), Mods::CMD);
    desk.click("Note actions");
    assert!(desk.get("Paste at cursor").disabled);
    desk.click("Copy notes");
    assert!(desk.get("Clip actions").disabled);
    desk.click("Note actions");
    assert!(!desk.get("Paste at cursor").disabled);
}

#[test]
fn quantize_previews_half_the_distance_and_cancel_remembers_nothing() {
    let mut desk = roll(q(3, 5));
    desk.click("Clip grid");
    desk.click("1/8");
    desk.key(Key::Command('u'), SHIFT);
    assert!(desk.get("Quantize strength").focused);
    for _ in 0..10 {
        desk.key(Key::Left, Mods::NONE);
    }
    assert_eq!(desk.get("Quantize strength").value, "50%");
    times(&desk, &[q(3, 5)]);
    assert!(desk.screen.state.studio.undo_step().is_none());
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.find("Quantize strength").is_none());
    desk.key(Key::Command('u'), SHIFT);
    assert_eq!(desk.get("Quantize strength").value, "100%");
    for _ in 0..10 {
        desk.key(Key::Left, Mods::NONE);
    }
    desk.click("Apply quantize");
    times(&desk, &[q(11, 20)]);
    desk.key(Key::Command('z'), Mods::CMD);
    times(&desk, &[q(3, 5)]);
    desk.key(Key::Command('u'), Mods::CMD);
    times(&desk, &[q(11, 20)]);
}

#[test]
fn swing_has_an_exact_two_to_one_stop_and_leaves_triplets_alone() {
    let mut desk = roll(q(3, 5));
    desk.click("Clip grid");
    desk.click("1/8");
    desk.click("Note actions");
    desk.click("Quantize settings");
    desk.key(Key::Tab, Mods::NONE);
    assert!(desk.get("Swing").focused);
    for _ in 0..17 {
        desk.key(Key::Right, Mods::NONE);
    }
    assert_eq!(desk.get("Swing").value, "66⅔%");
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(desk.get("Swing").value, "67%");
    desk.key(Key::Left, Mods::NONE);
    desk.click("Apply quantize");
    times(&desk, &[q(2, 3)]);
    desk.key(Key::Command('z'), Mods::CMD);
    desk.click("Clip grid");
    desk.click("1/8 triplet");
    desk.key(Key::Command('u'), SHIFT);
    assert!(desk.get("Swing").disabled);
    desk.click("Apply quantize");
    times(&desk, &[q(2, 3)]);
}

#[test]
fn the_preview_leaves_the_first_bar_visible_even_in_a_short_window() {
    let mut desk = Desk::with(pair(q(3, 5)), (840.0, 320.0));
    desk.screen.update(|window, _| window.show_notes(0, true));
    desk.screen.frame(0.1);
    let x = desk.get("Note cursor").bounds[0];
    desk.key(Key::Command('u'), SHIFT);
    let [left, top, width, height] = desk.get("Quantize notes").bounds;
    assert!(left >= x + 4.0 * 88.0, "preview covers the notes at {left}");
    assert!(left + width <= 840.0 && top >= 0.0 && top + height <= 320.0);
    desk.key(Key::Left, Mods::SHIFT);
    assert_eq!(desk.get("Quantize strength").value, "99%");
    desk.key(Key::Home, Mods::NONE);
    assert_eq!(desk.get("Quantize strength").value, "0%");
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.screen.state.studio.undo_step().is_none());
    times(&desk, &[q(3, 5)]);
}

#[test]
fn a_launcher_hidden_behind_the_roll_has_no_invisible_targets() {
    let mut desk = Desk::with(pair(q(3, 5)), (1064.0, 320.0));
    desk.screen.update(|window, _| window.show_notes(0, true));
    desk.screen.frame(0.1);
    desk.get("Note cursor");
    assert!(desk.find("Bass, Long").is_none());
    assert!(desk.find("Mute Bass").is_none());
}

#[test]
fn the_strength_slider_accepts_pointer_and_reader_steps_without_committing() {
    let mut desk = roll(q(3, 5));
    desk.key(Key::Command('u'), SHIFT);
    let [_, _, width, _] = desk.get("Quantize strength").bounds;
    desk.press("Quantize strength", width / 2.0, 1);
    assert_eq!(desk.get("Quantize strength").value, "50%");
    assert!(
        desk.screen
            .accessibility_action_by_role(
                "slider",
                "Quantize strength",
                rune::a11y::Action::Increment,
                None
            )
            .unwrap()
    );
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Quantize strength").value, "55%");
    times(&desk, &[q(3, 5)]);
    desk.key(Key::Command('z'), Mods::CMD);
    assert!(desk.find("Quantize strength").is_none());
    times(&desk, &[q(3, 5)]);
}

#[test]
fn note_menu_arrows_skip_unavailable_actions_and_cancel_leaves_the_selection() {
    let mut desk = roll(q(3, 5));
    desk.click("Note actions");
    assert!(desk.get("Quantize notes").focused);
    desk.key(Key::Up, Mods::NONE);
    assert!(desk.get("Delete notes").focused);
    desk.key(Key::Up, Mods::NONE);
    assert!(desk.get("Cut notes").focused);
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.find("Cut notes").is_none());
    desk.key(Key::Command('u'), Mods::CMD);
    times(&desk, &[q(1, 2)]);
}
