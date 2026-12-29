//! Copying linked phrases and taking them into the Launcher.

use project::{Edit, Slot};
use rune::{Key, Mods};
use studio::Command;
use timing::Quarters;

use crate::{Desk, clips::BEAT};

const CMD: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};
const SHIFT: Mods = Mods { shift: true, ..CMD };
const DRUMS: &str = "Drums, Two step at 1, 4 bars";
const BASS: &str = "Bass, Long at 5, 4 bars";

fn all(desk: &mut Desk) {
    desk.key(Key::Command('a'), CMD);
    assert!(desk.get(DRUMS).selected && desk.get(BASS).selected);
}

#[test]
fn copy_is_free_and_paste_is_one_step_with_fresh_instances_on_both_tracks() {
    let mut desk = Desk::arrangement();
    all(&mut desk);
    let before = desk.screen.state.studio.project().clone();
    let step = desk.screen.state.studio.undo_step();
    desk.key(Key::Command('c'), CMD);
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    desk.press("Start", BEAT * 32.0, 1);
    desk.key(Key::Command('v'), CMD);
    let after = desk.screen.state.studio.project().clone();
    assert_eq!(before.clips, after.clips);
    for (index, at) in [(0, 32), (1, 48)] {
        let places = &after.tracks[index].placements;
        assert_eq!(places.len(), 2);
        assert_eq!(places[0], before.tracks[index].placements[0]);
        assert_eq!(places[1].clip, places[0].clip);
        assert_ne!(places[1].id, places[0].id);
        assert_eq!(places[1].at, Quarters::whole(at));
        assert_eq!(places[1].length, Quarters::whole(16));
    }
    assert!(desk.get("Drums, Two step at 9, 4 bars").selected);
    assert!(desk.get("Bass, Long at 13, 4 bars").selected);
    assert!(!desk.get(DRUMS).selected);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(*desk.screen.state.studio.project(), before);
    assert!(desk.get(DRUMS).selected && desk.get(BASS).selected);
    desk.key(Key::Command('z'), SHIFT);
    assert_eq!(*desk.screen.state.studio.project(), after);
    assert!(desk.get("Bass, Long at 13, 4 bars").selected);
}

#[test]
fn after_cut_the_menu_offers_paste_on_an_empty_arrangement() {
    let mut desk = Desk::arrangement();
    all(&mut desk);
    desk.key(Key::Command('x'), CMD);
    assert_eq!(desk.clips(), Vec::<String>::new());
    desk.press("Start", BEAT * 8.0, 1);
    desk.click("Clip actions");
    assert!(desk.get("Copy clips").disabled);
    assert!(desk.get("Paste at start").focused);
    desk.click("Paste at start");
    assert!(desk.get("Drums, Two step at 3, 4 bars").selected);
    assert!(desk.get("Bass, Long at 7, 4 bars").selected);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.clips(), Vec::<String>::new());
    desk.key(Key::Command('z'), CMD);
    assert!(desk.get(DRUMS).selected && desk.get(BASS).selected);
}

#[test]
fn losing_one_track_cannot_paste_part_of_the_group_or_retarget_it() {
    let mut desk = Desk::arrangement();
    all(&mut desk);
    desk.key(Key::Command('c'), CMD);
    desk.screen.state.act(Command::Edit(Edit::RemoveTrack(0)));
    desk.screen.frame(0.0);
    desk.press("Start", BEAT * 36.0, 1);
    let step = desk.screen.state.studio.undo_step();
    assert_eq!(desk.clips(), [BASS]);
    desk.key(Key::Command('v'), CMD);
    assert_eq!(desk.clips(), [BASS]);
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    desk.key(Key::Command('z'), CMD);
    desk.key(Key::Command('v'), CMD);
    assert!(desk.get("Drums, Two step at 10, 4 bars").selected);
    assert!(desk.get("Bass, Long at 14, 4 bars").selected);
}

#[test]
fn a_new_scene_uses_the_whole_selection_and_undo_returns_to_the_phrase() {
    let mut desk = Desk::arrangement();
    all(&mut desk);
    let before = desk.screen.state.studio.project().clone();
    desk.click("Clip actions");
    desk.click("New scene from clips");
    let song = desk.screen.state.studio.project();
    assert_eq!(song.tracks, before.tracks);
    assert_eq!(song.scenes.len(), before.scenes.len() + 1);
    let scene = &song.scenes[before.scenes.len()];
    for slot in &scene.slots {
        let Slot::Clip(clip) = *slot else {
            panic!("missing a track")
        };
        assert_eq!(song.clips[clip as usize].length, Quarters::whole(32));
    }
    assert!(desk.get(&format!("Rename {}", scene.name)).focused);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(*desk.screen.state.studio.project(), before);
    assert!(desk.get(DRUMS).selected && desk.get(BASS).selected);
}

#[test]
fn pasting_an_exact_split_keeps_its_offsets_and_links() {
    let mut desk = Desk::arrangement();
    desk.click("Arrangement grid");
    desk.click("1/8 triplet");
    desk.click(DRUMS);
    desk.press("Start", BEAT * 3.33, 1);
    desk.key(Key::Command('e'), CMD);
    desk.click("Clip actions");
    desk.click("Copy clips");
    desk.press("Start", BEAT * 32.67, 1);
    desk.key(Key::Command('v'), CMD);
    let pieces = &desk.screen.state.studio.project().tracks[0].placements;
    assert_eq!(pieces.len(), 4);
    assert_eq!(pieces[2].at, Quarters::new(98, 3).unwrap());
    assert_eq!(pieces[2].length, Quarters::new(10, 3).unwrap());
    assert_eq!(pieces[3].at, Quarters::whole(36));
    assert_eq!(pieces[3].offset, Quarters::new(10, 3).unwrap());
    assert!(pieces[3].continues);
    assert_eq!(pieces[3].clip, pieces[0].clip);
}

#[test]
fn a_note_selection_or_the_launcher_never_pastes_clips_behind_your_back() {
    let mut desk = Desk::arrangement();
    all(&mut desk);
    desk.key(Key::Command('c'), CMD);
    desk.press("Start", BEAT * 32.0, 1);
    desk.key(Key::Escape, Mods::NONE);
    desk.click(BASS);
    desk.key(Key::Enter, Mods::NONE);
    desk.click("F0 at 1, 3/2 beats");
    let step = desk.screen.state.studio.undo_step();
    desk.key(Key::Command('v'), CMD);
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    desk.key(Key::Command('1'), CMD);
    desk.key(Key::Command('v'), CMD);
    assert_eq!(desk.screen.state.studio.undo_step(), step);
}

#[test]
fn duplicate_never_overwrites_a_selection_that_cannot_move_to_the_next_beat() {
    let mut song = desktop::jam();
    let den = 1_i128 << 80;
    song.tracks[0].placements[0].length = Quarters::whole(1);
    song.tracks[1].placements[0].length = Quarters::from_ratio(den + 1, den).unwrap();
    for track in song.tracks.iter_mut() {
        track.placements[0].at = Quarters::ZERO;
    }
    let mut desk = Desk::with(song, (900.0, 600.0));
    desk.click("Show Arrangement");
    desk.key(Key::Command('a'), CMD);
    let step = desk.screen.state.studio.undo_step();
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Command('d'), CMD);
    assert_eq!(step, desk.screen.state.studio.undo_step());
    assert_eq!(*desk.screen.state.studio.project(), before);
    assert!(desk.screen.state.studio.problem().is_some());
}

#[test]
fn make_independent_separates_only_selected_copies_with_one_undo_and_redo() {
    for shortcut in [false, true] {
        let mut desk = Desk::arrangement();
        all(&mut desk);
        desk.key(Key::Command('d'), CMD);
        let drums = "Drums, Two step at 9, 4 bars";
        let bass = "Bass, Long at 13, 4 bars";
        let before = desk.screen.state.studio.project().clone();
        assert!(desk.get(drums).description.contains("Linked in 2 places"));
        if shortcut {
            desk.key(Key::Command('d'), SHIFT);
        } else {
            desk.click("Clip actions");
            let item = desk.get("Make independent");
            assert_eq!(item.role, "menu-item");
            assert!(!item.disabled);
            desk.click("Make independent");
        }
        let after = desk.screen.state.studio.project().clone();
        assert_eq!(after.clips.len(), before.clips.len() + 2);
        for track in [0, 1] {
            let pieces = &after.tracks[track].placements;
            assert_eq!(pieces[0], before.tracks[track].placements[0]);
            assert_ne!(pieces[1].clip, pieces[0].clip);
            assert_eq!(pieces[1].id, before.tracks[track].placements[1].id);
        }
        assert!(desk.get(drums).selected && desk.get(bass).selected);
        assert!(!desk.get(drums).description.contains("Linked"));
        assert!(!desk.get(DRUMS).description.contains("Linked"));
        desk.click("Clip actions");
        assert!(desk.get("Make independent").disabled);
        desk.key(Key::Escape, Mods::NONE);
        desk.key(Key::Command('z'), CMD);
        assert_eq!(*desk.screen.state.studio.project(), before);
        assert!(desk.get(drums).selected && desk.get(bass).selected);
        assert!(desk.get(drums).description.contains("Linked in 2 places"));
        desk.key(Key::Command('z'), SHIFT);
        assert_eq!(*desk.screen.state.studio.project(), after);
        assert!(desk.get(drums).selected && desk.get(bass).selected);
    }
}

#[test]
fn an_open_editor_follows_the_selected_copy_when_it_leaves_the_original() {
    let mut desk = Desk::arrangement();
    desk.click(DRUMS);
    desk.key(Key::Command('d'), CMD);
    let copy = "Drums, Two step at 5, 4 bars";
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.get(copy).selected);
    assert!(desk.find("Notes of Two step").is_some());
    desk.key(Key::Command('d'), SHIFT);
    let placed = desk.screen.state.studio.project().tracks[0].placements[1];
    assert_ne!(placed.clip, 0);
    assert!(desk.find("Notes of Two step").is_some());
    desk.key(Key::Command('z'), CMD);
    assert!(desk.find("Notes of Two step").is_some());
    desk.key(Key::Command('z'), SHIFT);
    assert!(desk.find("Notes of Two step").is_some());
    desk.click("Notes of Two step");
    desk.key(Key::Command('a'), CMD);
    desk.key(Key::Delete, Mods::NONE);
    let song = desk.screen.state.studio.project();
    assert_eq!(song.clips[placed.clip as usize].notes.len(), 0);
    assert_eq!(song.clips[0].notes.len(), 2);
}

#[test]
fn roll_again_keeps_the_selected_clips_and_cut_moves_the_result_only_once() {
    let mut song = desktop::jam();
    song.clips[0].notes[0].chance = 500;
    for (track, at) in song.tracks.iter_mut().zip([0, 16]) {
        track.placements[0].at = Quarters::whole(at);
        track.placements[0].length = Quarters::whole(16);
    }
    let mut desk = Desk::with(song, (900.0, 600.0));
    desk.click("Show Arrangement");
    all(&mut desk);
    let before = desk.screen.state.studio.project().clone();
    desk.click("Clip actions");
    desk.click("Roll again");
    let changed = desk.screen.state.studio.project().clone();
    let roll = changed.tracks[0].placements[0].draws();
    assert_ne!(roll, before.tracks[0].placements[0].draws());
    assert_eq!(before.tracks[1], changed.tracks[1]);
    assert!(desk.get(DRUMS).selected && desk.get(BASS).selected);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.key(Key::Command('z'), SHIFT);
    assert_eq!(desk.screen.state.studio.project(), &changed);
    desk.key(Key::Command('x'), CMD);
    assert_eq!(desk.clips(), Vec::<String>::new());
    for at in [8.0, 40.0] {
        desk.press("Start", BEAT * at, 1);
        desk.key(Key::Command('v'), CMD);
    }
    let p = &desk.screen.state.studio.project().tracks[0].placements;
    assert_eq!(p.len(), 2);
    assert_eq!(p[0].draws(), roll);
    assert_ne!(p[1].draws().seed, roll.seed);
}
