//! Real presses through Rune. Nothing touches the song until release.
use super::{Desk, Key, Mods, jam};
use project::{
    Address, Control, Device, Edit, Id, Layer, Project, Settings, Slot, Step, Track, What,
    racks::{INSTRUMENT, NOTES},
};
use studio::Command;
use timing::Quarters;

const SOURCE: &str = "Select Drums, Rolling";
const EMPTY: &str = "Empty slot on Drums in Break";

fn centre(d: &Desk, name: &str) -> (f32, f32) {
    let [x, y, width, height] = d.get(name).bounds;
    (x + width / 2., y + height / 2.)
}

fn carry(d: &mut Desk, from: (f32, f32), to: (f32, f32)) {
    d.screen.pointer_down(from.0, from.1);
    d.screen
        .pointer_move(f32::midpoint(from.0, to.0), f32::midpoint(from.1, to.1));
    d.screen.frame(0.);
    d.screen.pointer_move(to.0, to.1);
    d.screen.frame(0.);
}

fn release(d: &mut Desk, to: (f32, f32)) {
    d.screen.pointer_up(to.0, to.1);
    d.screen.frame(0.);
}

#[test]
fn a_clip_moves_on_release_and_undo_restores_both_slots() {
    let mut d = Desk::with(jam(), (1100., 640.));
    let original = d.screen.state.studio.project().clone();
    let from = centre(&d, SOURCE);
    let to = centre(&d, EMPTY);
    carry(&mut d, from, to);
    assert_eq!(d.screen.state.studio.project(), &original);
    release(&mut d, to);
    let studio = &d.screen.state.studio;
    assert_eq!(studio.slot(0, 0), Slot::Empty);
    assert_eq!(studio.slot(0, 2), Slot::Clip(2));
    assert!(!studio.is_playing());
    assert!(d.get(SOURCE).checked);
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &original);
    d.click("Redo");
    assert_eq!(d.screen.state.studio.slot(0, 2), Slot::Clip(2));
}

#[test]
fn escape_an_occupied_target_and_an_intervening_edit_all_cancel_the_move() {
    let mut d = Desk::with(jam(), (1100., 640.));
    let original = d.screen.state.studio.project().clone();
    let from = centre(&d, SOURCE);
    let to = centre(&d, EMPTY);
    carry(&mut d, from, to);
    d.key(Key::Escape, Mods::NONE);
    release(&mut d, to);
    assert_eq!(d.screen.state.studio.project(), &original);
    let occupied = centre(&d, "Select Bass, Stabs");
    carry(&mut d, from, occupied);
    release(&mut d, occupied);
    assert_eq!(d.screen.state.studio.project(), &original);
    assert!(!d.screen.state.studio.is_playing());
    carry(&mut d, from, to);
    d.screen.state.act(Command::Edit(Edit::AddTrack));
    d.screen.frame(0.);
    release(&mut d, to);
    assert_eq!(d.screen.state.studio.slot(0, 0), Slot::Clip(2));
    assert_eq!(d.screen.state.studio.slot(0, 2), Slot::Empty);
}

#[test]
fn an_empty_slot_can_receive_a_selection_without_dragging() {
    let mut d = Desk::with(jam(), (1100., 640.));
    d.click(SOURCE);
    let (x, y) = centre(&d, EMPTY);
    d.screen.secondary_down(x, y);
    d.screen.secondary_up(x, y);
    d.screen.frame(0.);
    d.click("Move selected clip here");
    assert_eq!(d.screen.state.studio.slot(0, 0), Slot::Empty);
    assert_eq!(d.screen.state.studio.slot(0, 2), Slot::Clip(2));
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn drag_an_effect_past_a_neighbour_without_changing_any_settings() {
    let mut d = Desk::with(jam(), (1250., 740.));
    d.click("Devices of Mix");
    d.click("New device");
    d.click("Drive");
    let before = d.screen.state.studio.project().clone();
    let [x, y, _, _] = d.get("Drive 2").bounds;
    let [left, top, _, h] = d.get("Soft clipper 1").bounds;
    let to = (left + 16., top + h / 2.);
    carry(&mut d, (x + 24., y + 16.), to);
    assert_eq!(d.get("Devices of Mix").value, "Soft clipper, Drive");
    release(&mut d, to);
    assert_eq!(d.get("Devices of Mix").value, "Drive, Soft clipper");
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn an_effect_can_cross_two_neighbours_and_never_cross_the_instrument() {
    let mut d = Desk::with(jam(), (1400., 740.));
    d.click("Devices of Mix");
    for effect in ["Drive", "Echo"] {
        d.click("New device");
        d.click(effect);
    }
    let [x, y, _, _] = d.get("Soft clipper 1").bounds;
    let [left, top, width, h] = d.get("Echo 3").bounds;
    let to = (left + width - 14., top + h / 2.);
    carry(&mut d, (x + 24., y + 16.), to);
    release(&mut d, to);
    assert_eq!(d.get("Devices of Mix").value, "Drive, Echo, Soft clipper");
    d.click("Devices of Bass");
    let before = d.screen.state.studio.project().clone();
    let [x, y, _, _] = d.get("Drive 2").bounds;
    let [left, top, _, h] = d.get("Bass 1").bounds;
    let to = (left + 15., top + h / 2.);
    carry(&mut d, (x + 24., y + 16.), to);
    release(&mut d, to);
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn opening_a_copy_cannot_carry_over_the_source_for_a_move() {
    let folder = super::sounds::Folder::new("slot-selection");
    let path = folder.0.join("Copy.song");
    let song = jam();
    project::save(&path, &song).unwrap();
    let mut d = Desk::with(song, (1100., 640.));
    d.click(SOURCE);
    assert!(d.get(SOURCE).checked);
    d.screen.state.act(Command::Open(path.clone()));
    d.screen.frame(0.);
    assert_eq!(d.screen.state.studio.path(), Some(path.as_path()));
    assert!(!d.get(SOURCE).checked);
    let (x, y) = centre(&d, EMPTY);
    d.screen.secondary_down(x, y);
    d.screen.secondary_up(x, y);
    d.screen.frame(0.);
    assert!(d.find("New clip").is_some());
    assert!(d.find("Move selected clip here").is_none());
}

#[test]
fn a_docked_roll_follows_the_dragged_cell_through_undo_even_when_linked() {
    let mut song = jam();
    song.scenes[1].slots[0] = Slot::Clip(2);
    let mut d = Desk::with(song, (1280., 760.));
    let first = "Select Drums, Rolling in Drop";
    d.press(first, 30., 2);
    d.get("Notes of Rolling");
    d.click("Show Chance");
    let from = centre(&d, first);
    let to = centre(&d, EMPTY);
    carry(&mut d, from, to);
    release(&mut d, to);
    assert_eq!(d.screen.state.studio.slot(0, 2), Slot::Clip(2));
    for (action, row) in [(None, 2), (Some("Undo"), 0), (Some("Redo"), 2)] {
        if let Some(name) = action {
            d.click(name);
        }
        assert_eq!(d.screen.state.studio.slot(0, row), Slot::Clip(2));
        d.get("Notes of Rolling");
        assert!(d.get("Show Chance").checked);
    }
    d.click("Expand piano roll");
    d.click("Close notes");
    assert!(d.get("Select Drums, Rolling in Break").focused);
    assert!(!d.screen.state.studio.is_playing());
}

fn header(d: &Desk, name: &str) -> (f32, f32) {
    let [x, y, _, _] = d.get(name).bounds;
    (x + 24., y + 16.)
}

fn hover(d: &mut Desk, from: (f32, f32), to: (f32, f32)) {
    carry(d, from, to);
    d.screen.frame(0.1);
}

fn gap_highlighted(d: &Desk, name: &str) -> bool {
    let want = d.get(name).bounds.map(|n| n * 2.0);
    d.screen.instances().iter().any(|p| {
        p.params[0] > 0.0
            && p.border[3] > 0.0
            && p.rect
                .iter()
                .zip(want)
                .all(|(got, expected)| (got - expected).abs() <= 2.0)
    })
}

fn lookahead(name: &str, frames: u32) -> Device {
    let settings = [
        ("name".into(), name.into()),
        ("frames".into(), frames.into()),
    ];
    Device::new("lookahead", settings.into_iter().collect())
}

#[test]
fn moving_an_effect_to_the_gap_after_an_instrument_matches_dropping_before_the_first_effect() {
    let mut song = jam();
    song.controls[0]
        .steps
        .push(Step::new(Quarters::new(4, 1).expect("4 beats"), 1.0));
    let mut d = Desk::with(song, (1400., 760.));
    d.click("Keys play Bass");
    d.click("Devices of Bass");
    d.click("Device browser");
    let before = d.screen.state.studio.project().clone();
    let bass_id = before.tracks[1].devices[0].id;
    let drive_id = before.tracks[1].devices[1].id;
    let eq_id = before.tracks[1].devices[2].id;
    let gap = "Insert after Bass 1";
    assert!(!gap_highlighted(&d, gap));

    // Drag Equalizer 3 onto the gap directly after Bass 1.
    let from = header(&d, "Equalizer 3");
    let to = centre(&d, gap);
    hover(&mut d, from, to);
    assert_eq!(d.screen.state.studio.project(), &before);
    assert!(gap_highlighted(&d, gap));
    release(&mut d, to);
    assert!(!gap_highlighted(&d, gap));
    let after_gap = d.screen.state.studio.project().clone();
    assert_eq!(
        d.get("Devices of Bass").value,
        "Bass, Equalizer, Drive, Spectral, Gate, Ducker"
    );
    let ids: Vec<_> = after_gap.tracks[1].devices[..3]
        .iter()
        .map(|dev| dev.id)
        .collect();
    assert_eq!(ids, [bass_id, eq_id, drive_id]);
    assert!(after_gap.tracks[1].devices[0].is_instrument());
    assert_eq!(after_gap.controls, before.controls);
    assert_eq!(d.screen.state.studio.plays_on(), Some(1));
    assert!(!d.screen.state.studio.is_playing());
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &before);

    // Dropping Equalizer 3 on the left edge of Drive 2 gives the same result.
    let from = header(&d, "Equalizer 3");
    let [left, top, _, h] = d.get("Drive 2").bounds;
    let before_drive = (left + 16., top + h / 2.);
    hover(&mut d, from, before_drive);
    assert_eq!(d.screen.state.studio.project(), &before);
    release(&mut d, before_drive);
    assert_eq!(d.screen.state.studio.project(), &after_gap);
    assert_eq!(d.screen.state.studio.plays_on(), Some(1));
    assert!(!d.screen.state.studio.is_playing());
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &before);

    // Cancelling over the gap clears feedback and leaves the song untouched.
    let step = d.screen.state.studio.undo_step();
    let from = header(&d, "Equalizer 3");
    let to = centre(&d, gap);
    hover(&mut d, from, to);
    assert!(gap_highlighted(&d, gap));
    d.key(Key::Escape, Mods::NONE);
    release(&mut d, to);
    assert!(!gap_highlighted(&d, gap));
    assert_eq!(d.screen.state.studio.project(), &before);
    assert_eq!(d.screen.state.studio.undo_step(), step);

    // Adjacent no-op: Drive 2 is already immediately after Bass 1.
    let from = header(&d, "Drive 2");
    hover(&mut d, from, to);
    assert!(!gap_highlighted(&d, gap));
    release(&mut d, to);
    assert_eq!(d.screen.state.studio.project(), &before);
    assert_eq!(d.screen.state.studio.undo_step(), step);
}

#[test]
fn illegal_effect_reorders_stay_blocked_around_the_instrument_and_across_tracks() {
    let mut d = Desk::with(jam(), (1400., 760.));
    d.click("Keys play Bass");
    d.click("Devices of Bass");
    d.click("Device browser");
    let before = d.screen.state.studio.project().clone();
    let step = d.screen.state.studio.undo_step();

    // Drop before the instrument stays invalid.
    let from = header(&d, "Equalizer 3");
    let [left, top, _, h] = d.get("Bass 1").bounds;
    let before_bass = (left + 15., top + h / 2.);
    hover(&mut d, from, before_bass);
    release(&mut d, before_bass);
    assert_eq!(d.screen.state.studio.project(), &before);
    assert_eq!(d.screen.state.studio.undo_step(), step);

    // Cross-track drop onto another track header or New track stays invalid.
    for target in ["Keys play Drums", "Drop device on a new track"] {
        let to = centre(&d, target);
        hover(&mut d, from, to);
        release(&mut d, to);
        assert_eq!(d.screen.state.studio.project(), &before);
        assert_eq!(d.screen.state.studio.undo_step(), step);
    }

    // A note rack cannot cross the instrument into the gap after it, and an
    // audio effect cannot move onto the note rack before the instrument.
    let note_rack = Device::rack(NOTES, vec![Layer::new("Keys")]);
    let track = Track {
        name: "Lead".into(),
        devices: vec![
            note_rack,
            Device::new("bass", Settings::new()),
            Device::new("drive", Settings::new()),
            lookahead("Equalizer", 2_048),
        ],
        ..Track::default()
    };
    let mut d = Desk::with(
        Project {
            tracks: vec![track].into(),
            ..Project::default()
        },
        (1400., 760.),
    );
    d.click("Devices of Lead");
    d.click("Device browser");
    let before = d.screen.state.studio.project().clone();
    let gap = "Insert after Bass 2";
    let from_notes = header(&d, "Note rack 1");
    let to_gap = centre(&d, gap);
    hover(&mut d, from_notes, to_gap);
    assert!(!gap_highlighted(&d, gap));
    release(&mut d, to_gap);
    assert_eq!(d.screen.state.studio.project(), &before);

    let from_eq = header(&d, "Equalizer 4");
    let [left, top, _, h] = d.get("Note rack 1").bounds;
    let to_notes = (left + 16., top + h / 2.);
    hover(&mut d, from_eq, to_notes);
    release(&mut d, to_notes);
    assert_eq!(d.screen.state.studio.project(), &before);
}

fn nested_rack_project() -> (Project, Layer, [Id; 3]) {
    let low = Layer::new("Low");
    let high = Layer::new("High");
    let rack = Device::rack(INSTRUMENT, vec![low.clone(), high.clone()]);
    let low_bass = Device::new("bass", Settings::new()).inside(&low);
    let low_drive = Device::new("drive", Settings::new()).inside(&low);
    let low_eq = lookahead("Equalizer", 2_048).inside(&low);
    let high_bass = Device::new("bass", Settings::new()).inside(&high);
    let high_gate = Device::new("gate", Settings::new()).inside(&high);
    let outer_drive = Device::new("drive", Settings::new());
    let outer_echo = studio::KNOWN
        .iter()
        .find(|k| k.kind == "echo")
        .expect("echo device")
        .device();
    let control = Control {
        name: "Oversampling".into(),
        turns: Address::new(low_drive.id, What::OVERSAMPLING),
        steps: vec![Step::new(Quarters::new(2, 1).expect("2 beats"), 1.0)],
        ..Control::default()
    };
    let ids = [low_bass.id, low_drive.id, low_eq.id];
    let track = Track {
        name: "Pair".into(),
        devices: vec![
            rack,
            low_bass,
            low_drive,
            low_eq,
            high_bass,
            high_gate,
            outer_drive,
            outer_echo,
        ],
        ..Track::default()
    };
    let project = Project {
        tracks: vec![track].into(),
        controls: vec![control],
        ..Project::default()
    };
    (project, low, ids)
}

#[test]
fn moving_an_effect_to_the_first_gap_in_a_nested_chain_respects_rack_boundaries() {
    let (project, low, [low_bass_id, low_drive_id, low_eq_id]) = nested_rack_project();
    let mut d = Desk::with(project, (1400., 760.));
    d.click("Keys play Pair");
    d.click("Devices of Pair");
    d.click("Device browser");
    let outer_before = d.screen.state.studio.project().clone();

    // Outer chain: drop before the instrument rack stays invalid, adjacent
    // outer Drive onto the gap after the rack is a no-op, and outer Echo moves
    // directly after the rack without entering it.
    let outer_gap = "Insert after Instrument rack 1";
    let from_echo = header(&d, "Echo 8");
    let [left, top, _, h] = d.get("Instrument rack 1").bounds;
    let before_rack = (left + 15., top + h / 2.);
    hover(&mut d, from_echo, before_rack);
    release(&mut d, before_rack);
    assert_eq!(d.screen.state.studio.project(), &outer_before);

    let from_outer_drive = header(&d, "Drive 7");
    let to_outer_gap = centre(&d, outer_gap);
    hover(&mut d, from_outer_drive, to_outer_gap);
    assert!(!gap_highlighted(&d, outer_gap));
    release(&mut d, to_outer_gap);
    assert_eq!(d.screen.state.studio.project(), &outer_before);

    hover(&mut d, from_echo, to_outer_gap);
    assert_eq!(
        d.get("Drop position").value,
        "Move Echo 8 on Pair, position 2 of 3"
    );
    assert!(gap_highlighted(&d, outer_gap));
    release(&mut d, to_outer_gap);
    assert!(!gap_highlighted(&d, outer_gap));
    let devices = &d.screen.state.studio.project().tracks[0].devices;
    assert_eq!(devices[6].kind, "echo");
    assert_eq!(devices[6].layer, None);
    assert_eq!(devices[7].kind, "drive");
    assert_eq!(devices[..6], outer_before.tracks[0].devices[..6]);
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &outer_before);

    // Enter nested layer Low: Bass 2, Drive 3, Equalizer 4.
    d.click("Chains of Instrument rack 1");
    d.click("Devices in chain 1 · Low");
    let nested_before = d.screen.state.studio.project().clone();
    let nested_gap = "Insert after Bass 2";
    assert!(!gap_highlighted(&d, nested_gap));

    // Adjacent no-op inside Low.
    let from_low_drive = header(&d, "Drive 3");
    let to_nested_gap = centre(&d, nested_gap);
    hover(&mut d, from_low_drive, to_nested_gap);
    assert!(!gap_highlighted(&d, nested_gap));
    release(&mut d, to_nested_gap);
    assert_eq!(d.screen.state.studio.project(), &nested_before);

    // Drop before nested Bass 2 stays invalid.
    let from_low_eq = header(&d, "Equalizer 4");
    let [left, top, _, h] = d.get("Bass 2").bounds;
    let before_low_bass = (left + 15., top + h / 2.);
    hover(&mut d, from_low_eq, before_low_bass);
    release(&mut d, before_low_bass);
    assert_eq!(d.screen.state.studio.project(), &nested_before);

    // Move Equalizer 4 into the first gap after Bass 2 inside Low.
    hover(&mut d, from_low_eq, to_nested_gap);
    assert_eq!(
        d.get("Drop position").value,
        "Move Equalizer 4 on Pair · Instrument rack 1 · 1 Low, position 2 of 3"
    );
    assert_eq!(d.screen.state.studio.project(), &nested_before);
    assert!(gap_highlighted(&d, nested_gap));
    release(&mut d, to_nested_gap);
    assert!(!gap_highlighted(&d, nested_gap));
    let after_nested = d.screen.state.studio.project().clone();
    let devs = &after_nested.tracks[0].devices;
    assert_eq!(
        [devs[1].id, devs[2].id, devs[3].id],
        [low_bass_id, low_eq_id, low_drive_id]
    );
    assert!(devs[1..=3].iter().all(|dev| dev.layer == Some(low.id)));
    assert_eq!(devs[4..], nested_before.tracks[0].devices[4..]);
    assert_eq!(after_nested.controls, nested_before.controls);
    assert_eq!(d.screen.state.studio.plays_on(), Some(0));
    assert!(!d.screen.state.studio.is_playing());
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &nested_before);

    // Crossing a rack boundary (dropping onto the outer track header, or
    // leaving the layer mid-drag) leaves the song untouched.
    let to_header = centre(&d, "Keys play Pair");
    hover(&mut d, from_low_eq, to_header);
    release(&mut d, to_header);
    assert_eq!(d.screen.state.studio.project(), &nested_before);

    hover(&mut d, from_low_eq, to_nested_gap);
    d.screen.state.show_devices(0);
    d.screen.pointer_move(to_outer_gap.0, to_outer_gap.1);
    d.screen.frame(0.1);
    assert!(d.find(outer_gap).is_some());
    assert!(d.find("Drop position").is_none());
    assert!(!gap_highlighted(&d, outer_gap));
    release(&mut d, to_outer_gap);
    assert_eq!(d.screen.state.studio.project(), &nested_before);
}

/// Measure the drop outline in device pixels, at the desk's double scale.
fn slot_outline(d: &Desk, bounds: [f32; 4]) -> bool {
    let want = bounds.map(|n| 2.0 * n);
    d.screen.instances().iter().any(|p| {
        p.params[0] >= 4.0
            && p.border[3] > 0.0
            && p.rect
                .iter()
                .zip(want)
                .all(|(got, expected)| (got - expected).abs() <= 2.0)
    })
}

#[test]
fn an_unreadable_action_never_offers_a_drop_or_a_new_clip() {
    let mut file: serde_json::Value = serde_json::from_str(&jam().to_text()).unwrap();
    let id = file["tracks"][0]["id"].as_str().unwrap().to_owned();
    file["scenes"][2]["slots"][&id] = serde_json::json!({"does":"breathe", "later":198});
    let project = Project::read(&file.to_string()).unwrap().project;
    let mut d = Desk::with(project, (1100., 640.));
    let before = d.screen.state.studio.project().clone();
    let kept = "Unavailable action on Drums in Break";
    let target = d.get(kept);
    assert!(target.description.contains("kept"));
    assert!(d.find(EMPTY).is_none());
    let from = centre(&d, SOURCE);
    let to = centre(&d, kept);
    hover(&mut d, from, to);
    assert!(!slot_outline(&d, target.bounds));
    release(&mut d, to);
    d.click(kept);
    d.click(kept);
    assert_eq!(d.screen.state.studio.project(), &before);
    d.click(SOURCE);
    d.screen.secondary_down(to.0, to.1);
    d.screen.secondary_up(to.0, to.1);
    d.screen.frame(0.);
    assert!(d.find("Move selected clip here").is_none());
    assert!(d.find("New clip").is_none());
    assert!(d.find("Show devices").is_some());
    assert_eq!(d.screen.state.studio.project(), &before);
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn only_a_real_empty_slot_lights_up_and_the_action_moves_intact() {
    let mut file: serde_json::Value = serde_json::from_str(&jam().to_text()).unwrap();
    let id = file["tracks"][0]["id"].as_str().unwrap().to_owned();
    file["scenes"][0]["slots"][&id]["later"] = 193.into();
    let project = Project::read(&file.to_string()).unwrap().project;
    let mut d = Desk::with(project, (1100., 640.));
    let from = centre(&d, SOURCE);
    let to = centre(&d, EMPTY);
    let bounds = d.get(EMPTY).bounds;
    assert!(!slot_outline(&d, bounds));
    hover(&mut d, from, to);
    assert!(slot_outline(&d, bounds));
    release(&mut d, to);
    let text = d.screen.state.studio.project().to_text();
    let moved: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        moved["scenes"][2]["slots"][&id],
        file["scenes"][0]["slots"][&id]
    );
    assert!(moved["scenes"][0]["slots"][&id].is_null());
}
