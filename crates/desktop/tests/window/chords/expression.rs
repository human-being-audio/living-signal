//! Change how the selected notes start and finish without moving them.

use touch::{Tuning, Velocity};

use super::{Action, Desk, Key, LOW, Mods, Project, UNISON, UP, pair, roll, select_both};

fn phrase() -> Project {
    let mut song = pair(false);
    for (clip, pitch, end) in [(0, -8_388_608, 16_384), (1, 16_777_216, 49_151)] {
        let n = &mut song.clips[clip].notes[0];
        n.tuning = Tuning::new(pitch);
        n.release = Velocity::new(end);
    }
    song
}

fn raw(desk: &Desk) -> [(i32, u16, u16); 2] {
    let song = desk.screen.state.studio.project();
    [0, 1].map(|clip| {
        let n = &song.clips[clip].notes[0];
        (n.tuning.get(), n.release.get(), n.velocity.get())
    })
}

fn type_into(desk: &mut Desk, text: &str) {
    desk.letters(text);
    desk.key(Key::Enter, Mods::NONE);
}

#[test]
fn either_cap_at_one_start_can_be_pulled_past_the_other() {
    // Two tracks in unison. At 25% and 75% their caps sit 42 and 17 points down.
    let mut desk = roll(pair(true));
    let before = desk.screen.state.studio.project().clone();
    let [x, y, _, _] = desk.get(&format!("Velocity of {UP}")).bounds;
    for (name, down, travel, value, bits) in [
        (UNISON, 17.0, 30.0, "15%", [16_384, 9_830]),
        (UP, 42.0, -30.0, "85%", [55_705, 49_151]),
    ] {
        desk.screen.pointer_down(x + 6.0, y + down);
        desk.screen.frame(0.0);
        assert!(desk.get(name).selected, "{name}");
        assert!(desk.get("Velocity").focused);
        desk.screen.pointer_move(x + 6.0, y + down + travel);
        desk.screen.frame(0.0);
        assert_eq!(desk.get("Velocity").value, value);
        assert_eq!(desk.screen.state.studio.project(), &before);
        desk.screen.pointer_up(x + 6.0, y + down + travel);
        desk.screen.frame(0.0);
        assert_eq!(raw(&desk).map(|note| note.2), bits);
        desk.key(Key::Command('z'), Mods::CMD);
        assert_eq!(desk.screen.state.studio.project(), &before);
    }
}

#[test]
fn touching_two_close_caps_in_succession_does_not_reset_the_second() {
    let mut song = pair(false);
    song.clips[0].notes[0].velocity = Velocity::new(32_768);
    song.clips[1].notes[0].velocity = Velocity::new(36_700);
    let mut desk = roll(song);
    let before = raw(&desk);
    let [x, y, _, _] = desk.get(&format!("Velocity of {UP}")).bounds;
    for (down, name) in [(29.5, UP), (26.5, LOW)] {
        desk.screen.pointer_down(x + 6.0, y + down);
        desk.screen.pointer_up(x + 6.0, y + down);
        desk.screen.frame(0.0);
        assert!(desk.get(name).selected, "{name}");
    }
    assert_eq!(raw(&desk), before);

    // Two presses on the same cap still reset it.
    desk.screen.frame(1.0);
    for _ in 0..2 {
        desk.screen.pointer_down(x + 6.0, y + 26.5);
        desk.screen.pointer_up(x + 6.0, y + 26.5);
    }
    desk.screen.frame(0.0);
    assert_eq!(raw(&desk).map(|note| note.2), [32_768, 52_428]);
}

#[test]
fn the_visible_edge_of_a_nearby_cap_is_not_the_previous_notes_grip() {
    let mut song = pair(false);
    song.clips[1].notes[0].at = timing::Quarters::new(3, 32).unwrap();
    song.clips[1].notes[0].velocity = Velocity::new(16_384);
    let mut desk = roll(song);
    let [x, y, _, _] = desk.get(&format!("Velocity of {UP}")).bounds;
    // The two starts are 8.25 points apart. The first grip extends past its cap.
    desk.pull((x + 10.0, y + 42.0), (0.0, -5.0));
    assert_eq!(raw(&desk).map(|note| note.2), [16_384, 22_937]);
}

#[test]
fn a_zero_release_is_reachable_under_another_key_of_the_same_chord() {
    let mut song = pair(false);
    let mut third = song.clips[0].notes[0].clone();
    third.key = 64;
    third.release = Velocity::new(u16::MAX);
    song.clips[0].notes.push(third);
    let mut desk = roll(song);
    desk.click("Show Release");
    let [x, y, _, _] = desk.get(&format!("Release of {UP}")).bounds;
    desk.pull((x + 6.0, y + 54.0), (0.0, -10.0));
    let notes = &desk.screen.state.studio.project().clips[0].notes;
    assert_eq!(notes[0].release.get(), 13_107);
    assert_eq!(notes[1].release.get(), u16::MAX);
    assert!(desk.get(UP).selected);
}

#[test]
fn coincident_caps_leave_the_active_clip_in_front_and_the_reader_can_step_either() {
    let mut desk = roll(pair(false));
    desk.click("Show Tuning");
    let pin = format!("Tuning of {LOW}");
    let [x, y, _, _] = desk.get(&pin).bounds;
    desk.pull((x + 6.0, y + 28.0), (0.0, -5.0));
    assert_eq!(desk.get("Tuning").value, "+20 ct");
    assert!(desk.get(UP).selected && !desk.get(LOW).selected);
    desk.key(Key::Command('z'), Mods::CMD);
    assert!(
        desk.screen
            .accessibility_action_by_role("slider", &pin, Action::Increment, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    assert_eq!(desk.get(&pin).value, "+1 ct");
    assert!(desk.get(LOW).selected && !desk.get(UP).selected);
}

#[test]
fn a_second_cap_picks_the_note_past_the_limit_on_either_side_of_center() {
    for (side, down, pull) in [(1, 7.75, 12.5), (-1, 47.75, -12.5)] {
        // The leading caps of one and two semitones coincide. Only the
        // note in the back has a second cap, five points closer to zero.
        let mut song = pair(false);
        song.clips[0].notes[0].tuning = Tuning::new(side * 33_554_432);
        song.clips[1].notes[0].tuning = Tuning::new(side * 67_108_864);
        let mut desk = roll(song);
        desk.click("Show Tuning");
        let [x, y, _, _] = desk.get(&format!("Tuning of {UP}")).bounds;
        desk.pull((x + 6.0, y + down), (0.0, pull));
        assert!(desk.get(LOW).selected);
        assert_eq!(
            raw(&desk).map(|note| note.0),
            [side * 33_554_432, side * 50_331_648]
        );
    }
}

#[test]
fn one_typed_tuning_changes_both_sources_and_nothing_else() {
    let mut desk = roll(phrase());
    select_both(&mut desk);
    let before = desk.screen.state.studio.project().clone();
    let step = desk.screen.state.studio.undo_step();
    assert!(desk.get("Show Velocity").checked);
    desk.click("Show Tuning");
    assert!(desk.get("Show Tuning").checked);
    assert!(!desk.get("Show Velocity").checked);
    assert_eq!(desk.get("Tuning").role, "slider");
    assert!(desk.get("Tuning").focused);
    assert_eq!(desk.get("Tuning").value, "-25 ct–+50 ct");
    assert_eq!(desk.get(&format!("Tuning of {UP}")).value, "-25 ct");
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    desk.letters("-12.5");
    assert_eq!(desk.get("Tuning").value, "-12.5");
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.get("Tuning").value, "-12.5 ct");
    assert_eq!(
        raw(&desk),
        [(-4_194_304, 16_384, 16_384), (-4_194_304, 49_151, 49_151)]
    );
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert_eq!(desk.get("Tuning").value, "-25 ct–+50 ct");
    assert!(desk.get(UP).selected && desk.get(LOW).selected);
}

#[test]
fn a_tuning_pin_moves_the_group_through_the_center_and_can_be_cancelled() {
    let mut desk = roll(phrase());
    select_both(&mut desk);
    desk.click("Show Tuning");
    let before = desk.screen.state.studio.project().clone();
    let pin = format!("Tuning of {LOW}");
    let (x, y) = desk.spot(&pin, 4.0);
    desk.screen.pointer_down(x, y);
    desk.screen.pointer_move(x, y - 12.5);
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Tuning").value, "+25 ct–+100 ct");
    assert_eq!(desk.get(&pin).value, "+100 ct");
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.screen.cancel_pointer();
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Tuning").value, "-25 ct–+50 ct");
    desk.pull((x, y), (0.0, 12.5));
    assert_eq!(
        raw(&desk),
        [(-25_165_824, 16_384, 16_384), (0, 49_151, 49_151)]
    );
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn a_release_can_reach_zero_and_a_reader_can_adjust_the_selection() {
    let mut desk = roll(phrase());
    select_both(&mut desk);
    let change = |desk: &mut Desk, role: &str, name: &str, action| {
        assert!(
            desk.screen
                .accessibility_action_by_role(role, name, action, None)
                .unwrap(),
            "{name}"
        );
        desk.screen.frame(0.0);
    };
    change(&mut desk, "radio", "Show Release", Action::Click);
    assert_eq!(desk.get("Release").value, "25%–75%");
    change(&mut desk, "slider", "Release", Action::Increment);
    assert_eq!(desk.get("Release").value, "26%–76%");
    let release = format!("Release of {LOW}");
    change(&mut desk, "slider", &release, Action::Decrement);
    assert_eq!(desk.get("Release").value, "25%–75%");
    desk.pull(desk.spot(&release, 4.0), (0.0, 55.0));
    assert_eq!(
        raw(&desk),
        [(-8_388_608, 0, 16_384), (16_777_216, 32_767, 49_151)]
    );
    desk.press("Release", 30.0, 2);
    assert_eq!(desk.get("Release").value, "0%");
    assert_eq!(
        raw(&desk),
        [(-8_388_608, 0, 16_384), (16_777_216, 0, 49_151)]
    );
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.get("Release").value, "0%–50%");
    desk.click("Show Velocity");
    assert_eq!(desk.get("Velocity").value, "25%–75%");
}

#[test]
fn keeping_precision_is_independent_of_how_many_digits_are_shown() {
    let mut song = phrase();
    song.clips[0].notes[0].tuning = Tuning::new(1);
    song.clips[0].notes[0].release = Velocity::new(1);
    let mut desk = roll(song);
    desk.click(UP);
    let step = desk.screen.state.studio.undo_step();
    desk.click("Show Tuning");
    let slider = desk.spot("Tuning", 12.0);
    desk.screen.pointer_down(slider.0, slider.1);
    desk.screen.pointer_move(slider.0 + 2.0, slider.1);
    desk.screen.pointer_move(slider.0, slider.1);
    desk.screen.pointer_up(slider.0, slider.1);
    desk.screen.frame(0.0);
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    assert_eq!(raw(&desk)[0], (1, 1, 16_384));
    desk.key(Key::Up, Mods::ALT);
    assert_eq!(raw(&desk)[0].0, 2);
    desk.key(Key::Down, Mods::ALT);
    assert_eq!(raw(&desk)[0].0, 1);
    type_into(&mut desk, "-0.000003");
    assert_eq!(raw(&desk)[0].0, -1);
    type_into(&mut desk, "+6400");
    assert_eq!(raw(&desk)[0].0, i32::MAX);
    type_into(&mut desk, "-6400");
    assert_eq!(raw(&desk)[0].0, i32::MIN);
    desk.click("Show Release");
    assert_eq!(raw(&desk)[0].1, 1);
    type_into(&mut desk, "50");
    assert_eq!(raw(&desk)[0], (i32::MIN, 32_768, 16_384));
    desk.key(Key::Down, Mods::ALT);
    assert_eq!(raw(&desk)[0].1, 32_767);
    desk.key(Key::Up, Mods::SHIFT);
    assert_eq!(desk.get("Release").value, "50.1%");
    assert_eq!(raw(&desk)[1], (16_777_216, 49_151, 49_151));
}

#[test]
fn typing_and_switching_lanes_cannot_move_or_delete_a_note() {
    let mut desk = roll(phrase());
    desk.click(UP);
    let before = desk.screen.state.studio.project().clone();
    desk.click("Show Tuning");
    desk.letters("-5");
    desk.click("Show Release");
    desk.key(Key::Backspace, Mods::NONE);
    assert_eq!(desk.get("Release").value, "25%");
    desk.letters("50.");
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(desk.get("Release").value, "25%");
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert!(desk.get(UP).selected);
}

#[test]
fn the_next_note_begins_with_the_settings_chosen_in_an_empty_roll() {
    let mut desk = Desk::with(desktop::jam(), (840.0, 320.0));
    desk.click("Edit");
    // In Edit the mixer leaves two scenes visible. Break is the third.
    desk.screen.wheel(200.0, 100.0, -48.0);
    desk.screen.frame(0.1);
    desk.click("New clip on Drums in Break");
    desk.get("Notes of Clip 1");
    let step = desk.screen.state.studio.undo_step();
    desk.click("Show Tuning");
    type_into(&mut desk, "-50");
    desk.click("Show Release");
    type_into(&mut desk, "40");
    desk.click("Show Chance");
    type_into(&mut desk, "37.5");
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    let [x, y, _, _] = desk.get("Notes of Clip 1").bounds;
    desk.pull((x + 55.0, y + 45.0), (0.0, 0.0));
    let clip = desk
        .screen
        .state
        .studio
        .project()
        .clips
        .iter()
        .find(|c| c.name == "Clip 1")
        .unwrap();
    assert_eq!(clip.notes.len(), 1);
    let n = &clip.notes[0];
    assert_eq!(n.chance, 375);
    assert_eq!(
        (n.tuning.get(), n.release.get(), n.velocity.get()),
        (-16_777_216, 26_214, 52_428)
    );
}

#[test]
fn all_four_lanes_and_zoom_fit_in_a_short_two_source_roll() {
    let mut desk = Desk::with(pair(false), (840.0, 320.0));
    desk.click("Show Arrangement");
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Enter, Mods::NONE);
    let [end, _, _, _] = desk.get("Close notes").bounds;
    for lane in ["Velocity", "Release", "Tuning", "Chance"] {
        desk.click(&format!("Show {lane}"));
        let [right, _, width, _] = desk.get("Zoom in on clip").bounds;
        assert!(
            right + width <= end,
            "{lane} zoom ends at {}. Close starts at {end}",
            right + width
        );
        assert!(desk.get(lane).focused);
    }
}

#[test]
fn keyboard_changes_the_active_lane_and_keeps_each_notes_original_pitch() {
    let mut desk = roll(phrase());
    select_both(&mut desk);
    desk.click("Show Tuning");
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Up, Mods::CMD);
    assert_eq!(desk.get("Tuning").value, "-20 ct–+55 ct");
    assert_eq!(
        raw(&desk),
        [(-6_710_886, 16_384, 16_384), (18_454_938, 49_151, 49_151)]
    );
    desk.key(Key::Down, Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.key(Key::Up, Mods::SHIFT);
    assert_eq!(desk.get("Tuning").value, "-24.9 ct–+50.1 ct");
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.press("Tuning", 20.0, 2);
    assert_eq!(desk.get("Tuning").value, "0 ct");
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn changing_the_focus_drops_an_unfinished_value() {
    let mut desk = roll(phrase());
    desk.click(UP);
    desk.click("Show Tuning");
    desk.letters("-4");
    assert_eq!(desk.get("Tuning").value, "-4");
    desk.click("Zoom in on clip");
    assert_eq!(desk.get("Tuning").value, "-25 ct");
    desk.press("Tuning", 40.0, 1);
    type_into(&mut desk, "+10.25");
    assert_eq!(raw(&desk)[0].0, 3_439_329);
}

#[test]
fn limits_move_the_whole_chord_and_undo_while_playing() {
    let mut desk = roll(phrase());
    desk.click("Play");
    select_both(&mut desk);
    let before = desk.screen.state.studio.project().clone();
    desk.click("Show Release");
    desk.key(Key::End, Mods::NONE);
    assert_eq!(
        raw(&desk),
        [(-8_388_608, 32_768, 16_384), (16_777_216, 65_535, 49_151)]
    );
    desk.key(Key::Home, Mods::NONE);
    assert_eq!(
        raw(&desk),
        [(-8_388_608, 0, 16_384), (16_777_216, 32_767, 49_151)]
    );
    desk.key(Key::Command('z'), Mods::CMD);
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.click("Show Tuning");
    desk.wait(32_768);
    assert!(desk.screen.state.studio.is_playing());
    assert_eq!(desk.screen.state.studio.problem(), None);
}

#[test]
fn tab_and_arrows_reach_the_lanes_without_moving_a_selection() {
    let mut desk = roll(phrase());
    select_both(&mut desk);
    let before = desk.screen.state.studio.project().clone();
    // From the fader go back to its group. Arrow keys move within it.
    desk.click("Velocity");
    desk.key(Key::Tab, Mods::SHIFT);
    assert!(desk.get("Show Chance").focused);
    desk.key(Key::Left, Mods::NONE);
    assert!(desk.get("Show Tuning").focused);
    desk.key(Key::Left, Mods::NONE);
    assert!(desk.get("Show Release").focused);
    assert!(desk.get("Show Release").checked);
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.get("Release").focused);
    assert_eq!(desk.screen.state.studio.project(), &before);
    type_into(&mut desk, "40");
    for (_, release, _) in raw(&desk) {
        assert_eq!(release, 26_214);
    }
}

fn soft_roll(bits: u16) -> Desk {
    let mut song = phrase();
    song.clips[0].notes[0].velocity = Velocity::new(bits);
    let mut desk = roll(Project::from_text(&song.to_text()).expect("a saved soft strike"));
    desk.click(UP);
    desk.click("Show Velocity");
    desk
}

#[test]
fn soft_strikes_stay_put_when_a_key_or_reader_asks_for_less() {
    for bits in [0, 1, 511, 512] {
        let mut desk = soft_roll(bits);
        let before = desk.screen.state.studio.undo_step();
        for mods in [Mods::NONE, Mods::SHIFT, Mods::ALT, Mods::CMD] {
            desk.key(Key::Down, mods);
            assert_eq!(raw(&desk)[0].2, bits);
        }
        desk.key(Key::Home, Mods::NONE);
        assert_eq!(raw(&desk)[0].2, bits);
        for name in ["Velocity", &format!("Velocity of {UP}")] {
            assert!(
                desk.screen
                    .accessibility_action_by_role("slider", name, Action::Decrement, None)
                    .unwrap()
            );
            desk.screen.frame(0.0);
            assert_eq!(raw(&desk)[0].2, bits);
        }
        assert_eq!(desk.screen.state.studio.undo_step(), before);
    }
}

#[test]
fn soft_strikes_stay_put_when_a_fader_or_pin_is_pulled_down() {
    let mut desk = soft_roll(1);
    let before = desk.screen.state.studio.undo_step();
    desk.pull(desk.spot("Velocity", 30.0), (-15.0, 0.0));
    assert_eq!(raw(&desk)[0].2, 1);
    let pin = format!("Velocity of {UP}");
    desk.pull(desk.spot(&pin, 4.0), (0.0, 10.0));
    assert_eq!(raw(&desk)[0].2, 1);
    assert_eq!(desk.screen.state.studio.undo_step(), before);
}

#[test]
fn soft_strikes_do_not_round_an_opposing_pull_into_an_increase() {
    let mut desk = soft_roll(511);
    desk.pull(desk.spot("Velocity", 30.0), (-0.1, 0.0));
    assert_eq!(raw(&desk)[0].2, 511);
}

#[test]
fn soft_strikes_can_lead_a_chord_without_losing_redo() {
    let mut song = phrase();
    song.clips[1].notes[0].velocity = Velocity::new(1);
    let mut desk = roll(song);
    select_both(&mut desk);
    desk.click("Show Velocity");
    desk.key(Key::Up, Mods::ALT);
    assert_eq!(raw(&desk).map(|n| n.2), [16_385, 2]);
    desk.key(Key::Command('z'), Mods::CMD);
    let step = desk.screen.state.studio.redo_step().unwrap();
    desk.click("Show Velocity");
    desk.key(Key::Home, Mods::NONE);
    assert_eq!(raw(&desk).map(|n| n.2), [16_384, 1]);
    desk.key(Key::Down, Mods::CMD);
    assert_eq!(raw(&desk).map(|n| n.2), [16_384, 1]);
    assert_eq!(desk.screen.state.studio.redo_step(), Some(step));
    desk.key(Key::Up, Mods::SHIFT);
    assert_eq!(raw(&desk).map(|n| n.2), [16_450, 67]);
}

#[test]
fn soft_strikes_still_obey_explicit_values_and_reset() {
    let mut desk = soft_roll(0);
    type_into(&mut desk, "0");
    assert_eq!(raw(&desk)[0].2, 512);
    desk.press("Velocity", 30.0, 2);
    assert_eq!(raw(&desk)[0].2, 52_428);
}

#[test]
fn soft_strikes_keep_the_remembered_value_with_nothing_selected() {
    let mut desk = soft_roll(0);
    desk.key(Key::Up, Mods::ALT);
    assert_eq!(raw(&desk)[0].2, 1);
    desk.key(Key::Escape, Mods::NONE);
    assert!(!desk.get(UP).selected);
    desk.click("Show Velocity");
    let step = desk.screen.state.studio.undo_step();
    desk.key(Key::Down, Mods::NONE);
    desk.key(Key::Home, Mods::NONE);
    desk.pull(desk.spot("Velocity", 30.0), (-15.0, 0.0));
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    let [x, y, _, _] = desk.get("Notes of Two step").bounds;
    desk.pull((x + 150.0, y + 45.0), (0.0, 0.0));
    let notes = &desk.screen.state.studio.project().clips[0].notes;
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[1].velocity, Velocity::new(1));
}

#[test]
fn chance_keeps_tenths_on_keys_pins_and_the_reader() {
    let mut desk = roll(phrase());
    select_both(&mut desk);
    let before = desk.screen.state.studio.project().clone();
    desk.click("Show Chance");
    assert_eq!(desk.get("Chance").value, "100%");
    type_into(&mut desk, "37.5");
    for name in [UP, LOW] {
        assert!(desk.get(&format!("{name}, chance 37.5%")).selected);
    }
    desk.key(Key::Down, Mods::ALT);
    assert_eq!(desk.get("Chance").value, "37.4%");
    desk.key(Key::Up, Mods::SHIFT);
    assert!(
        desk.screen
            .accessibility_action_by_role("slider", "Chance", Action::Increment, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    let pin = format!("Chance of {LOW}, chance 38.5%");
    assert_eq!(desk.get(&pin).value, "38.5%");
    desk.pull(desk.spot(&pin, 4.0), (0.0, 45.0));
    for clip in [0, 1] {
        assert_eq!(
            desk.screen.state.studio.project().clips[clip].notes[0].chance,
            0
        );
    }
    desk.click("Show Velocity");
    assert!(desk.get(&format!("{LOW}, chance 0%")).selected);
    desk.click("Show Chance");
    desk.press("Chance", 20.0, 2);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.get("Chance").value, "0%");
}

#[test]
fn two_clips_can_each_have_a_chord_with_one_draw_in_a_single_undo() {
    let mut song = phrase();
    for i in [0, 1] {
        let mut n = song.clips[i].notes[0].clone();
        n.key += 4;
        song.clips[i].notes.push(n);
    }
    let mut desk = roll(song);
    desk.key(Key::Command('a'), Mods::CMD);
    desk.click("Show Chance");
    type_into(&mut desk, "60");
    let before = desk.screen.state.studio.project().clone();
    desk.click("Note actions");
    for item in ["Quantize settings", "Copy groove", "Roll together"] {
        desk.key(Key::Down, Mods::NONE);
        assert!(desk.get(item).focused, "{item}");
    }
    desk.key(Key::Enter, Mods::NONE);
    for i in [0, 1] {
        let notes = &desk.screen.state.studio.project().clips[i].notes;
        assert!(notes[0].rolls_as.is_some());
        assert_eq!(notes[0].rolls_as, notes[1].rolls_as);
        assert_eq!(notes[1].chance, 600);
    }
    assert_eq!(
        desk.notes()
            .iter()
            .filter(|name| name.contains("chance 60%, roll group"))
            .count(),
        4
    );
    desk.click("Note actions");
    desk.click("Roll separately");
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.key(Key::Command('z'), Mods::CMD);
    assert!(
        desk.screen.state.studio.project().clips[1].notes[0]
            .rolls_as
            .is_some()
    );
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
}
