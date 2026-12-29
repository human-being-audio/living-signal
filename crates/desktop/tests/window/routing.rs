//! Trace the same signal in both views without using a real audio device.
use crate::{Desk, jam};
use rune::{Key, Mods};

const ROUTES: &str = "Inputs and outputs";
const STRIP: &str = "Inputs and sends of Bass";

#[test]
fn revealing_the_signal_path_does_not_open_a_source_or_move_the_keys() {
    let mut d = Desk::with(jam(), (1100., 720.));
    d.click("Keys play Drums");
    d.click(ROUTES);
    assert!(d.get(ROUTES).checked);
    assert_eq!(d.get("MIDI input of Drums").value, "All inputs");
    assert_eq!(d.get("MIDI input of Bass").value, "Off");
    assert_eq!(d.get("Bass input").value, "No input");
    assert_eq!(d.get("Monitor Bass").value, "Off");
    d.click("Monitor Bass");
    assert_eq!(d.room.open_inputs(), 0);
    assert!(!d.get("Monitor Bass").checked);
    d.click("MIDI input of Bass");
    assert!(d.get("Keys play Bass").checked);
    assert_eq!(d.get("MIDI input of Drums").value, "Off");
    assert!(d.get("MIDI input of Bass").focused);
    d.key(Key::Enter, Mods::default());
    assert!(!d.get("Keys play Bass").checked);
    d.click(ROUTES);
    assert!(d.find("Bass input").is_none());
    assert!(d.find("Bass goes into").is_none());
}

#[test]
fn monitoring_is_explicit_and_hiding_the_rows_cannot_hide_a_live_input() {
    let mut d = Desk::with(jam(), (1100., 720.));
    d.click(ROUTES);
    d.click("Bass input");
    d.click("Room 1 and 2");
    d.wait(480);
    assert_eq!(d.room.open_inputs(), 1);
    assert!(!d.get("Monitor Bass").checked);
    d.click("Monitor Bass");
    d.wait(24_000);
    assert!(d.get("Monitor Bass").checked);
    assert!(d.get("Monitor Bass").value.contains("ms"));
    d.click(ROUTES);
    assert!(d.get("Bass input").value.contains("monitoring"));
    d.get("Listening");
    d.click("Show Arrangement");
    d.click(STRIP);
    assert!(d.get("Monitor Bass").checked);
    d.click("Monitor Bass");
    d.wait(480);
    assert!(!d.get("Monitor Bass").checked);
    assert_eq!(d.room.open_inputs(), 1);
    d.click("Bass input");
    d.click("No input");
    d.wait(480);
    assert_eq!(d.room.open_inputs(), 0);
    assert_eq!(d.get("Bass input").value, "No input");
}

#[test]
fn an_empty_sends_section_can_make_a_return_and_show_it_in_both_views() {
    let mut d = Desk::with(jam(), (1_250., 760.));
    d.click("Sends");
    assert!(d.get("Sends").checked);
    d.click("New return");
    let send = "Bass to Return 1";
    assert_eq!(d.get(send).value, "Nothing");
    let spot = d.spot(send, 1.);
    d.pull(spot, (118. / 66. * 48., 0.));
    assert_eq!(d.get(send).value, "−12.0 dB");
    d.click("Sends");
    assert!(d.find(send).is_none());
    d.click("Show Arrangement");
    d.click(STRIP);
    assert_eq!(d.get(send).value, "−12.0 dB");
    d.get("Bass chain");
    d.click("Undo");
    assert_eq!(d.get(send).value, "Nothing");
    d.click("Show Launcher");
    d.click("Sends");
    assert_eq!(d.get(send).value, "Nothing");
    assert!(d.find("Return 1 to Return 1").is_none());
}

#[test]
fn routing_from_arrangement_uses_the_same_feedback_rules_as_the_grid() {
    let mut d = Desk::arrangement();
    d.click(STRIP);
    assert_eq!(d.get("Bass goes into").value, "Mix");
    d.click("Bass goes into");
    assert_eq!(d.choices(), ["Mix", "New group"]);
    d.click("New group");
    d.click("Show Launcher");
    assert_eq!(d.get("Bass goes into").value, "Group 1");
    d.click("Undo");
    d.click(ROUTES);
    assert_eq!(d.get("Bass goes into").value, "Mix");
}

#[test]
fn the_strip_follows_one_track_and_never_duplicates_the_input_button() {
    let mut d = Desk::arrangement();
    d.click(STRIP);
    d.click("Bass input");
    d.click("Room 2");
    d.wait(480);
    let bass = |d: &Desk| d.all().iter().filter(|(n, _)| n == "Bass input").count();
    assert_eq!(bass(&d), 1);
    assert_eq!(d.get("Show Bass input").value, "Room 2");
    d.click("Show Bass input");
    d.get("Monitor");
    d.key(Key::Escape, Mods::NONE);
    assert_eq!(d.room.open_inputs(), 1);
    d.click("Inputs and sends of Drums");
    assert!(d.find("Show Bass input").is_none());
    assert_eq!(bass(&d), 1);
    assert!(d.find("Monitor Bass").is_none());
    assert_eq!(d.get("Monitor Drums").value, "Off");
    d.click("Inputs and sends of Drums");
    assert!(d.find("Monitor Drums").is_none());
    assert_eq!(d.get("Bass input").value, "Room 2");
    assert_eq!(d.room.open_inputs(), 1);
}

#[test]
fn the_requested_rows_scroll_into_a_short_launcher_above_open_devices() {
    let mut d = Desk::with(jam(), (1064., 320.));
    d.click("Devices of Bass");
    d.click(ROUTES);
    for _ in 0..12 {
        d.screen.frame(0.04);
    }
    let top = d.get(ROUTES).bounds[1] + d.get(ROUTES).bounds[3];
    let bottom = d.get("Bass chain").bounds[1];
    let visible = |d: &Desk, label: &str| {
        let [_, y, _, h] = d.get(label).bounds;
        assert!(
            y >= top && y + h <= bottom,
            "{label} at {y}..{} outside {top}..{bottom}",
            y + h
        );
    };
    visible(&d, "MIDI input of Bass");
    visible(&d, "Bass goes into");
    d.click("Sends");
    for _ in 0..12 {
        d.screen.frame(0.04);
    }
    visible(&d, "New return");
    d.click("New return");
    for _ in 0..12 {
        d.screen.frame(0.04);
    }
    visible(&d, "Bass to Return 1");
    visible(&d, "New return");
    assert!(d.get("New return").focused);
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn two_returns_and_the_last_of_sixty_four_tracks_keep_distinct_destinations() {
    use project::Edit;
    use rune::a11y::Action;
    let mut song = crate::crowd();
    assert_eq!(song.tracks.len(), 64);
    song.tracks[0].name = "Keys".into();
    song.tracks[63].name = "Keys".into();
    song.apply(&Edit::AddReturn);
    song.apply(&Edit::AddReturn);
    song.tracks[64].name = "Room".into();
    song.tracks[65].name = "Room".into();
    let mut d = Desk::with(song, (1064., 440.));
    d.click(ROUTES);
    let first = "Keys (track 1) to Room (track 65)";
    let last = "Keys (track 64) to Room (track 66)";
    assert_eq!(d.get(first).value, "Nothing");
    assert_eq!(d.get(last).value, "Nothing");
    let midi = "MIDI input of Keys (track 64)";
    assert!(
        d.screen
            .accessibility_action_by_role("button", midi, Action::Focus, None)
            .unwrap()
    );
    d.screen.frame(0.);
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.plays_on(), Some(63));
    assert!(d.get(midi).focused);
    assert!(
        d.screen
            .accessibility_action_by_role("slider", last, Action::Focus, None)
            .unwrap()
    );
    d.screen.frame(0.);
    d.key(Key::Up, Mods::NONE);
    let song = d.screen.state.studio.project();
    assert_eq!(song.tracks[63].sends.len(), 1);
    assert_eq!(song.tracks[63].sends[0].to, 65);
    assert_eq!(d.get(first).value, "Nothing");
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn the_arrangement_keeps_a_pre_fader_send_before_volume_and_blocks_feedback() {
    use project::Edit;
    let mut song = jam();
    song.apply(&Edit::AddReturn);
    song.apply(&Edit::Send {
        track: 1,
        to: 2,
        volume: Some(-15.),
        before_volume: true,
    });
    let mut d = Desk::with(song, (1100., 660.));
    d.click("Show Arrangement");
    d.click(STRIP);
    let send = "Bass to Return 1";
    let spot = d.spot(send, 1.);
    d.pull(spot, (118. / 66. * 5., 0.));
    assert_eq!(d.get(send).value, "−10.0 dB");
    let s = d.screen.state.studio.project().send(1, 2).unwrap();
    assert!(s.before_volume);
    d.click("Inputs and sends of Return 1");
    assert!(d.find("Return 1 to Return 1").is_none());
    d.click("Return 1 goes into");
    assert!(!d.choices().contains(&"Bass".to_string()));
    d.key(Key::Escape, Mods::NONE);
    d.click("Undo");
    assert_eq!(
        d.screen.state.studio.project().send(1, 2).unwrap().volume,
        -15.
    );
}

#[test]
fn the_track_menu_reveals_the_routes_without_firing_a_clip_or_taking_the_keys() {
    let mut d = Desk::with(jam(), (1100., 700.));
    d.click("Keys play Bass");
    let [x, y, width, height] = d.get("Keys play Drums").bounds;
    let (x, y) = (x + width / 2., y + height / 2.);
    d.screen.secondary_down(x, y);
    d.screen.secondary_up(x, y);
    d.screen.frame(0.);
    d.screen.frame(0.);
    d.click("Show inputs and sends");
    assert!(d.get(ROUTES).checked);
    assert!(d.get("Sends").checked);
    assert!(d.get("Keys play Bass").checked);
    assert_eq!(d.get("Drums input").value, "No input");
    assert!(!d.screen.state.studio.is_playing());
    assert_eq!(d.room.open_inputs(), 0);
    d.click("New return");
    d.click("Show Arrangement");
    d.click(STRIP);
    assert!(d.find("Bass to Return 1").is_some());
    d.click("New return");
    assert!(d.find("Bass to Return 2").is_some());
    d.click("Undo");
    assert!(d.find("Bass to Return 2").is_none());
}

#[test]
fn routing_and_sends_on_the_same_strip_fit_next_to_the_first_device() {
    let mut song = jam();
    song.apply(&project::Edit::AddReturn);
    let mut d = Desk::with(song, (1064., 640.));
    d.click("Show Arrangement");
    d.click(STRIP);
    let [x, y, width, height] = d.get("Signal path of Bass").bounds;
    let [left, _, _, _] = d.get("Bass 1").bounds;
    assert!(x + width <= left);
    for label in [
        "MIDI input of Bass",
        "Bass input",
        "Monitor Bass",
        "Bass goes into",
        "New return",
        "Bass to Return 1",
    ] {
        let [col, row, span, tall] = d.get(label).bounds;
        assert!(
            col >= x && col + span <= x + width && row >= y && row + tall <= y + height,
            "{label}"
        );
    }
}

#[test]
fn adding_the_first_return_keeps_the_keyboard_on_new_return_in_both_views() {
    use rune::a11y::Action;
    const ADD: &str = "New return";
    for arrangement in [false, true] {
        let mut d = Desk::with(jam(), (1064., 640.));
        d.click("Keys play Bass");
        if arrangement {
            d.click("Show Arrangement");
            d.click(STRIP);
        } else {
            d.click("Sends");
        }
        let before = d.screen.state.studio.project().clone();
        assert!(
            d.screen
                .accessibility_action_by_role("button", ADD, Action::Focus, None)
                .unwrap()
        );
        d.screen.frame(0.);
        assert!(d.get(ADD).focused);
        for n in 1..=2 {
            d.key(Key::Enter, Mods::NONE);
            assert_eq!(d.screen.state.studio.project().returns().len(), n);
            assert!(d.get(ADD).focused, "return {n}, Arrangement {arrangement}");
            assert_eq!(d.get(&format!("Bass to Return {n}")).value, "Nothing");
            assert_eq!(d.screen.state.studio.plays_on(), Some(1));
            assert!(!d.screen.state.studio.is_playing());
            assert_eq!(d.room.open_inputs(), 0);
        }
        d.click("Undo");
        assert_eq!(d.screen.state.studio.project().returns().len(), 1);
        d.click("Undo");
        assert_eq!(d.screen.state.studio.project(), &before);
    }
}

#[test]
fn a_muted_destination_is_named_in_both_views_without_relying_on_color() {
    let mut song = jam();
    song.tracks[0].name = "Beat".into();
    song.tracks[1].name = "Beat".into();
    let mut d = Desk::with(song, (1250., 760.));
    let goes = "Beat (track 1) goes into";
    d.click(ROUTES);
    assert_eq!(d.get(goes).value, "Mix");
    d.click(goes);
    d.click("New group");
    let goes = "Beat (track 2) goes into";
    assert_eq!(d.get(goes).value, "Group 1");
    d.click("Mute Group 1");
    assert_eq!(d.get(goes).value, "Muted · Group 1");
    let route = format!("{}/", d.screen.find_by_role("button", goes).unwrap().path);
    assert!(
        d.screen
            .elements()
            .iter()
            .any(|el| el.path.starts_with(&route)
                && el.text.as_deref() == Some("Muted · Group 1")
                && !el.text_cut),
        "the group number must fit in a Launcher column"
    );
    assert_eq!(d.get("Beat (track 3) goes into").value, "Mix");
    d.click("Show Arrangement");
    d.click("Inputs and sends of Beat (track 2)");
    assert_eq!(d.get(goes).value, "Muted · Group 1");
    d.click(goes);
    assert!(d.choices().contains(&"Group 1".to_string()));
    d.key(Key::Escape, Mods::NONE);
    d.click("Undo");
    assert_eq!(d.get(goes).value, "Group 1");
    d.click("Show Launcher");
    assert_eq!(d.get(goes).value, "Group 1");
    d.click("Mute Mix");
    assert_eq!(d.get("Group 1 goes into").value, "Muted · Mix");
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn wider_group_numbers_and_equal_names_keep_their_number_shown() {
    for width in [920., 1280.] {
        for (group, same, shown) in [
            ("Group 12", false, "Muted · Group 12"),
            ("Drum bus", false, "Muted · Drum bus"),
            ("Drum bus", true, "Muted · 2"),
            ("Drum bus for the whole studio", true, "Muted · 2"),
        ] {
            let mut song = jam();
            song.tracks[0].into = Some(1);
            song.tracks[1].name = group.into();
            song.tracks[1].mix.muted = true;
            if same {
                song.tracks.push(project::Track {
                    name: group.into(),
                    ..project::Track::default()
                });
            }
            let name = "Drums goes into";
            let mut d = Desk::with(song, (width, 720.));
            d.click(ROUTES);
            let said = if same {
                format!("Muted · {group} (track 2)")
            } else {
                format!("Muted · {group}")
            };
            assert_eq!(d.get(name).value, said);
            let path = format!("{}/", d.screen.find_by_role("button", name).unwrap().path);
            let lines: Vec<_> = d
                .screen
                .elements()
                .into_iter()
                .filter(|el| el.path.starts_with(&path))
                .filter_map(|el| Some((el.text?, el.text_cut)))
                .collect();
            if same {
                assert!(lines.iter().any(|(text, _)| text == group), "{lines:?}");
            }
            assert!(
                lines.contains(&(shown.to_owned(), false)),
                "{width} · {lines:?}"
            );
        }
    }
}
