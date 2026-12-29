//! Use the waveform to place a cut. The beat grid stays where it was.

use super::{CMD, Desk, Folder, fs};
use project::{Edit, Onto};
use rune::{Key, Mods, a11y::Action};
use studio::Command;
use timing::Quarters;

fn q(n: i64, d: u32) -> Quarters {
    Quarters::new(n, d).expect("a fraction of a beat")
}

fn pair(name: &str, size: (f32, f32)) -> (Folder, Desk) {
    let folder = Folder::new(name);
    let mut desk = Desk::for_sounds(size);
    let mut samples = vec![[0.0; 2]; 48_000];
    for at in [2_117, 24_001, 35_999] {
        samples[at] = [0.8, -0.8];
    }
    let path = folder.0.join("Kit.wav");
    fs::write(&path, sound::write(48_000, &samples)).expect("room for three attacks");
    desk.click("Show Arrangement");
    desk.screen.state.act(Command::AddSound {
        path,
        onto: Onto::At {
            track: 0,
            at: q(0, 1),
        },
    });
    desk.read();
    desk.screen.state.act(Command::Edit(Edit::NewClipAt {
        track: 1,
        at: q(0, 1),
    }));
    desk.screen.frame(0.02);
    desk.key(Key::Command('a'), CMD);
    (folder, desk)
}

#[test]
fn arrows_locate_exact_frames_and_return_trims_all_selected_tracks_together() {
    let (_folder, mut desk) = pair("find-attack", (1_080.0, 600.0));
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Command('t'), CMD);
    assert_eq!(desk.get("Transients").role, "dialog");
    let mark = desk.get("Transient");
    assert_eq!(mark.role, "slider");
    assert!(mark.focused);
    assert_eq!(mark.value, "1 of 3 · Drums · Frame 2117");
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(desk.get("Transient").value, "2 of 3 · Drums · Frame 24001");
    assert_eq!(*desk.screen.state.studio.project(), before);
    assert_eq!(desk.screen.state.studio.start(), q(0, 1));
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.find("Transients").is_none());
    for track in 0..2 {
        let p = desk.screen.state.studio.project().tracks[track].placements[0];
        assert_eq!(
            (p.at, p.offset, p.length),
            (q(24_001, 24_000), q(24_001, 24_000), q(71_999, 24_000))
        );
    }
    assert!(desk.get("Clip actions").focused);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(*desk.screen.state.studio.project(), before);
    assert_eq!(
        desk.all()
            .iter()
            .filter(|(_, f)| f.selected && f.role.contains("option"))
            .count(),
        2
    );
}

#[test]
fn the_menu_offers_a_split_and_the_reader_can_nudge_it_a_frame() {
    let (_folder, mut desk) = pair("reader-attack", (840.0, 320.0));
    desk.click("Clip actions");
    desk.click("Find transients");
    let [x, y, width, height] = desk.get("Transients").bounds;
    assert!(x >= 0.0 && y >= 0.0 && x + width <= 840.0 && y + height <= 320.0);
    assert!(
        desk.screen
            .accessibility_action_by_role("slider", "Transient", Action::Increment, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Transient").value, "2 of 3 · Drums · Frame 24001");
    desk.click("One frame earlier");
    assert_eq!(desk.get("Transient").value, "2 of 3 · Drums · Frame 24000");
    desk.click("Split at transient");
    let project = desk.screen.state.studio.project();
    for track in 0..2 {
        let p = &project.tracks[track].placements;
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].length, q(1, 1));
        assert_eq!(
            (p[1].at, p[1].offset, p[1].length),
            (q(1, 1), q(1, 1), q(3, 1))
        );
        assert!(p[1].continues);
    }
}

#[test]
fn a_fine_drag_can_place_start_without_editing_or_changing_the_grid() {
    let (_folder, mut desk) = pair("drag-attack", (960.0, 500.0));
    let before = desk.screen.state.studio.undo_step();
    desk.key(Key::Command('t'), CMD);
    desk.click("Zoom in on transient");
    assert!(desk.get("Zoom in on transient").disabled);
    let [x, y, w, h] = desk.get("Transient").bounds;
    desk.pull((x + w / 2.0, y + h / 2.0), (5.0, 0.0));
    assert_eq!(desk.get("Transient").value, "1 of 3 · Drums · Frame 2122");
    desk.key(
        Key::Left,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    assert_eq!(desk.get("Transient").value, "1 of 3 · Drums · Frame 2121");
    desk.click("Set start here");
    assert_eq!(desk.screen.state.studio.start(), q(2_121, 24_000));
    assert_eq!(desk.screen.state.studio.undo_step(), before);
    desk.key(Key::Command('t'), CMD);
    assert_eq!(desk.get("Transient").value, "2 of 3 · Drums · Frame 24001");
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(desk.screen.state.studio.start(), q(2_121, 24_000));
    assert_eq!(desk.screen.state.studio.undo_step(), before);
}

#[test]
fn reverse_and_trim_show_the_part_that_still_plays() {
    let (_folder, mut desk) = pair("reverse-attack", (960.0, 500.0));
    desk.key(Key::Command('r'), CMD);
    desk.key(Key::Command('t'), CMD);
    assert_eq!(desk.get("Transient").value, "1 of 3 · Drums · Frame 12000");
    desk.click("Next transient");
    assert_eq!(desk.get("Transient").value, "2 of 3 · Drums · Frame 23998");
    desk.click("Trim to transient");
    desk.key(Key::Command('t'), CMD);
    assert_eq!(desk.get("Transient").value, "1 of 2 · Drums · Frame 23998");
    assert!(desk.get("Trim to transient").disabled);
    desk.key(Key::End, Mods::NONE);
    assert_eq!(desk.get("Transient").value, "2 of 2 · Drums · Frame 45882");
    desk.screen.state.act(Command::Undo);
    desk.screen.frame(0.1);
    assert!(desk.find("Transients").is_none());
}

#[test]
fn the_lead_in_moves_the_cut_before_the_attack_and_can_be_reset() {
    let (_folder, mut desk) = pair("lead-in", (840.0, 320.0));
    desk.key(Key::Command('t'), CMD);
    desk.click("64-frame lead-in");
    assert_eq!(desk.get("Transient").value, "1 of 3 · Drums · Frame 2053");
    assert!(desk.get("64-frame lead-in").disabled);
    desk.click("Reset transient");
    assert_eq!(desk.get("Transient").value, "1 of 3 · Drums · Frame 2117");
    desk.click("Next transient");
    desk.click("64-frame lead-in");
    desk.click("Trim to transient");
    let song = desk.screen.state.studio.project();
    for track in 0..2 {
        assert_eq!(song.tracks[track].placements[0].at, q(23_937, 24_000));
    }
}

#[test]
fn a_hit_can_become_the_start_of_two_independent_cycles_in_one_step() {
    let shift = Mods { shift: true, ..CMD };
    for (name, shortcut) in [("crop-hit-key", true), ("crop-hit-menu", false)] {
        let (_folder, mut desk) = pair(name, (1_080.0, 690.0));
        let clip = desk.screen.state.studio.project().tracks[1].placements[0].clip;
        desk.screen.state.act(Command::Edit(Edit::Notes {
            clip: clip as usize,
            remove: vec![],
            add: vec![project::Note {
                at: q(2, 1),
                length: q(1, 1),
                ..project::Note::default()
            }],
        }));
        desk.screen.frame(0.02);
        desk.key(Key::Command('a'), CMD);
        desk.key(Key::Command('t'), CMD);
        desk.key(Key::Right, Mods::NONE);
        desk.key(Key::Enter, Mods::NONE);
        let before = desk.screen.state.studio.project().clone();
        assert_eq!(before.tracks[0].placements[0].offset, q(24_001, 24_000));
        if shortcut {
            desk.key(Key::Command('j'), shift);
        } else {
            desk.click("Clip actions");
            let item = desk.get("Crop to selection");
            assert_eq!(item.role, "menu-item");
            assert!(!item.disabled);
            assert!(
                desk.screen
                    .accessibility_action_by_role(
                        "menu-item",
                        "Crop to selection",
                        Action::Click,
                        None
                    )
                    .unwrap()
            );
            desk.screen.frame(0.0);
        }
        let after = desk.screen.state.studio.project().clone();
        assert_eq!(after.clips.len(), before.clips.len() + 2);
        assert_eq!(after.sounds, before.sounds);
        for i in 0..2 {
            let placed = after.tracks[i].placements[0];
            let old = before.tracks[i].placements[0];
            assert_eq!(
                (placed.id, placed.at, placed.offset),
                (old.id, q(24_001, 24_000), Quarters::ZERO)
            );
            assert_eq!(placed.length, q(71_999, 24_000));
            assert_ne!(placed.clip, old.clip);
            assert_eq!(
                after.clips[old.clip as usize],
                before.clips[old.clip as usize]
            );
            let source = &after.clips[placed.clip as usize];
            assert_eq!(source.length, q(71_999, 24_000));
            if i == 0 {
                assert_eq!(source.sounds[0].at, Quarters::ZERO);
                assert_eq!(source.sounds[0].offset, q(24_001, 24_000));
            } else {
                assert_eq!(source.notes[0].at, q(23_999, 24_000));
            }
        }
        let chosen = |desk: &Desk| {
            desk.all()
                .iter()
                .filter(|(_, f)| f.selected && f.role.contains("option"))
                .count()
        };
        assert_eq!(chosen(&desk), 2);
        desk.click("Clip actions");
        assert!(desk.get("Crop to selection").disabled);
        desk.key(Key::Escape, Mods::NONE);
        desk.key(Key::Command('z'), CMD);
        assert_eq!(*desk.screen.state.studio.project(), before);
        assert_eq!(chosen(&desk), 2);
        desk.key(Key::Command('z'), shift);
        assert_eq!(*desk.screen.state.studio.project(), after);
        assert_eq!(chosen(&desk), 2);
    }
}
