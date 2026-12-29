//! The roll edits one source once, even when it plays on several tracks.

use desktop::jam;
use project::{Clip, Edit, Note, Placement, Project, Track};
use rune::{Key, Mods, a11y::Action};
use studio::Command;
use timing::Quarters;

use crate::Desk;

const CHOOSER: &str = "Active clip";
const DRUMS: &str = "1 · Drums · Two step";
const BASS: &str = "2 · Bass · Long";

fn together(desk: &mut Desk) {
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.get(CHOOSER).role, "button");
}

#[test]
fn a_choice_takes_return_and_escape_and_neither_touches_the_music() {
    let mut desk = Desk::arrangement();
    let before = desk.screen.state.studio.project().clone();
    together(&mut desk);
    let first = "Clip time, 1 of 2, Drums · Two step, 0 notes selected";
    assert_eq!(desk.get(CHOOSER).value, first);
    assert!(
        desk.screen
            .accessibility_action_by_role("button", CHOOSER, Action::Focus, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.get(DRUMS).checked && desk.get(DRUMS).focused);
    assert_eq!(
        desk.get(DRUMS).description,
        "1 placement at 1 in Arrangement"
    );
    assert_eq!(
        desk.get(BASS).description,
        "1 placement at 5 in Arrangement"
    );
    desk.key(Key::Down, Mods::NONE);
    assert!(desk.get(BASS).focused && !desk.get(BASS).checked);
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.get(CHOOSER).focused);
    assert_eq!(desk.get(CHOOSER).value, first);
    desk.key(Key::Enter, Mods::NONE);
    desk.key(Key::Up, Mods::NONE);
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(
        desk.get(CHOOSER).value,
        "Clip time, 2 of 2, Bass · Long, 0 notes selected"
    );
    assert!(desk.get(CHOOSER).focused);
    desk.click(CHOOSER);
    assert!(desk.get(BASS).checked && desk.get(BASS).focused);
    desk.click(DRUMS);
    assert_eq!(desk.get(CHOOSER).value, first);
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert!(desk.screen.state.studio.undo_step().is_none());
    assert!(!desk.screen.state.studio.is_playing());
}

#[test]
fn linked_placements_count_once_and_a_reader_can_change_source_without_losing_notes() {
    let mut song = jam();
    let placed = Placement {
        at: Quarters::whole(4),
        length: Quarters::whole(8),
        ..Placement::default()
    };
    song.tracks.push(Track {
        name: "Echo".into(),
        placements: vec![placed],
        ..Track::default()
    });
    let mut desk = Desk::with(song, (1_064.0, 600.0));
    desk.click("Show Arrangement");
    desk.key(Key::Command('a'), Mods::CMD);
    desk.click("Clip actions");
    desk.click("Edit notes together");
    desk.key(Key::Command('a'), Mods::CMD);
    assert_eq!(
        desk.get(CHOOSER).value,
        "Clip time, 1 of 2, Drums · Two step, 5 notes selected"
    );
    desk.click(CHOOSER);
    assert_eq!(
        desk.get(DRUMS).description,
        "2 placements, first at 1 in Arrangement"
    );
    assert_eq!(desk.get(DRUMS).value, "2 notes selected");
    assert_eq!(desk.get(BASS).value, "3 notes selected");
    desk.key(Key::Delete, Mods::NONE);
    assert!(desk.screen.state.studio.undo_step().is_none());
    assert!(
        desk.screen
            .accessibility_action_by_role("menuitemradio", BASS, Action::Click, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    assert_eq!(
        desk.get(CHOOSER).value,
        "Clip time, 2 of 2, Bass · Long, 5 notes selected"
    );
    desk.click("Rename Long");
    desk.letters("Pulse");
    desk.key(Key::Enter, Mods::NONE);
    let clips = &desk.screen.state.studio.project().clips;
    assert_eq!(clips[0].name, "Two step");
    assert_eq!(clips[1].name, "Pulse");
    assert_eq!(
        desk.get(CHOOSER).value,
        "Clip time, 2 of 2, Bass · Pulse, 5 notes selected"
    );
}

#[test]
fn duplicate_names_stay_distinct_and_the_last_source_fits_in_a_short_window() {
    let mut song = Project::default();
    for clip in 0..16 {
        song.clips.push(Clip {
            name: "Part".into(),
            length: Quarters::whole(4),
            notes: vec![Note {
                key: 60,
                length: Quarters::whole(1),
                ..Note::default()
            }],
            ..Clip::default()
        });
        song.tracks.push(Track {
            name: "Keys".into(),
            placements: vec![Placement {
                clip,
                length: Quarters::whole(4),
                ..Placement::default()
            }],
            ..Track::default()
        });
    }
    let mut desk = Desk::with(song, (1_064.0, 320.0));
    desk.click("Show Arrangement");
    together(&mut desk);
    desk.click(CHOOSER);
    desk.key(Key::End, Mods::NONE);
    let last = desk.get("16 · Keys · Part");
    let [_, y, _, height] = last.bounds;
    assert!(last.focused && y >= 0.0 && y + height <= 320.0, "{last:?}");
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(
        desk.get(CHOOSER).value,
        "Clip time, 16 of 16, Keys · Part, 0 notes selected"
    );
    desk.click(CHOOSER);
    assert!(desk.get("16 · Keys · Part").checked);
    desk.key(Key::Home, Mods::NONE);
    assert!(desk.get("1 · Keys · Part").focused);
}

#[test]
fn the_clip_outlives_its_track_without_taking_a_neighbours_name() {
    let mut desk = Desk::arrangement();
    together(&mut desk);
    desk.screen.state.act(Command::Edit(Edit::RemoveTrack(0)));
    desk.screen.frame(0.0);
    desk.click(CHOOSER);
    assert!(desk.get("1 · Two step").checked);
    assert_eq!(
        desk.get("1 · Two step").description,
        "No linked placement in Arrangement"
    );
    assert_eq!(
        desk.get(BASS).description,
        "1 placement at 5 in Arrangement"
    );
    desk.key(Key::Escape, Mods::NONE);
    desk.key(Key::Command('z'), Mods::CMD);
    desk.click(CHOOSER);
    assert!(desk.get(DRUMS).checked);
}

#[test]
fn moving_a_placement_updates_its_track_and_bar_in_an_open_roll() {
    let mut desk = Desk::arrangement();
    together(&mut desk);
    let drums = desk.screen.state.studio.project().tracks[0].placements[0];
    let later = Placement {
        at: Quarters::whole(32),
        ..drums
    };
    desk.screen.state.act(Command::Edit(Edit::Place {
        remove: vec![(0, drums)],
        add: vec![(1, later)],
    }));
    desk.screen.frame(0.0);
    assert_eq!(
        desk.get(CHOOSER).value,
        "Clip time, 1 of 2, Bass · Two step, 0 notes selected"
    );
    desk.click(CHOOSER);
    assert_eq!(
        desk.get("1 · Bass · Two step").description,
        "1 placement at 9 in Arrangement"
    );
    desk.key(Key::Escape, Mods::NONE);
    desk.key(Key::Command('z'), Mods::CMD);
    desk.click(CHOOSER);
    assert!(desk.get(DRUMS).checked);
}

#[test]
fn several_placements_of_one_clip_still_use_the_single_editor() {
    let mut song = jam();
    song.tracks[1].placements[0].clip = 0;
    let mut desk = Desk::with(song, (1_064.0, 600.0));
    desk.click("Show Arrangement");
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.find(CHOOSER).is_none());
    desk.get("Rename Two step");
}

#[test]
fn cropping_a_placement_keeps_the_shared_roll_on_the_new_source_and_back() {
    let mut desk = Desk::arrangement();
    let drums = "Drums, Two step at 1, 4 bars";
    let end = desk.spot(drums, 16.0 * crate::clips::BEAT - 2.0);
    desk.pull(end, (-3.0 * crate::clips::BEAT, 0.0));
    together(&mut desk);
    let drums = desk
        .clips()
        .into_iter()
        .find(|name| name.starts_with("Drums,"))
        .unwrap();
    desk.click(&drums);
    let shift = Mods {
        shift: true,
        ..Mods::CMD
    };
    desk.key(Key::Command('j'), shift);
    let new = desk.screen.state.studio.project().tracks[0].placements[0].clip;
    assert_ne!(new, 0);
    for key in [None, Some(Mods::CMD), Some(shift)] {
        if let Some(mods) = key {
            desk.key(Key::Command('z'), mods);
        }
        desk.click(CHOOSER);
        assert!(desk.get(DRUMS).checked);
        assert_eq!(
            desk.get(DRUMS).description,
            "1 placement at 1 in Arrangement"
        );
        assert_eq!(
            desk.get(BASS).description,
            "1 placement at 5 in Arrangement"
        );
        desk.key(Key::Escape, Mods::NONE);
    }
    desk.click("Notes of Two step");
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Delete, Mods::NONE);
    let song = desk.screen.state.studio.project();
    assert_eq!(song.clips[new as usize].notes.len(), 0);
    assert_eq!(song.clips[1].notes.len(), 0);
    assert_eq!(song.clips[0].notes.len(), 2);
}

#[test]
fn separating_a_linked_placement_opens_two_layers_then_undo_brings_back_one() {
    let mut song = jam();
    for (track, at) in song.tracks.iter_mut().zip([0, 16]) {
        track.placements[0].at = Quarters::whole(at);
        track.placements[0].length = Quarters::whole(16);
    }
    song.tracks[1].placements[0].clip = 0;
    let mut desk = Desk::with(song, (1_064.0, 600.0));
    desk.click("Show Arrangement");
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.find(CHOOSER).is_none());
    let bass = desk
        .clips()
        .into_iter()
        .find(|name| name.starts_with("Bass,"))
        .unwrap();
    desk.click(&bass);
    assert!(desk.get(&bass).selected);
    let shift = Mods {
        shift: true,
        ..Mods::CMD
    };
    desk.key(Key::Command('d'), shift);
    assert_ne!(
        desk.screen.state.studio.project().tracks[1].placements[0].clip,
        0
    );
    assert!(desk.get(CHOOSER).value.contains("1 of 2"));
    desk.key(Key::Command('z'), Mods::CMD);
    assert!(desk.find(CHOOSER).is_none());
    desk.key(Key::Command('z'), shift);
    desk.click(CHOOSER);
    assert!(desk.get(DRUMS).checked);
    desk.get("2 · Bass · Two step");
}
