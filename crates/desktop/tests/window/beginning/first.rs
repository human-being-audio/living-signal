//! The same clip from the first press to a sounding slot or a placement.

use super::{CMD, Desk};
use desktop::jam;
use rune::{Key, Mods};
use studio::Command;
use timing::Quarters;

const ROLL: &str = "Notes of Clip 1";
const SLOT: &str = "Track 1, Clip 1";
const SMALL: (f32, f32) = (1_064.0, 320.0);
const LARGE: (f32, f32) = (1_280.0, 760.0);

#[test]
fn a_new_song_does_not_inherit_the_edit_or_mapping_mode_of_the_last_one() {
    for mode in ["Edit", "Map"] {
        let mut desk = Desk::with(jam(), LARGE);
        desk.click(mode);
        assert!(desk.get(mode).checked);
        if mode == "Map" {
            desk.click("Play");
            assert!(desk.screen.state.studio.learning().is_some());
        }
        desk.begin_anew();
        assert!(desk.get("New clip").focused);
        assert!(!desk.get(mode).checked);
        assert_eq!(desk.screen.state.studio.learning(), None);
        assert!(desk.current().can_begin_clip());
        assert!(desk.get("Undo").disabled);
    }
}

#[test]
fn leaving_after_drawing_with_the_pointer_keeps_the_keys_in_the_song() {
    let mut desk = empty_roll(LARGE);
    let (left, y, step) = middle_c(&desk);
    desk.pull((left + 4.5 * step, y), (0.0, 0.0));
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.get(ROLL).focused);
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.get(SLOT).focused);
    assert_eq!(desk.current().clips[0].notes.len(), 1);
}

#[test]
fn typing_a_clip_name_never_writes_a_note_and_redo_returns_the_same_clip() {
    let mut desk = empty_roll(LARGE);
    let id = desk.current().clips[0].id;
    desk.click("Rename Clip 1");
    desk.letters("Low");
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.current().clips[0].name, "Low");
    assert_eq!(desk.current().clips[0].notes, []);
    desk.click("Undo");
    desk.click("Undo");
    assert!(desk.current().can_begin_clip());
    desk.click("Redo");
    assert_eq!(desk.current().clips.len(), 1);
    assert_eq!(desk.current().clips[0].id, id);
    assert_eq!(desk.screen.state.studio.slot(0, 0), project::Slot::Clip(0));
    assert!(desk.find("New clip").is_none());
}

#[test]
fn a_new_song_has_the_same_first_key_from_the_menu_and_after_a_stop() {
    for playing in [true, false] {
        let mut desk = Desk::with(jam(), SMALL);
        if playing {
            desk.click("Play");
            desk.wait(12_000);
        }
        desk.click("Project");
        desk.click("New");
        if playing {
            desk.wait(9_600);
        }
        assert!(desk.get("New clip").focused);
        desk.key(Key::Enter, Mods::NONE);
        assert!(desk.get(ROLL).focused);
        assert_eq!(desk.current().clips[0].notes, []);
    }
}

#[test]
fn accessibility_actions_follow_the_same_route_as_a_press() {
    use rune::a11y::Action;
    let mut desk = Desk::with(project::Project::default(), LARGE);
    assert!(desk.get("New clip").focused);
    for name in [
        "New clip",
        "One step later",
        "One semitone higher",
        "Add note",
        "One step longer",
    ] {
        assert!(
            desk.screen
                .accessibility_action_by_role("button", name, Action::Click, None)
                .expect("a named button"),
            "{name}"
        );
        desk.screen.frame(0.0);
        assert!(desk.get(ROLL).focused, "{name}");
    }
    let note = &desk.current().clips[0].notes[0];
    assert_eq!(note.key, 61);
    assert_eq!(note.at.ratio(), (1, 4));
    assert_eq!(note.length.ratio(), (1, 2));
    assert_eq!(desk.get(ROLL).value, "C#3 at 1.1.2, 1/2 beat");
}

fn empty_roll(size: (f32, f32)) -> Desk {
    let mut desk = Desk::with(jam(), size);
    desk.begin_anew();
    desk.click("New clip");
    desk
}

#[test]
fn the_launch_button_goes_away_if_the_source_is_removed() {
    let mut desk = empty_roll(LARGE);
    desk.screen
        .state
        .act(Command::Edit(project::Edit::RemoveScene(0)));
    desk.screen.frame(0.0);
    assert!(desk.find(SLOT).is_none());
    assert!(desk.find(ROLL).is_none());
    assert!(desk.find("Add note").is_none());
    desk.click("Undo");
    assert!(desk.find(SLOT).is_some());
    assert_eq!(desk.first_problem(), None);
}

/// The first bar fills the width after the 44 point keyboard. C3 is
/// in the middle of the rows, between the ruler and the velocity lane.
fn middle_c(desk: &Desk) -> (f32, f32, f32) {
    let [left, top, width, height] = desk.get(ROLL).bounds;
    let step = (width - 45.0) / 16.0;
    (left + 44.0, top + 24.0 + (height - 24.0 - 56.0) * 0.5, step)
}

#[test]
fn draw_at_beat_two_move_and_stretch_the_note_at_either_size() {
    for size in [SMALL, LARGE] {
        let mut desk = empty_roll(size);
        desk.screen.set_system_increased_contrast(size == SMALL);
        desk.screen.frame(0.0);
        let (left, y, step) = middle_c(&desk);
        let x = left + 4.5 * step;
        desk.screen.pointer_move(x, y);
        desk.screen.frame(0.0);
        assert_eq!(desk.current().clips[0].notes, []);
        assert!(desk.get("Add note").description.contains("at 1."));
        desk.pull((x, y), (0.0, 0.0));
        let drawn = &desk.current().clips[0].notes[0];
        assert_eq!(drawn.at, Quarters::whole(1));
        assert_eq!(drawn.key, 60);
        assert_eq!(drawn.length.ratio(), (1, 4));
        desk.pull((x, y), (step, -22.0));
        let moved = &desk.current().clips[0].notes[0];
        assert_eq!(moved.key, 61);
        assert_eq!(moved.at.ratio(), (5, 4));
        desk.pull((left + 6.0 * step - 2.0, y - 22.0), (step, 0.0));
        let longer = &desk.current().clips[0].notes[0];
        assert_eq!(longer.key, 61);
        assert_eq!(longer.length.ratio(), (1, 2));
        desk.click("One semitone higher");
        assert_eq!(desk.current().clips[0].notes[0].key, 62);
        for _ in 0..4 {
            desk.key(Key::Command('z'), CMD);
        }
        assert_eq!(desk.current().clips[0].notes, []);
        assert_eq!(desk.first_problem(), None);
    }
}

#[test]
fn escape_leaves_the_selection_then_returns_the_keys_to_the_real_slot() {
    let mut desk = empty_roll(SMALL);
    desk.key(Key::Enter, Mods::NONE);
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.get(ROLL).focused);
    assert!(desk.find("Select note").is_some());
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.current().clips[0].notes.len(), 1);
    desk.key(Key::Escape, Mods::NONE);
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.find(ROLL).is_none());
    assert!(desk.get(SLOT).focused);
    desk.key(Key::Enter, Mods::NONE);
    desk.wait(12_000);
    assert!(desk.screen.state.studio.is_playing());
    assert_eq!(desk.first_problem(), None);
}

#[test]
fn in_the_arrangement_the_first_clip_goes_at_start_and_focus_follows_it() {
    let mut desk = Desk::with(jam(), LARGE);
    desk.begin_anew();
    desk.click("Show Arrangement");
    desk.screen.state.act(Command::StartAt(Quarters::whole(8)));
    desk.click("New clip");
    assert!(desk.get(ROLL).focused);
    assert!(desk.current().scenes.is_empty());
    let placed = &desk.current().tracks[0].placements;
    assert_eq!(placed.len(), 1);
    assert_eq!(placed[0].at, Quarters::whole(8));
    assert_eq!(placed[0].clip, 0);
    assert_eq!(desk.current().clips[0].length, Quarters::whole(4));
    desk.click("Close notes");
    let focus = desk.all().into_iter().find(|(_, found)| found.focused);
    let (name, found) = focus.expect("the placement takes focus");
    assert!(name.contains("Clip 1"), "{name}");
    assert_eq!(found.role, "list-box-option");
    assert!(found.bounds[0] >= 0.0 && found.bounds[0] < LARGE.0);
    desk.key(Key::Command('z'), CMD);
    assert!(desk.get("New clip").focused);
    assert!(desk.current().can_begin_clip());
}

#[test]
fn changing_the_window_does_not_hide_the_active_pitch() {
    let mut desk = empty_roll(LARGE);
    let [_, _, bar, _] = desk.get("Note grid of Clip 1").bounds;
    assert!(
        (bar - 1003.0).abs() < 0.5,
        "bar on the very first frame: {bar}"
    );
    for _ in 0..5 {
        desk.key(Key::Up, Mods::NONE);
    }
    desk.key(Key::Enter, Mods::NONE);
    desk.screen.set_viewport(SMALL, 2.0);
    // A layout change is reported after the frame in which it occurs.
    desk.screen.frame(0.0);
    desk.screen.frame(0.0);
    let [_, y, _, height] = desk.get(&desk.notes()[0]).bounds;
    let [_, top, _, room] = desk.get(ROLL).bounds;
    assert!(
        y >= top + 24.0 && y + height <= top + room - 56.0,
        "{y} outside {top} + {room}"
    );
    assert!(desk.get(ROLL).focused);
    assert_eq!(desk.screen.state.studio.undo_name(), Some("Add notes"));
}

#[test]
fn launch_performs_the_bar_that_was_just_written_and_leaves_it_open() {
    let mut desk = empty_roll(LARGE);
    desk.click("Add note");
    let [x, y, w, h] = desk.get(SLOT).bounds;
    assert!(w >= 100.0 && h >= 30.0 && x >= 0.0 && y >= 0.0);
    assert_eq!(desk.get(SLOT).description, "Launch Clip 1");
    assert_eq!(desk.get(ROLL).value, "C3 at 1, 1/4 beat");
    assert!(!desk.screen.state.studio.is_playing());
    assert_eq!(desk.room.heard(), [] as [[f32; 2]; 0]);
    desk.click(SLOT);
    desk.wait(12_000);
    assert_eq!(desk.get(SLOT).value, "playing");
    assert!(
        desk.room
            .heard()
            .iter()
            .flatten()
            .any(|sample| sample.abs() > 0.01)
    );
    assert!(desk.find(ROLL).is_some());
    desk.letter(" ");
    desk.wait(12_000);
    assert!(!desk.screen.state.studio.is_playing());
    assert_eq!(desk.first_problem(), None);
}

#[test]
fn the_grid_moves_the_entry_point_and_sets_the_duration_before_drawing() {
    let mut desk = empty_roll(SMALL);
    desk.click("Clip grid");
    desk.click("1/8 triplet");
    desk.click("One step later");
    desk.click("One step longer");
    desk.click("One semitone lower");
    assert!(desk.get(ROLL).focused);
    assert!(desk.get(ROLL).value.starts_with("B2 at 1.1 + 1/3 beat"));
    assert_eq!(desk.screen.state.studio.undo_name(), Some("New clip"));
    desk.key(Key::Enter, Mods::NONE);
    let note = &desk.current().clips[0].notes[0];
    assert_eq!(note.at.ratio(), (1, 3));
    assert_eq!(note.length.ratio(), (2, 3));
    assert_eq!(note.key, 59);
    desk.click("Clear note selection");
    desk.click("Select note");
    assert_eq!(desk.current().clips[0].notes.len(), 1);
    assert!(desk.get(&desk.notes()[0]).selected);
    desk.click("One step shorter");
    assert_eq!(desk.current().clips[0].notes[0].length.ratio(), (1, 3));
}

#[test]
fn the_last_step_says_and_shows_how_much_of_the_note_will_fit() {
    let mut desk = empty_roll(SMALL);
    desk.click("One step longer");
    for _ in 0..15 {
        desk.key(Key::Right, Mods::NONE);
    }
    assert_eq!(desk.get(ROLL).value, "C3 at 1.4.4, 1/4 beat");
    desk.key(Key::Left, Mods::NONE);
    assert_eq!(desk.get(ROLL).value, "C3 at 1.4.3, 1/2 beat");
    desk.key(Key::Right, Mods::NONE);
    desk.key(Key::Enter, Mods::NONE);
    let note = &desk.current().clips[0].notes[0];
    assert_eq!(note.at.ratio(), (15, 4));
    assert_eq!(note.length.ratio(), (1, 4));
}

#[test]
fn zoomed_in_the_whole_step_stays_in_view_as_the_keys_reach_the_last_beat() {
    let mut desk = empty_roll(LARGE);
    desk.click("Zoom in on clip");
    desk.click("One step later");
    for _ in 1..15 {
        desk.key(Key::Right, Mods::NONE);
    }
    desk.key(Key::Enter, Mods::NONE);
    let [x, _, w, _] = desk.get(&desk.notes()[0]).bounds;
    let [left, _, width, _] = desk.get(ROLL).bounds;
    assert!(w > 80.0);
    assert!(
        x >= left && x + w <= left + width,
        "note at {x} with width {w}"
    );
}

#[test]
fn fitting_survives_a_new_length_undo_and_manual_zoom() {
    let mut desk = empty_roll(SMALL);
    let width = |desk: &Desk| desk.get("Note grid of Clip 1").bounds[2];
    let bar = width(&desk);
    assert!(desk.get("Fit clip").checked);
    desk.click("One bar longer");
    assert_eq!(desk.current().clips[0].length, Quarters::whole(8));
    assert!((width(&desk) - bar).abs() < 1.0);
    desk.click("Zoom in on clip");
    assert!(!desk.get("Fit clip").checked);
    assert!(width(&desk) > bar * 1.2);
    desk.click("Fit clip");
    assert!(desk.get(ROLL).focused);
    assert!((width(&desk) - bar).abs() < 1.0);
    desk.click("Undo");
    assert_eq!(desk.current().clips[0].length, Quarters::whole(4));
    assert!((width(&desk) - bar).abs() < 1.0);
    desk.click("Undo");
    assert!(desk.get("New clip").focused);
    assert_eq!(desk.first_problem(), None);
}

#[test]
fn the_first_edit_keeps_every_control_on_screen_and_apart() {
    for size in [
        SMALL,
        (1_064.0, 556.0),
        (1_100.0, 640.0),
        (1_200.0, 672.0),
        LARGE,
    ] {
        let desk = empty_roll(size);
        let controls: Vec<_> = desk
            .all()
            .into_iter()
            .filter(|(_, item)| matches!(item.role.as_str(), "button" | "slider" | "radio-button"))
            .collect();
        for label in [
            "Play",
            "Metronome",
            "Tempo",
            SLOT,
            "Add note",
            "Velocity",
            "Fit clip",
            "Close notes",
        ] {
            assert!(
                controls.iter().any(|(name, _)| name == label),
                "{size:?} lost {label}"
            );
        }
        for (i, (name, item)) in controls.iter().enumerate() {
            let [x, y, w, h] = item.bounds;
            assert!(
                w >= 24.0 && h >= 24.0,
                "{name} is only {w} by {h} at {size:?}"
            );
            assert!(
                x >= 0.0 && y >= 0.0 && x + w <= size.0 && y + h <= size.1,
                "{name} outside {size:?} at {:?}",
                item.bounds
            );
            for (other, neighbor) in &controls[..i] {
                let [left, top, width, height] = neighbor.bounds;
                assert!(
                    x + w <= left || x >= left + width || y + h <= top || y >= top + height,
                    "{name} overlaps {other} at {size:?}"
                );
            }
        }
    }
}

#[test]
fn a_small_window_keeps_the_whole_bar_and_both_mix_meters() {
    for size in [
        SMALL,
        (1_100.0, 640.0),
        (1_200.0, 640.0),
        LARGE,
        (1_440.0, 800.0),
    ] {
        let desk = empty_roll(size);
        let [left, _, width, _] = desk
            .all()
            .into_iter()
            .find(|(name, item)| name == "Position" && item.role == "timer")
            .unwrap()
            .1
            .bounds;
        let (mix, _) = desk.screen.find("mix-picture").unwrap();
        let (level, _) = desk.screen.find("mix-stereo").unwrap();
        let tempo = desk.get("Tempo").bounds[0];
        assert!(
            level + 4.5 <= tempo,
            "{size:?}: meter at {level}, tempo at {tempo}"
        );
        assert!(mix > left + width && mix < level, "{size:?}: mix at {mix}");
        // The centre of the waveform is halfway from the clock to the
        // stereo pair, even while the space between them contracts.
        assert!(
            (mix - (left + width).midpoint(level - 8.5)).abs() < 1.0,
            "{size:?}: picture at {mix}, clock ends at {}, meter at {level}",
            left + width
        );
    }
}

#[test]
fn a_shorter_window_keeps_the_selected_lane_and_its_keyboard_focus() {
    let mut desk = empty_roll(LARGE);
    desk.key(Key::Enter, Mods::NONE);
    desk.click("Show Chance");
    let check = |desk: &Desk| {
        desk.all()
            .into_iter()
            .find(|(name, on)| name == "Chance" && on.role == "slider")
            .unwrap()
            .1
    };
    assert!(check(&desk).focused);
    desk.letters("4");
    for height in [672.0, 671.0, 612.0, 611.0, 556.0, 555.0, 320.0, 760.0] {
        desk.screen.set_viewport((SMALL.0, height), 2.0);
        desk.screen.frame(0.0);
        desk.screen.frame(0.0);
        let slider = check(&desk);
        let [x, y, w, h] = slider.bounds;
        assert!(slider.focused, "lost Chance at {height}");
        assert_eq!(slider.value, "4", "lost the first digit at {height}");
        assert!(x >= 0.0 && x + w <= SMALL.0 && y >= 0.0 && y + h <= height);
        assert!(desk.get("Show Chance").checked);
        assert!(desk.get(&desk.notes()[0]).selected);
        let [_, top, _, tall] = desk.get("Clear note selection").bounds;
        let [_, bottom, _, _] = desk.get("Show Velocity").bounds;
        assert!(
            top + tall <= bottom,
            "selection covers Velocity at {height}"
        );
    }
    desk.letters("3");
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.current().clips[0].notes[0].chance, 430);
}

#[test]
fn pull_the_dial_or_type_the_same_note_value_and_undo() {
    let mut desk = empty_roll(LARGE);
    desk.key(Key::Enter, Mods::NONE);
    let value = |desk: &Desk| {
        desk.all()
            .into_iter()
            .find(|(name, on)| name == "Velocity" && on.role == "slider")
            .unwrap()
            .1
    };
    assert_eq!(value(&desk).value, "80%");
    let [x, y, _, height] = value(&desk).bounds;
    let at = (x + 40.0, y + height / 2.0);
    desk.pull(at, (0.0, 28.0));
    assert_eq!(value(&desk).value, "55%");
    desk.click("Undo");
    assert_eq!(value(&desk).value, "80%");
    desk.pull(at, (-28.0, 0.0));
    assert_eq!(value(&desk).value, "55%");
    desk.letters("31");
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(value(&desk).value, "31%");
    assert_eq!(desk.current().clips[0].notes.len(), 1);
}
