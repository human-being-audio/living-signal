//! The names a screen reader can act on in the Launcher and Arrangement.

use std::collections::HashSet;

use desktop::{crowd, jam};
use project::{Does, Edit, Named, Project, Slot};
use rune::{Key, Mods, a11y::Action};
use studio::{Command, Mark};

use crate::Desk;

fn same_names() -> Project {
    let mut song = jam();
    for index in 0..2 {
        song.tracks[index].name = "Keys".into();
        song.scenes[index].name = "Drop".into();
    }
    song
}

fn press(desk: &mut Desk, name: &str, keyboard: bool) {
    let how = if keyboard {
        Action::Focus
    } else {
        Action::Click
    };
    assert!(
        desk.screen
            .accessibility_action_by_role("button", name, how, None)
            .expect("one button with this name"),
        "{name}"
    );
    desk.screen.frame(0.0);
    if keyboard {
        assert!(desk.get(name).focused);
        desk.key(Key::Enter, Mods::NONE);
    }
}

#[test]
fn launch_and_stop_reach_the_chosen_scene_and_track() {
    for (keyboard, row, size) in [(false, 1, (1_400.0, 900.0)), (true, 0, (900.0, 320.0))] {
        let mut desk = Desk::with(same_names(), size);
        press(
            &mut desk,
            &format!("Launch Drop (scene {})", row + 1),
            keyboard,
        );
        desk.wait(9_600);
        for track in 0..2 {
            let studio = &desk.screen.state.studio;
            assert_eq!(studio.mark(track, row), Mark::Playing);
            assert_eq!(studio.mark(track, 1 - row), Mark::Ready);
        }
        press(
            &mut desk,
            &format!("Stop Keys (track {})", row + 1),
            keyboard,
        );
        desk.wait(480);
        let studio = &desk.screen.state.studio;
        assert!(matches!(studio.mark(row, row), Mark::Stopping { .. }));
        assert_eq!(studio.mark(1 - row, row), Mark::Playing);
    }
}

fn distinct(desk: &Desk) {
    let mut seen = HashSet::new();
    for (name, found) in desk.all() {
        if matches!(found.role.as_str(), "button" | "slider" | "switch") {
            assert!(seen.insert((found.role, name.clone())), "{name}");
        }
    }
}

#[test]
fn ordinary_names_stay_short_and_repeated_slots_name_the_scene() {
    let desk = Desk::new();
    distinct(&desk);
    for name in ["Launch Drop", "Stop Bass", "Drums, Rolling", "Bass pan"] {
        desk.get(name);
    }
    distinct(&Desk::with(crowd(), (1_400.0, 900.0)));
}

#[test]
fn written_suffixes_cannot_shadow_other_controls() {
    let mut song = same_names();
    song.apply(&Edit::AddTrack);
    song.tracks[2].name = "Keys (track 1)".into();
    song.scenes[2].name = "Drop (scene 1)".into();
    song.scenes[1].slots[0] = Slot::Clip(2);
    let mut desk = Desk::with(song, (1_200.0, 620.0));
    distinct(&desk);
    desk.click("Map");
    distinct(&desk);
    for (name, expected) in [
        ("Stop Keys (track 1)", Does::StopTrack(0)),
        ("Stop Keys (track 1) (track 3)", Does::StopTrack(2)),
        ("Launch Drop (scene 1)", Does::LaunchScene(0)),
        ("Launch Drop (scene 1) (scene 3)", Does::LaunchScene(2)),
        (
            "Keys (track 1), Rolling in Drop (scene 2)",
            Does::LaunchSlot { track: 0, row: 1 },
        ),
    ] {
        press(&mut desk, name, false);
        assert_eq!(desk.screen.state.studio.learning(), Some(expected));
    }
    press(&mut desk, "Keys (track 2), Stabs", false);
    assert_eq!(
        desk.screen.state.studio.learning(),
        Some(Does::LaunchSlot { track: 1, row: 1 })
    );
    desk.click("Edit");
    distinct(&desk);
    desk.get("Keys (track 2) input");
    desk.click("Keys (track 1) (track 3) goes into");
    assert_eq!(
        desk.choices(),
        ["Mix", "Keys (track 1)", "Keys (track 2)", "New group"]
    );
    desk.click("Keys (track 2)");
    assert_eq!(
        desk.get("Keys (track 1) (track 3) goes into").value,
        "Keys (track 2)"
    );
    assert_eq!(desk.screen.state.studio.project().tracks[2].into, Some(1));
    desk.click("Show Arrangement");
    distinct(&desk);
}

#[test]
fn renaming_and_undo_keep_focus_on_the_same_track() {
    let mut desk = Desk::with(same_names(), (900.0, 400.0));
    desk.click("Keys play Keys (track 2)");
    desk.screen.state.act(Command::Edit(Edit::Name {
        what: Named::Track(0),
        name: "Bass".into(),
    }));
    desk.wait(480);
    assert!(desk.get("Keys play Keys").focused);
    desk.key(
        Key::Command('z'),
        Mods {
            cmd: true,
            ..Mods::NONE
        },
    );
    desk.wait(480);
    let button = desk.get("Keys play Keys (track 2)");
    assert!(button.focused && button.checked);
    assert_eq!(desk.screen.state.studio.project().tracks[1].name, "Keys");
}

#[test]
fn the_mix_and_all_tracks_keep_their_own_controls() {
    let mut song = jam();
    song.tracks[0].name = "all".into();
    song.tracks[1].name = "Mix".into();
    song.scenes[1].name = "all".into();
    let mut desk = Desk::with(song, (900.0, 400.0));
    distinct(&desk);
    desk.click("Map");
    for (name, expected) in [
        ("Stop all", Does::StopAll),
        ("Stop all (track 1)", Does::StopTrack(0)),
        ("Mute Mix", Does::Mute(None)),
        ("Mute Mix (track 2)", Does::Mute(Some(1))),
    ] {
        press(&mut desk, name, false);
        assert_eq!(desk.screen.state.studio.learning(), Some(expected));
    }
    desk.click("Edit");
    distinct(&desk);
    desk.get("Rename all (scene 2)");
    desk.get("Rename all (track 1)");
}

#[test]
fn a_literal_clip_title_cannot_take_the_name_of_a_slot_in_another_scene() {
    let mut song = jam();
    song.scenes[1].slots[0] = Slot::Clip(2);
    song.scenes[2].slots[0] = Slot::Clip(4);
    song.clips[4].name = "Rolling in Drop".into();
    let mut desk = Desk::with(song, (1_200.0, 660.0));
    distinct(&desk);
    desk.click("Map");
    distinct(&desk);
    for row in [0, 2] {
        let slot = format!("Drums, Rolling in Drop (track 1, scene {})", row + 1);
        press(&mut desk, &slot, false);
        assert_eq!(
            desk.screen.state.studio.learning(),
            Some(Does::LaunchSlot { track: 0, row })
        );
    }
}

#[test]
fn commas_in_a_track_or_clip_name_do_not_join_two_controls() {
    let mut song = jam();
    song.tracks[1].name = "Drums, Rolling".into();
    song.clips[2].name = "Rolling, Echo".into();
    song.clips[3].name = "Echo".into();
    let desk = Desk::with(song, (1_200.0, 660.0));
    distinct(&desk);
    desk.get("Drums, Rolling, Echo (track 1, scene 1)");
    desk.get("Drums, Rolling, Echo (track 2, scene 1)");
}

#[test]
fn generated_control_numbers_leave_literal_control_names_available() {
    use project::{Chain, Device, Settings};
    let mut song = jam();
    for title in ["Oversampling", "Oversampling 2"] {
        let at = song.tracks[1].devices.len();
        song.apply(&Edit::Chain {
            track: 1,
            change: Chain::Add {
                at,
                device: Device::new("drive", Settings::new()),
                control: Some(title.into()),
            },
        });
    }
    let mut desk = Desk::with(song, (1_200.0, 660.0));
    distinct(&desk);
    desk.click("Map");
    for (title, control) in [
        ("Bass, Oversampling", 0),
        ("Bass, Oversampling 3", 1),
        ("Bass, Oversampling 2", 2),
    ] {
        desk.click(title);
        assert_eq!(
            desk.screen.state.studio.learning(),
            Some(Does::Turn(control))
        );
    }
}

/// A comma may separate the names or belong to either of them.
#[test]
fn each_arrangement_clip_keeps_a_keyboard_target_when_titles_run_together() {
    let mut song = jam();
    song.tracks[0].name = "Noise".into();
    song.tracks[1].name = "Noise, B".into();
    song.clips[0].name = "B, C".into();
    song.clips[1].name = "C".into();
    let mut desk = Desk::with(song, (1_200.0, 620.0));
    desk.click("Show Arrangement");

    let same = "Noise, B, C at 1, 128 bars";
    assert_eq!(
        desk.all().iter().filter(|(name, _)| name == same).count(),
        0
    );
    for (track, clip) in [(1, "B, C"), (2, "C")] {
        let label = format!("{same} (track {track})");
        assert!(
            desk.screen
                .accessibility_action_by_role("option", &label, Action::Focus, None)
                .expect("one placement")
        );
        desk.screen.frame(0.0);
        assert!(desk.get(&label).focused);
        desk.key(Key::Enter, Mods::NONE);
        assert!(desk.get(&label).selected);
        desk.key(Key::Enter, Mods::NONE);
        assert!(desk.get(&format!("Notes of {clip}")).focused);
        desk.key(Key::Escape, Mods::NONE);
        assert!(desk.find(&format!("Notes of {clip}")).is_none());
        assert!(desk.get(&label).focused && desk.get(&label).selected);
    }
    desk.screen.state.act(Command::Edit(Edit::Name {
        what: Named::Track(1),
        name: "Noise B".into(),
    }));
    desk.wait(480);
    desk.get(same);
    assert!(desk.get("Noise B, C at 1, 128 bars").selected);
    desk.key(
        Key::Command('z'),
        Mods {
            cmd: true,
            ..Mods::NONE
        },
    );
    desk.wait(480);
    assert!(desk.get(&format!("{same} (track 2)")).selected);
}

#[test]
fn a_track_name_cannot_hide_an_automated_mute() {
    let mut song = jam();
    song.tracks[0].name = "Bass, automated".into();
    song.apply(&Edit::Automate {
        at: project::Address::new(song.tracks[1].id, project::What::MUTED),
        name: "Mute".into(),
        value: 0.0,
        line: false,
    });
    let mut desk = Desk::with(song, (1_200.0, 660.0));
    distinct(&desk);
    desk.click("Map");
    distinct(&desk);
}

#[test]
fn the_words_between_tracks_can_be_in_their_names() {
    let mut song = jam();
    for _ in 0..2 {
        song.apply(&Edit::AddTrack);
    }
    for (track, name) in song.tracks.iter_mut().zip(["A", "A to B", "C", "B to C"]) {
        track.name = name.into();
    }
    for (track, to) in [(0, 3), (1, 2)] {
        song.apply(&Edit::Send {
            track,
            to,
            volume: Some(-6.0),
            before_volume: false,
        });
    }
    let desk = Desk::with(song, (1_200.0, 660.0));
    distinct(&desk);
}

#[test]
fn two_late_slots_on_the_same_bar_name_their_own_delays() {
    let mut song = jam();
    let mut delay = project::Device::new("lookahead", project::Settings::new());
    delay.settings.insert("frames".into(), 3_072.into());
    delay.settings.insert("name".into(), "Room".into());
    song.tracks[0].devices.push(delay);
    let mut desk = Desk::with(song, (1_400.0, 900.0));
    desk.click("Play");
    desk.wait(70_080);
    desk.click("Drums, Rolling");
    desk.wait(480);
    desk.click("Bass, Reese");
    desk.wait(480);
    assert_eq!(desk.get("Drums, Rolling").value, "plays at 3 · Room 64 ms");
    assert_eq!(desk.get("Bass, Reese").value, "plays at 3 · Spectral 85 ms");
    assert_eq!(desk.get("3 · Room 64 ms").role, "status");
    desk.screen.state.studio.act(Command::Edit(Edit::Slot {
        track: 1,
        row: 0,
        slot: Slot::Clip(1),
    }));
    desk.wait(480);
    assert_eq!(desk.get("Bass, Long").value, "");
    desk.wait(96_000);
    assert_eq!(desk.get("Drums, Rolling").value, "playing");
    assert_eq!(desk.get("Bass, Long").value, "");
}
