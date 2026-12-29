//! One clip can lend the other instruments its timing and accents.
use crate::Desk;
use project::{Note, Project};
use rune::{Key, Mods, a11y::Action};
use timing::Quarters;
use touch::Velocity;

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("an exact fraction")
}

fn song() -> Project {
    let mut song = desktop::jam();
    for (clip, key, at, velocity) in [
        (0, 60, q(1, 4), 13_107),
        (1, 65, q(1, 4), 26_214),
        (2, 64, q(5, 16), 52_428),
    ] {
        song.clips[clip].notes = vec![Note {
            at,
            key,
            velocity: Velocity::new(velocity),
            length: q(1, 8),
            ..Note::default()
        }];
    }
    song
}

fn select(desk: &mut Desk, clip: usize) {
    desk.screen
        .update(move |window, _| window.show_notes(clip, true));
    desk.screen.frame(0.1);
}

fn copied(size: (f32, f32)) -> Desk {
    let mut desk = Desk::with(song(), size);
    select(&mut desk, 2);
    desk.click("Note actions");
    assert!(desk.get("Apply groove").disabled);
    desk.click("Copy groove");
    desk.get("Apply copied groove");
    desk
}

fn both(desk: &Desk, at: Quarters, velocity: [u16; 2]) {
    let song = desk.screen.state.studio.project();
    for (i, value) in velocity.into_iter().enumerate() {
        let notes = &song.clips[i].notes;
        assert_eq!(notes.len(), 1);
        assert_eq!(
            (notes[0].at, notes[0].length, notes[0].velocity.get()),
            (at, q(1, 8), value)
        );
    }
}

#[test]
fn copy_one_rhythm_and_preview_two_clips_while_the_song_keeps_playing() {
    let mut desk = copied((1100.0, 680.0));
    let before = desk.screen.state.studio.project().clone();
    assert!(desk.screen.state.studio.undo_step().is_none());
    desk.click("Close notes");
    desk.click("Show Arrangement");
    desk.click("Play");
    desk.wait(4096);
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Enter, Mods::NONE);
    desk.key(Key::Command('a'), Mods::CMD);
    desk.click("Note actions");
    assert!(!desk.get("Apply groove").disabled);
    desk.click("Apply groove");
    assert!(desk.get("Groove timing").focused);
    assert_eq!(desk.get("Groove timing").value, "100%");
    assert_eq!(desk.get("Groove velocity").value, "0%");
    desk.get("2 of 2 notes change");
    for name in ["Groove timing", "Groove velocity"] {
        let [_, _, width, _] = desk.get(name).bounds;
        desk.press(name, width / 2.0, 1);
        assert_eq!(desk.get(name).value, "50%");
    }
    desk.wait(4096);
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert!(desk.screen.state.studio.is_playing());
    desk.click("Apply to notes");
    desk.wait(4096);
    both(&desk, q(9, 32), [26_214, 39_321]);
    let saved = desk.screen.state.studio.project();
    assert_eq!(saved.clips[2], before.clips[2]);
    assert_eq!(saved.tracks, before.tracks);
    assert!(desk.screen.state.studio.is_playing());
    assert_eq!(desk.screen.state.studio.problem(), None);
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert!(desk.screen.state.studio.undo_step().is_none());
    desk.key(
        Key::Command('z'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    both(&desk, q(9, 32), [26_214, 39_321]);
    desk.click("Apply copied groove");
    assert_eq!(desk.get("Groove timing").value, "50%");
    assert_eq!(desk.get("Groove velocity").value, "50%");
    desk.key(Key::Escape, Mods::NONE);
}

#[test]
fn the_source_grid_is_frozen_and_the_note_clipboard_has_its_own_life() {
    let mut desk = Desk::with(song(), (1100.0, 680.0));
    select(&mut desk, 2);
    desk.key(Key::Command('c'), Mods::CMD);
    desk.click("Note actions");
    desk.click("Copy groove");
    desk.key(Key::Command('x'), Mods::CMD);
    assert_eq!(
        desk.screen.state.studio.project().clips[2].notes,
        Vec::<Note>::new()
    );
    select(&mut desk, 0);
    desk.click("Clip grid");
    desk.click("1/4");
    desk.click("Apply copied groove");
    desk.get("Groove  ·  1/16");
    desk.key(Key::Enter, Mods::NONE);
    let target = &desk.screen.state.studio.project().clips[0].notes[0];
    assert_eq!((target.at, target.velocity.get()), (q(5, 16), 13_107));
    desk.key(Key::Command('v'), Mods::CMD);
    let notes = &desk.screen.state.studio.project().clips[0].notes;
    assert_eq!(notes.len(), 2);
    assert!(
        notes
            .iter()
            .any(|n| n.key == 64 && n.at == q(0, 1) && n.velocity.get() == 52_428)
    );
}

#[test]
fn keyboard_and_reader_can_borrow_just_the_velocity() {
    let mut desk = Desk::with(song(), (1100.0, 680.0));
    select(&mut desk, 2);
    desk.click("Note actions");
    for item in ["Quantize settings", "Copy groove"] {
        desk.key(Key::Down, Mods::NONE);
        assert!(desk.get(item).focused);
    }
    desk.key(Key::Enter, Mods::NONE);
    select(&mut desk, 0);
    desk.click("Note actions");
    for _ in 0..3 {
        desk.key(Key::Down, Mods::NONE);
    }
    assert!(desk.get("Apply groove").focused);
    desk.key(Key::Enter, Mods::NONE);
    desk.key(Key::Home, Mods::NONE);
    assert_eq!(desk.get("Groove timing").value, "0%");
    desk.get("No notes change");
    desk.key(Key::Tab, Mods::NONE);
    assert!(desk.get("Groove velocity").focused);
    assert!(
        desk.screen
            .accessibility_action_by_role("slider", "Groove velocity", Action::Increment, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Groove velocity").value, "5%");
    desk.key(Key::Right, Mods::SHIFT);
    assert_eq!(desk.get("Groove velocity").value, "6%");
    desk.key(Key::End, Mods::NONE);
    desk.get("One note changes");
    desk.key(Key::Enter, Mods::NONE);
    both(&desk, q(1, 4), [52_428, 26_214]);
}

#[test]
fn escape_undo_and_cancel_discard_the_preview_and_leave_quantize_alone() {
    let mut desk = copied((1100.0, 680.0));
    select(&mut desk, 1);
    let before = desk.screen.state.studio.project().clone();
    for how in 0..3 {
        desk.click("Apply copied groove");
        assert_eq!(desk.get("Groove timing").value, "100%");
        desk.key(Key::Left, Mods::NONE);
        assert_eq!(desk.get("Groove timing").value, "95%");
        match how {
            0 => desk.key(Key::Escape, Mods::NONE),
            1 => desk.key(Key::Command('z'), Mods::CMD),
            _ => desk.click("Cancel"),
        }
        assert!(desk.find("Groove timing").is_none());
        assert_eq!(desk.screen.state.studio.project(), &before);
        assert!(desk.screen.state.studio.undo_step().is_none());
    }
    desk.key(
        Key::Command('u'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    assert_eq!(desk.get("Quantize strength").value, "100%");
    assert_eq!(desk.get("Swing").value, "50% straight");
}

#[test]
fn the_pattern_and_the_first_bar_are_both_in_reach_in_a_short_window() {
    let mut desk = copied((840.0, 320.0));
    select(&mut desk, 0);
    let x = desk.get("Note cursor").bounds[0];
    desk.click("Apply copied groove");
    for item in [
        "Groove",
        "Groove pattern",
        "Groove timing",
        "Groove velocity",
        "Cancel",
        "Apply to notes",
    ] {
        let found = desk.get(item);
        let [left, top, width, height] = found.bounds;
        assert!(
            left >= x + 4.0 * 88.0 && left + width <= 840.0 && top >= 0.0 && top + height <= 320.0,
            "{item} {found:?}"
        );
    }
    let pattern = desk.get("Groove pattern");
    desk.get("1 of 16 steps");
    assert_eq!(pattern.value, "Step 2 of 16, 25% late, velocity 80%");
    assert!(pattern.description.contains("1/16 quarter late"));
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(
        desk.screen.state.studio.project().clips[0].notes[0].at,
        q(5, 16)
    );
}

#[test]
fn a_player_can_read_each_occupied_step_even_when_several_do_not_play() {
    let mut song = song();
    for (at, velocity) in [(q(0, 1), 13_107), (q(55, 16), 39_321)] {
        song.clips[2].notes.push(Note {
            at,
            key: 62,
            length: q(1, 16),
            velocity: Velocity::new(velocity),
            ..Note::default()
        });
    }
    let mut desk = Desk::with(song, (1100.0, 680.0));
    select(&mut desk, 2);
    desk.click("Note actions");
    desk.click("Copy groove");
    select(&mut desk, 0);
    desk.click("Apply copied groove");
    let name = "Groove pattern";
    desk.key(Key::Tab, Mods::SHIFT);
    let pattern = desk.get(name);
    assert!(pattern.focused);
    assert_eq!(pattern.value, "Step 1 of 16, on the grid, velocity 20%");
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(desk.get(name).value, "Step 2 of 16, 25% late, velocity 80%");
    assert!(
        desk.screen
            .accessibility_action_by_role("slider", name, Action::Increment, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    assert_eq!(
        desk.get(name).value,
        "Step 15 of 16, 25% early, velocity 60%"
    );
    desk.key(Key::Home, Mods::NONE);
    assert!(desk.get(name).value.starts_with("Step 1 "));
    desk.key(Key::End, Mods::NONE);
    assert!(desk.get(name).value.starts_with("Step 15 "));
    desk.press(name, 28.0, 1);
    assert!(desk.get(name).value.starts_with("Step 2 "));
    desk.click("Cancel");
    assert!(desk.screen.state.studio.undo_step().is_none());
    both(&desk, q(1, 4), [13_107, 26_214]);
}

#[test]
fn typed_percentages_change_the_preview_and_return_is_a_single_edit() {
    let mut desk = copied((1100.0, 680.0));
    select(&mut desk, 0);
    desk.click("Apply copied groove");
    desk.letters("38");
    desk.key(Key::Backspace, Mods::NONE);
    desk.letters("7");
    assert_eq!(desk.get("Groove timing").value, "37%");
    desk.key(Key::Tab, Mods::NONE);
    desk.letters("60");
    assert_eq!(desk.get("Groove velocity").value, "60%");
    both(&desk, q(1, 4), [13_107, 26_214]);
    desk.key(Key::Enter, Mods::NONE);
    let clips = &desk.screen.state.studio.project().clips;
    let note = &clips[0].notes[0];
    assert_eq!((note.at, note.velocity.get()), (q(437, 1600), 36_700));
    assert_eq!(clips[1].notes[0].at, q(1, 4));
    assert_eq!(clips[1].notes[0].velocity.get(), 26_214);
    desk.key(Key::Command('z'), Mods::CMD);
    assert!(desk.screen.state.studio.undo_step().is_none());
    both(&desk, q(1, 4), [13_107, 26_214]);
}

#[test]
fn a_pull_starts_at_the_amount_and_can_be_fine_cancelled_or_reset() {
    let mut desk = copied((1100.0, 680.0));
    select(&mut desk, 0);
    desk.click("Apply copied groove");
    let name = "Groove timing";
    let [x, y, w, h] = desk.get(name).bounds;
    let left = x + w * 0.25;
    let top = y + h * 0.5;
    desk.screen.pointer_down(left, top);
    desk.screen.frame(0.0);
    assert_eq!(desk.get(name).value, "100%");
    desk.screen.pointer_move(left - w * 0.30, top);
    desk.screen.frame(0.0);
    assert_eq!(desk.get(name).value, "70%");
    desk.screen.cancel_pointer();
    desk.screen.frame(0.0);
    assert_eq!(desk.get(name).value, "100%");
    desk.hold(Mods::SHIFT);
    desk.pull((left, top), (-w * 0.5, 0.0));
    desk.hold(Mods::NONE);
    assert_eq!(desk.get(name).value, "95%");
    desk.screen.frame(1.0);
    desk.press(name, w / 2.0, 2);
    assert_eq!(desk.get(name).value, "100%");
    desk.press("Groove velocity", w / 2.0, 2);
    assert_eq!(desk.get("Groove velocity").value, "0%");
    assert!(desk.screen.state.studio.undo_step().is_none());
}

#[test]
fn typing_swing_and_strength_keeps_the_triplet_between_66_and_67() {
    let mut desk = Desk::with(song(), (1100.0, 680.0));
    select(&mut desk, 2);
    desk.key(
        Key::Command('u'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    desk.letters("41");
    assert_eq!(desk.get("Quantize strength").value, "41%");
    desk.key(Key::Tab, Mods::NONE);
    desk.letters("67");
    assert_eq!(desk.get("Swing").value, "67%");
    desk.key(Key::Left, Mods::NONE);
    assert_eq!(desk.get("Swing").value, "66⅔%");
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.screen.state.studio.undo_step().is_none());
}

#[test]
fn an_unhandled_key_in_a_preview_cannot_delete_notes_or_launch_a_scene() {
    let mut desk = copied((1100.0, 680.0));
    select(&mut desk, 1);
    let before = desk.screen.state.studio.project().clone();
    for name in ["Apply copied groove", "Quantize settings"] {
        if name == "Quantize settings" {
            desk.click("Note actions");
        }
        desk.click(name);
        desk.key(Key::Tab, Mods::NONE);
        desk.key(Key::Tab, Mods::NONE);
        assert!(desk.get("Cancel").focused);
        desk.key(Key::Backspace, Mods::NONE);
        desk.key(Key::Delete, Mods::NONE);
        desk.letters("1");
        desk.wait(4096);
        assert_eq!(
            desk.screen.state.studio.project().clips[1].notes,
            before.clips[1].notes
        );
        assert!(!desk.screen.state.studio.is_playing());
        assert!(desk.screen.state.studio.undo_step().is_none());
        desk.key(Key::Escape, Mods::NONE);
    }
}

#[test]
fn an_incompatible_triplet_in_seven_eight_keeps_the_last_good_groove() {
    let mut song = song();
    song.meters = vec![project::MeterChange {
        bar: 0,
        beats: 7,
        unit: 8,
    }];
    let mut desk = Desk::with(song, (1100.0, 680.0));
    select(&mut desk, 2);
    desk.click("Note actions");
    desk.click("Copy groove");
    desk.click("Clip grid");
    desk.click("1/8 triplet");
    desk.click("Note actions");
    desk.click("Copy groove");
    assert_eq!(
        desk.screen.state.studio.problem(),
        Some("Choose a grid that divides the bar into whole steps")
    );
    assert!(desk.screen.state.studio.undo_step().is_none());
    select(&mut desk, 0);
    desk.click("Apply copied groove");
    desk.get("1 of 14 steps");
    desk.get("Groove  ·  1/16");
}

#[test]
fn zero_amounts_after_undo_keep_the_edit_available_for_redo() {
    let mut desk = copied((1100.0, 680.0));
    select(&mut desk, 0);
    desk.click("Apply copied groove");
    desk.key(Key::Enter, Mods::NONE);
    desk.key(Key::Command('z'), Mods::CMD);
    desk.click("Apply copied groove");
    desk.key(Key::Home, Mods::NONE);
    desk.get("No notes change");
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.screen.state.studio.undo_step().is_none());
    desk.key(
        Key::Command('z'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    assert_eq!(
        desk.screen.state.studio.project().clips[0].notes[0].at,
        q(5, 16)
    );
}
