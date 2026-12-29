//! Moving between the Launcher and the Arrangement.

use desktop::jam;
use project::{Slot, Track};
use rune::{Key, Mods, a11y::Action};
use studio::{Buffer, Command, Rehearsal, Studio, Venue};
use timing::Quarters;

use crate::Desk;

const CMD: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};

#[test]
fn only_the_launcher_redraws_when_the_next_launch_moves_to_a_later_bar() {
    let mut room = Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let studio = Studio::new(jam(), Box::new(room.clone()));
    let mut desk = Desk::around(studio, room, (1_064.0, 600.0));
    let shows = |desk: &Desk, expected: &str| {
        let drop = desk.screen.find_by_role("button", "Launch Drop").unwrap();
        let path = format!("{}/", drop.path);
        assert!(
            desk.screen
                .elements()
                .iter()
                .any(|el| { el.path.starts_with(&path) && el.text.as_deref() == Some(expected) })
        );
    };
    desk.click("Play");
    // At 174 BPM bar 2 is heard at frame 72,414. Launching Drop becomes
    // too late for it about 129 ms earlier, still within bar 1.
    desk.wait(240 * 256);
    shows(&desk, "2");
    desk.key(Key::Command('2'), CMD);
    assert!(desk.find("Launch Drop").is_none());
    let before = desk.screen.stats.commits;
    desk.wait(32 * 256);
    assert_eq!(desk.screen.stats.commits, before, "the launch is hidden");
    assert_eq!(desk.get("Position").value, "1");

    desk.key(Key::Command('1'), CMD);
    shows(&desk, "3");
    desk.wait(24 * 256);
    assert_eq!(desk.get("Position").value, "2");
    desk.wait(232 * 256);
    shows(&desk, "4");
    assert_eq!(desk.get("Position").value, "2");

    desk.click("Show Arrangement");
    desk.wait(24 * 256);
    assert_eq!(desk.get("Position").value, "3");
    desk.click("Show Launcher");
    shows(&desk, "4");
}

#[test]
fn only_edit_offers_to_place_a_clip_and_the_pointer_puts_one_turn_at_start() {
    let mut desk = Desk::with(jam(), (1_064.0, 320.0));
    desk.screen.state.act(Command::StartAt(Quarters::whole(4)));
    desk.screen.frame(0.0);
    let name = "Place Rolling from Drop on Drums at 2";
    assert!(desk.find(name).is_none());
    desk.click("Map");
    assert!(desk.find(name).is_none());
    desk.click("Edit");
    let button = desk.get(name);
    assert_eq!(button.role, "button");
    assert_eq!(button.bounds[2..], [24.0, 24.0]);
    let slot = desk.get("Drums, Rolling").bounds;
    assert_eq!(slot[2..], [94.0, 24.0]);
    assert_eq!(button.bounds[0], slot[0] + slot[2]);
    assert!(desk.find("Place clips from Break at 2").is_none());
    let before = desk.screen.state.studio.project().clone();
    desk.click(name);
    assert!(!desk.screen.state.studio.is_playing());
    let after = desk.screen.state.studio.project();
    assert_eq!(after.tracks[1], before.tracks[1]);
    let placed = &after.tracks[0].placements;
    assert_eq!(placed.len(), 3);
    assert_eq!(placed[1].clip, 2);
    assert_eq!(placed[1].length, Quarters::whole(4));
    assert_eq!(placed[1].at, Quarters::whole(4));
    let clip = "Drums, Rolling at 2, 1 bar";
    assert!(desk.get(clip).selected && desk.get(clip).focused);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert!(desk.find(clip).is_none());
    desk.key(Key::Command('z'), Mods { shift: true, ..CMD });
    assert!(desk.get(clip).selected);
}

#[test]
fn return_and_a_reader_place_one_scene_at_once_and_leave_the_other_tracks_alone() {
    for reader in [false, true] {
        let mut song = jam();
        song.scenes[0].slots[1] = Slot::Clip(1);
        for slot in [Slot::Stop, Slot::BackToArrangement, Slot::Empty] {
            let placed = project::Placement {
                length: Quarters::whole(12),
                ..project::Placement::default()
            };
            song.tracks.push(Track {
                name: format!("Track {}", song.tracks.len() + 1),
                placements: vec![placed],
                ..Track::default()
            });
            song.scenes[0].slots.push(slot);
        }
        let mut desk = Desk::with(song.clone(), (1_064.0, 600.0));
        desk.click("Edit");
        let name = "Place clips from Drop at 1";
        let how = if reader { Action::Click } else { Action::Focus };
        assert!(
            desk.screen
                .accessibility_action_by_role("button", name, how, None)
                .unwrap()
        );
        desk.screen.frame(0.0);
        if !reader {
            assert!(desk.get(name).focused);
            desk.key(Key::Enter, Mods::NONE);
        }
        let studio = &desk.screen.state.studio;
        assert!(!studio.is_playing());
        for (track, clip) in [(0, 2), (1, 1)] {
            let placed = studio.project().tracks[track].placements[0];
            assert_eq!(placed.clip, clip);
            assert_eq!(placed.at, Quarters::ZERO);
            assert_eq!(placed.offset, Quarters::ZERO);
            assert_eq!(placed.length, Quarters::whole(8));
        }
        for track in 2..5 {
            assert_eq!(studio.project().tracks[track], song.tracks[track]);
        }
        let drums = "Drums, Rolling at 1, 2 bars";
        let bass = "Bass, Long at 1, 2 bars";
        assert!(desk.get(drums).selected && desk.get(bass).selected);
        desk.key(Key::Command('z'), CMD);
        assert_eq!(desk.screen.state.studio.project(), &song);
        desk.key(Key::Command('z'), Mods { shift: true, ..CMD });
        assert!(desk.get(drums).selected && desk.get(bass).selected);
    }
}

#[test]
fn identical_names_and_a_fractional_start_are_unambiguous_to_a_reader() {
    let mut song = jam();
    song.tracks[1].name = "Drums".into();
    for scene in 0..2 {
        song.scenes[scene].name = "Drop".into();
        song.scenes[scene].slots = vec![Slot::Clip(2); 2];
    }
    let mut desk = Desk::with(song, (1_064.0, 480.0));
    let at = Quarters::new(1, 3).unwrap();
    desk.screen.state.act(Command::StartAt(at));
    desk.click("Edit");
    let all = desk.all();
    for scene in 1..=2 {
        let name = format!("Place clips from Drop (scene {scene}) at 1.1 + 1/3 beat");
        assert_eq!(desk.get(&name).role, "button");
        for track in 1..=2 {
            let slot = format!("Drums (track {track}), Rolling in Drop (scene {scene})");
            assert_eq!(desk.get(&slot).role, "button");
            let name = format!(
                "Place Rolling from Drop (scene {scene}) on Drums (track {track}) at 1.1 + 1/3 beat"
            );
            assert_eq!(all.iter().filter(|(label, _)| *label == name).count(), 1);
        }
    }
    let name = "Place Rolling from Drop (scene 2) on Drums (track 2) at 1.1 + 1/3 beat";
    assert!(
        desk.screen
            .accessibility_action_by_role("button", name, Action::Focus, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    desk.key(Key::Enter, Mods::NONE);
    let tracks = &desk.screen.state.studio.project().tracks;
    assert_eq!(tracks[0].placements.len(), 1);
    assert_eq!(tracks[1].placements[1].at, at);
}

#[test]
fn placing_something_else_keeps_the_launcher_playing_what_it_was() {
    let mut desk = Desk::new();
    desk.click("Launch Drop");
    desk.wait(9_600);
    desk.click("Edit");
    desk.click("Place Fours from Second drop on Drums at 1");
    desk.wait(9_600);
    let studio = &desk.screen.state.studio;
    assert!(studio.is_playing());
    assert_eq!(studio.mark(0, 0), studio::Mark::Playing);
    assert_eq!(studio.mark(0, 1), studio::Mark::Ready);
}
