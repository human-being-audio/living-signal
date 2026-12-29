//! Leave a phrase for its sound and return to the same edit.
use crate::Desk;
use project::Project;
use rune::{Key, Mods};

const LAUNCHER: &str = "Select Bass (track 1), Phrase A";
const ARRANGED: &str = "Bass (track 1), Phrase A at 1, 4 bars";
const ROLL: &str = "Notes of Phrase A";
const DEVICES: &str = "Devices for Bass (track 1)";
const BACK: &str = "Back to Bass (track 1), Phrase A";

fn two_basses() -> Project {
    use project::{
        Address, Clip, Control, Device, Note, Placement, Row, Settings, Slot, Track, What,
    };
    use timing::Quarters;

    let q = Quarters::whole;
    let clip0 = Clip {
        name: "Phrase A".into(),
        length: q(16),
        notes: vec![
            Note {
                at: q(0),
                length: q(1),
                key: 48,
                ..Note::default()
            },
            Note {
                at: q(8),
                length: q(1),
                key: 72,
                ..Note::default()
            },
        ],
        ..Clip::default()
    };
    let clip1 = Clip {
        name: "Phrase B".into(),
        length: q(4),
        notes: vec![Note {
            at: q(0),
            length: q(1),
            key: 60,
            ..Note::default()
        }],
        ..Clip::default()
    };
    let t0 = Track {
        name: "Bass".into(),
        devices: vec![
            Device::new("bass", Settings::new()),
            Device::new("drive", Settings::new()),
        ],
        placements: vec![Placement {
            clip: 0,
            at: q(0),
            length: q(16),
            ..Placement::default()
        }],
        ..Track::default()
    };
    let t1 = Track {
        name: "Bass".into(),
        devices: vec![Device::new("kick", Settings::new())],
        placements: vec![Placement {
            clip: 1,
            at: q(0),
            length: q(4),
            ..Placement::default()
        }],
        ..Track::default()
    };
    let t2 = Track {
        name: "Empty".into(),
        devices: vec![],
        ..Track::default()
    };
    let (id0, id1, id2) = (t0.id, t1.id, t2.id);
    let controls = [
        (id0, What::VOLUME),
        (id0, What::PAN),
        (id0, What::MUTED),
        (id1, What::VOLUME),
        (id1, What::PAN),
        (id2, What::VOLUME),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (id, what))| Control {
        name: format!("Lane {i}"),
        turns: Address::new(id, what),
        ..Control::default()
    })
    .collect();
    Project {
        tracks: vec![t0, t1, t2].into(),
        clips: vec![clip0, clip1].into(),
        scenes: vec![Row {
            name: "Scene 1".into(),
            slots: vec![Slot::Clip(0), Slot::Clip(1), Slot::Empty],
            ..Row::default()
        }]
        .into(),
        controls,
        ..Project::default()
    }
}

fn start(size: (f32, f32), arranged: bool) -> Desk {
    let mut d = Desk::with(two_basses(), size);
    d.click("Keys play Bass (track 1)");
    if arranged {
        d.click("Show Arrangement");
    }
    d.press(if arranged { ARRANGED } else { LAUNCHER }, 30., 2);
    d.get(ROLL);
    d
}

fn enter_note(d: &mut Desk) -> [f32; 4] {
    for key in [Key::Right, Key::Right, Key::Enter] {
        d.key(key, Mods::NONE);
    }
    assert_eq!(d.screen.state.studio.project().clips[0].notes.len(), 3);
    d.click("Zoom in on clip");
    d.click("Zoom in on clip");
    d.screen
        .update(|_, tx| tx.scroll_to_instant("notes", 180., 420.));
    d.screen.frame(0.);
    d.click("Show Chance");
    assert!(d.get("Show Chance").checked);
    let grid = d.get("Note grid of Phrase A").bounds;
    assert!(
        grid[2] > 3000. && grid[1] < d.get(ROLL).bounds[1] - 300.,
        "{grid:?}"
    );
    grid
}

fn resume(d: &mut Desk, grid: [f32; 4]) {
    assert_eq!(d.get("Note grid of Phrase A").bounds, grid);
    assert!(d.get("Show Chance").checked);
    assert_eq!(d.screen.state.studio.plays_on(), Some(0));
    assert!(!d.screen.state.studio.is_playing());
    let before = d.screen.state.studio.project().clone();
    d.key(Key::Up, Mods::NONE);
    let note = d.screen.state.studio.project().clips[0]
        .notes
        .iter()
        .find(|n| n.at == timing::Quarters::new(1, 2).expect("half a beat"))
        .expect("added note");
    assert_eq!(note.key, 61);
    d.key(Key::Command('z'), Mods::CMD);
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn a_device_edit_on_the_right_bass_keeps_the_note_and_both_scroll_axes() {
    let mut d = start((1280., 760.), false);
    let grid = enter_note(&mut d);
    let before = d.screen.state.studio.project().clone();
    d.click("Devices of Bass (track 1)");
    d.click("New device");
    d.click("Echo");
    assert_eq!(d.screen.state.studio.project().tracks[0].devices.len(), 3);
    assert_eq!(d.screen.state.studio.project().tracks[1].devices.len(), 1);
    d.click("Undo");
    d.click("Devices of Bass (track 2)");
    d.click("Devices of Bass (track 1)");
    d.press(LAUNCHER, 30., 2);
    assert_eq!(d.screen.state.studio.project(), &before);
    resume(&mut d, grid);
}

#[test]
fn either_view_can_switch_between_a_phrase_and_its_devices() {
    for arranged in [false, true] {
        let mut d = start((1280., 760.), arranged);
        d.click("Expand piano roll");
        d.click(if arranged {
            "Show Launcher"
        } else {
            "Show Arrangement"
        });
        d.get(ROLL);
        let grid = enter_note(&mut d);
        d.click(DEVICES);
        d.get("Automate mix on Bass (track 1)");
        d.click("Controls on Drive 2");
        d.key(Key::Escape, Mods::NONE);
        assert!(d.get("Controls on Drive 2").focused);
        d.click(BACK);
        resume(&mut d, grid);
    }
}

#[test]
fn the_return_trip_fits_above_the_notes_even_when_the_mixer_does_not() {
    for size in [(900., 400.), (1064., 320.)] {
        let mut d = start(size, false);
        for view in ["Show Arrangement", "Show Launcher"] {
            d.click(view);
            let [x, y, width, height] = d.get(DEVICES).bounds;
            assert!(
                x >= 0. && x + width <= size.0 && y >= 0. && y + height <= size.1 && width >= 44.
            );
            d.click(DEVICES);
            d.get("Bass (track 1) chain");
            d.click(BACK);
            d.get(ROLL);
        }
    }
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn a_waveform_has_the_same_route_and_the_same_position() {
    let (_folder, mut d) = crate::sounds::with_sound("device-round-trip", 3);
    d.key(Key::Enter, Mods::NONE);
    d.click("Zoom in on clip");
    d.screen
        .update(|_, tx| tx.scroll_to_instant("notes", 205., 250.));
    d.screen.frame(0.);
    let sound = d.get("Sound One").bounds;
    let grid = d.get("Note grid of One").bounds;
    let song = d.screen.state.studio.project().clone();
    d.click("Devices for Voice");
    d.get("Voice chain");
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get("Notes of One").focused);
    assert_eq!(d.get("Sound One").bounds, sound);
    assert_eq!(d.get("Note grid of One").bounds, grid);
    d.get("Edit sound of One");
    assert_eq!(d.screen.state.studio.project(), &song);
}

const DETAIL: Mods = Mods {
    cmd: true,
    alt: true,
    ..Mods::NONE
};

#[test]
fn shortcuts_bring_back_the_expanded_roll_and_do_not_switch_the_grid() {
    for arranged in [true, false] {
        let mut d = start((1280., 760.), arranged);
        d.click("Expand piano roll");
        d.get(DEVICES);
        let before = d.get("Clip grid").value;
        let area = d.get(ROLL).bounds;
        let step = d.screen.state.studio.undo_step();
        d.key(Key::Command('4'), DETAIL);
        assert!(d.get(BACK).focused);
        assert!(d.find(ROLL).is_none());
        d.key(Key::Command('3'), DETAIL);
        assert!(d.get(ROLL).focused);
        assert_eq!(d.get(ROLL).bounds, area);
        d.get("Dock piano roll");
        assert_eq!(d.get("Clip grid").value, before);
        assert_eq!(d.screen.state.studio.undo_step(), step);
        d.click(DEVICES);
        d.key(Key::Enter, Mods::NONE);
        assert!(d.get(ROLL).focused);
        assert!(d.find(BACK).is_none());
    }
}

#[test]
fn leaving_the_editor_in_the_other_view_returns_to_its_track() {
    for arranged in [true, false] {
        let mut d = start((1280., 760.), arranged);
        d.click(if arranged {
            "Show Launcher"
        } else {
            "Show Arrangement"
        });
        d.click("Close notes");
        let target = if arranged {
            "Devices of Bass (track 1)"
        } else {
            "Inputs and sends of Bass (track 1)"
        };
        assert!(d.get(target).focused);
        assert!(!d.screen.state.studio.is_playing());
        assert_eq!(d.screen.state.studio.plays_on(), Some(0));
    }
}

#[test]
fn either_view_reaches_an_empty_instrument_with_no_clip() {
    for arranged in [false, true] {
        let mut d = Desk::with(two_basses(), (1064., 550.));
        if arranged {
            d.click("Show Arrangement");
        }
        let before = d.screen.state.studio.project().clone();
        d.click("Devices of Empty");
        d.get("Empty chain");
        d.click("Instrument");
        d.get("Bass");
        d.key(Key::Escape, Mods::NONE);
        let [_, y, _, h] = d.get("Devices of Empty").bounds;
        assert!(
            y + h <= d.get("Empty chain").bounds[1],
            "{arranged} header ends at {}",
            y + h
        );
        d.click("Devices of Empty");
        assert!(d.find("Empty chain").is_none());
        assert_eq!(d.screen.state.studio.project(), &before);
    }
}

#[test]
fn losing_an_inspected_track_reveals_the_phrase_that_survived() {
    let mut d = start((1280., 760.), false);
    let grid = enter_note(&mut d);
    d.click(DEVICES);
    d.click("Devices of Bass (track 2)");
    d.screen
        .state
        .act(studio::Command::Edit(project::Edit::RemoveTrack(1)));
    d.screen.frame(0.);
    d.get("Devices for Bass");
    assert!(d.get(ROLL).focused);
    resume(&mut d, grid);
}

#[test]
fn moved_cells_and_undo_stay_attached_while_the_chain_is_in_front() {
    let mut d = start((1280., 760.), false);
    let grid = enter_note(&mut d);
    d.click(DEVICES);
    d.screen
        .state
        .act(studio::Command::Edit(project::Edit::MoveSlot {
            from: (0, 0),
            to: (2, 0),
        }));
    d.screen.frame(0.);
    d.get("Back to Empty, Phrase A");
    d.key(Key::Command('z'), Mods::CMD);
    d.click(BACK);
    resume(&mut d, grid);
}

#[test]
fn a_change_of_song_cannot_resurrect_the_previous_phrase() {
    let mut d = start((1280., 760.), false);
    d.click(DEVICES);
    d.screen.state.act(studio::Command::New);
    d.screen.frame(0.);
    d.key(Key::Command('3'), DETAIL);
    assert!(d.find(BACK).is_none() && d.find(ROLL).is_none());
    assert!(d.screen.state.studio.project().tracks.is_empty());
}

#[test]
fn inspecting_the_first_track_while_the_second_plays_does_not_swap_them() {
    let mut d = Desk::with(two_basses(), (1280., 760.));
    d.click("Keys play Bass (track 2)");
    d.click("Bass (track 2), Phrase B");
    d.wait(9600);
    let step = d.screen.state.studio.undo_step();
    d.press(LAUNCHER, 30., 2);
    d.click(DEVICES);
    d.get("Bass (track 1) chain");
    d.click(BACK);
    d.wait(9600);
    let studio = &d.screen.state.studio;
    assert_eq!(studio.plays_on(), Some(1));
    assert_eq!(studio.mark(1, 0), studio::Mark::Playing);
    assert_eq!(studio.mark(0, 0), studio::Mark::Ready);
    assert_eq!(studio.undo_step(), step);
}

#[test]
fn a_long_track_name_and_sixty_four_lanes_do_not_hide_the_way_back() {
    use project::{Slot, Track};
    let mut song = two_basses();
    let long = "Bass with a long descriptive label";
    song.tracks[0].name = long.into();
    for i in 3..64 {
        song.tracks.push(Track {
            name: format!("Part {i}"),
            ..Track::default()
        });
        song.scenes[0].slots.push(Slot::Empty);
    }
    for arranged in [false, true] {
        let mut d = Desk::with(song.clone(), (900., 400.));
        if arranged {
            d.click("Show Arrangement");
        }
        let name = if arranged {
            format!("{long}, Phrase A at 1, 4 bars")
        } else {
            format!("Select {long}, Phrase A")
        };
        d.press(&name, 30., 2);
        d.click(&format!("Devices for {long}"));
        d.click(&format!("Back to {long}, Phrase A"));
        assert!(d.get(ROLL).focused);
    }
}

#[test]
fn undo_and_redo_of_a_note_reselect_it_while_editing_devices() {
    let mut d = start((1280., 760.), false);
    let grid = enter_note(&mut d);
    d.click(DEVICES);
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project().clips[0].notes.len(), 2);
    d.click("Redo");
    assert_eq!(d.screen.state.studio.project().clips[0].notes.len(), 3);
    d.click(BACK);
    resume(&mut d, grid);
}

#[test]
fn both_detail_controls_stay_visible_when_the_dock_just_fits() {
    for width in [1000., 1064., 1199., 1220.] {
        let mut d = Desk::with(two_basses(), (width, 760.));
        d.click("Show Arrangement");
        d.key(Key::Command('a'), Mods::CMD);
        d.key(Key::Enter, Mods::NONE);
        for name in [
            "Active clip",
            DEVICES,
            "Clip grid",
            "Choose a sound for Phrase A",
            "Expand piano roll",
            "Close notes",
        ] {
            let [x, _, w, _] = d.get(name).bounds;
            assert!(
                x >= 0. && x + w <= width && w > 10.,
                "{width}: {name} at {x} width {w}"
            );
        }
        d.click(DEVICES);
        d.click(BACK);
        d.click("Close notes");
        assert!(d.find(ROLL).is_none());
    }
}

fn devices_open(d: &Desk) {
    d.get(BACK);
    d.get("Bass (track 1) chain");
    assert!(d.find(ROLL).is_none());
}

#[test]
fn escape_closes_the_latency_panel_and_leaves_edit_and_map_before_returning() {
    let mut d = start((1280., 760.), false);
    d.click(DEVICES);
    let latency = d
        .all()
        .into_iter()
        .find(|(s, f)| s.starts_with("Latency ") && f.role == "button")
        .unwrap()
        .0;
    d.click(&latency);
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get(&latency).focused);
    devices_open(&d);
    for mode in ["Edit", "Map"] {
        d.click(mode);
        if mode == "Map" {
            d.click("Play");
            assert!(d.screen.state.studio.learning().is_some());
            d.key(Key::Escape, Mods::NONE);
            assert!(d.screen.state.studio.learning().is_none());
            devices_open(&d);
        }
        d.key(Key::Escape, Mods::NONE);
        devices_open(&d);
    }
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get(ROLL).focused);
}

#[test]
fn escape_deselects_a_new_placement_but_ignores_the_one_that_opened_the_clip() {
    let mut d = start((1280., 760.), true);
    d.click(DEVICES);
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get(ROLL).focused);
    d.click(DEVICES);
    d.press(ARRANGED, 30., 1);
    d.key(Key::Escape, Mods::NONE);
    devices_open(&d);
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get(ROLL).focused);
}

#[test]
fn a_narrow_expanded_roll_leaves_all_the_note_controls_and_devices_in_reach() {
    for arranged in [false, true] {
        for (width, height) in [
            (900., 400.),
            (940., 440.),
            (1000., 440.),
            (1064., 320.),
            (1064., 550.),
            (1280., 760.),
        ] {
            let mut d = start((width, height), arranged);
            d.click("Expand piano roll");
            for library in [false, true] {
                if library {
                    d.click("Device browser");
                }
                let left = if library {
                    let [x, _, w, _] = d.get("Search devices").bounds;
                    x + w
                } else {
                    0.
                };
                if width <= 900. && library {
                    let [x, _, w, _] = d.get("Choose a sound for Phrase A").bounds;
                    assert!(x + w <= d.get(DEVICES).bounds[0]);
                }
                for name in [
                    "One semitone lower",
                    "One step longer",
                    "Add note",
                    DEVICES,
                    "Close notes",
                    "Dock piano roll",
                ] {
                    let [x, y, w, tall] = d.get(name).bounds;
                    assert!(
                        x >= left
                            && x + w <= width
                            && w >= 24.
                            && y + tall <= height
                            && tall >= 24.,
                        "{name} at {x}, right {} on {width} with browser {library}, arranged {arranged}",
                        x + w
                    );
                }
            }
            d.click("Add note");
            assert_eq!(d.screen.state.studio.project().clips[0].notes.len(), 3);
            d.click(DEVICES);
            d.click(BACK);
            assert!(d.get(ROLL).focused);
        }
    }
}

#[test]
fn a_search_in_the_dock_keeps_the_same_edit_when_the_side_column_moves() {
    let mut d = start((1280., 760.), false);
    let grid = enter_note(&mut d);
    d.click("Device browser");
    d.screen.frame(0.);
    d.key(Key::Escape, Mods::NONE);
    d.screen.frame(0.);
    assert_eq!(d.get("Note grid of Phrase A").bounds, grid);
}
