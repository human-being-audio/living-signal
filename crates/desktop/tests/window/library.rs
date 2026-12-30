//! A device can be the first choice, before there is a track to select.
mod focus;
mod search;

use crate::{Desk, jam};
use project::{Format, Project};
use rune::{Key, Mods};
use studio::{GivenUp, Listed, Rehearsal, Studio, Understudies};

const VST: &str = "Daybreak, North, VST3, Instrument";
const CLAP: &str = "Daybreak, North, CLAP, Instrument";
const EFFECT: &str = "Mist, North, CLAP, Audio effect";
const OPEN: &str = "Device browser";
const SEARCH: &str = "Search devices";

fn instruments(project: Project) -> Desk {
    hosted(project).0
}

fn hosted(project: Project) -> (Desk, Understudies) {
    let plugin = |name: &str, format, instrument| Listed {
        name: name.into(),
        vendor: "North".into(),
        format,
        is_instrument: instrument,
        id: format!("test.{name}"),
    };
    let listed = vec![
        plugin("Daybreak", Format::Vst3, true),
        plugin("Daybreak", Format::Clap, true),
        plugin("Mist", Format::Clap, false),
    ];
    let failed = vec![GivenUp {
        name: "Absent.vst3".into(),
        why: "Could not start".into(),
    }];
    let room = Rehearsal::default();
    let rack = Understudies::having(listed, failed);
    let studio = Studio::new(project, Box::new(room.clone())).with(Box::new(rack.clone()));
    (Desk::around(studio, room, (1_250., 760.)), rack)
}

#[test]
fn find_a_vst_instrument_by_maker_and_start_a_track_from_the_keyboard() {
    let mut desk = instruments(Project::default());
    let before = desk.screen.state.studio.project().clone();
    desk.click(OPEN);
    assert!(desk.get(SEARCH).focused);
    desk.letters("north day vst3 inst");
    assert_eq!(desk.get(SEARCH).value, "north day vst3 inst");
    assert!(desk.find(CLAP).is_none());
    assert!(desk.find(EFFECT).is_none());
    assert!(desk.get(VST).selected);
    assert!(desk.screen.state.studio.project().tracks.is_empty());
    desk.key(Key::Enter, Mods::NONE);
    let studio = &desk.screen.state.studio;
    let song = studio.project();
    assert_eq!(song.tracks.len(), 1);
    assert_eq!(song.scenes.len(), 1);
    assert_eq!(song.tracks[0].name, "Daybreak");
    assert!(song.tracks[0].devices[0].is_instrument());
    assert_eq!(song.plugins()[0].format, Format::Vst3);
    assert!(!studio.is_playing());
    assert!(desk.find("Daybreak chain").is_some());
    let mut reopened = Project::from_text(&song.to_text()).unwrap();
    reopened.plug_in(&mut 1);
    assert_eq!(reopened.plugins()[0].format, Format::Vst3);
    assert_eq!(reopened.plugins()[0].id, "test.Daybreak");
    desk.click("Undo");
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn a_double_click_starts_a_track_in_the_arrangement_without_a_launcher_scene() {
    let mut desk = instruments(Project::default());
    desk.screen.state.show_arrangement();
    desk.wait(0);
    desk.key(
        Key::Command('b'),
        Mods {
            cmd: true,
            alt: true,
            ..Mods::NONE
        },
    );
    desk.click("Instruments");
    desk.click("VST3");
    assert!(desk.find(CLAP).is_none());
    desk.click(VST);
    assert!(desk.get(VST).focused);
    assert!(desk.screen.state.studio.project().tracks.is_empty());
    desk.click(VST);
    let song = desk.screen.state.studio.project();
    assert_eq!(song.tracks.len(), 1);
    assert!(song.scenes.is_empty());
    assert!(song.clips.is_empty());
    assert_eq!(song.plugins()[0].format, Format::Vst3);
    assert!(!desk.screen.state.studio.is_playing());
}

#[test]
fn no_host_and_no_match_are_different_and_only_a_host_can_retry() {
    let mut silent = Desk::with(jam(), (1100., 640.));
    silent.click(OPEN);
    silent.letters("vst3");
    assert!(silent.find("No plugin host in this rehearsal").is_some());
    assert!(silent.find("Rescan plugins").is_none());
    silent.key(Key::Escape, Mods::NONE);
    assert!(silent.find(SEARCH).is_none());

    let mut desk = instruments(jam());
    desk.click(OPEN);
    desk.letters("no such plugin");
    assert!(desk.find("No matching devices").is_some());
    desk.click("Clear device search");
    desk.letters("absent");
    assert!(desk.find("Absent.vst3, Could not start").is_some());
    desk.click("Rescan plugins");
    assert!(desk.find("Absent.vst3, Could not start").is_none());
    assert!(!desk.screen.state.studio.is_playing());
}

const NEW: &str = "Drop device on a new track";
const DRIVE: &str = "Drive, Built-in, Audio effect";
const ECHO: &str = "Echo, Built-in, Audio effect";

fn carry(d: &mut Desk, from: &str, to: &str, fraction: f32, cancel: bool) {
    let [x, y, width, height] = d.get(from).bounds;
    let [left, top, target_width, target_height] = d.get(to).bounds;
    let (x, y) = (x + width / 2., y + height / 2.);
    let (tx, ty) = (left + fraction * target_width, top + target_height / 2.);
    let before = d.screen.state.studio.undo_step();
    d.screen.pointer_down(x, y);
    d.screen
        .pointer_move(f32::midpoint(x, tx), f32::midpoint(y, ty));
    d.screen.frame(0.);
    d.screen.pointer_move(tx, ty);
    d.screen.frame(0.);
    assert_eq!(d.screen.state.studio.undo_step(), before);
    if cancel {
        d.key(Key::Escape, Mods::NONE);
    }
    d.screen.pointer_up(tx, ty);
    d.screen.frame(0.);
    d.screen.frame(0.);
}

#[test]
fn dragging_to_an_empty_area_starts_a_track_and_can_be_cancelled() {
    for launcher in [true, false] {
        let mut d = instruments(Project::default());
        if !launcher {
            d.click("Show Arrangement");
        }
        d.click("Choose an instrument");
        d.click("VST3");
        carry(&mut d, VST, NEW, 0.5, true);
        assert!(d.screen.state.studio.project().tracks.is_empty());
        assert!(d.screen.state.studio.undo_step().is_none());
        carry(&mut d, VST, NEW, 0.5, false);
        let song = d.screen.state.studio.project();
        assert_eq!(song.tracks.len(), 1);
        assert_eq!(song.plugins()[0].format, Format::Vst3);
        assert!(!d.screen.state.studio.is_playing());
        d.click("New clip on Daybreak");
        let song = d.screen.state.studio.project();
        assert_eq!(song.clips.len(), 1);
        assert_eq!(song.tracks[0].placements.len(), usize::from(!launcher));
        assert_eq!(song.scenes.len(), usize::from(launcher));
        assert!(d.get("Notes of Clip 1").focused);
        d.click("Undo");
        assert!(d.screen.state.studio.project().clips.is_empty());
        assert_eq!(d.screen.state.studio.project().tracks.len(), 1);
    }
}

#[test]
fn an_instrument_belongs_on_an_empty_track_or_an_explicit_instrument_card() {
    let mut song = jam();
    song.tracks[0].devices.clear();
    let mut d = instruments(song);
    let before = d.screen.state.studio.project().clone();
    d.click(OPEN);
    d.click("VST3");
    carry(&mut d, VST, "Keys play Bass", 0.5, false);
    assert_eq!(d.screen.state.studio.project(), &before);
    carry(&mut d, VST, "Keys play Drums", 0.5, false);
    let s = d.screen.state.studio.project();
    assert_eq!(s.tracks[0].devices.len(), 1);
    assert!(s.tracks[0].devices[0].is_instrument());
    assert_eq!(s.plugins()[0].format, Format::Vst3);
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &before);
    d.click("Devices of Bass");
    carry(&mut d, VST, "Bass 1", 0.5, false);
    let s = d.screen.state.studio.project();
    assert_eq!(s.plugins()[0].format, Format::Vst3);
    assert_eq!(s.tracks[1].devices[1..], before.tracks[1].devices[1..]);
    assert_eq!(s.clips, before.clips);
    assert!(!d.screen.state.studio.is_playing());
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn a_mix_accepts_effects_on_either_edge_but_never_an_instrument() {
    let mut d = instruments(jam());
    d.click("Devices of Mix");
    d.click(OPEN);
    let before = d.screen.state.studio.project().clone();
    carry(&mut d, VST, "Soft clipper 1", 0.2, false);
    assert_eq!(d.screen.state.studio.project(), &before);
    carry(&mut d, DRIVE, "Soft clipper 1", 0.2, false);
    assert_eq!(d.get("Devices of Mix").value, "Drive, Soft clipper");
    carry(&mut d, ECHO, "Soft clipper 2", 0.8, false);
    assert_eq!(d.get("Devices of Mix").value, "Drive, Soft clipper, Echo");
    d.click("Undo");
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn a_visible_gap_accepts_the_drop_and_also_opens_a_filtered_browser() {
    let mut d = instruments(jam());
    d.click("Devices of Bass");
    d.click(OPEN);
    let before = d.screen.state.studio.project().clone();
    carry(&mut d, ECHO, "Insert after Bass 1", 0.5, false);
    assert!(
        d.get("Devices of Bass")
            .value
            .starts_with("Bass, Echo, Drive")
    );
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &before);
    d.click("Insert after Bass 1");
    assert!(d.get(SEARCH).focused);
    d.letters("echo");
    d.key(Key::Enter, Mods::NONE);
    assert!(
        d.get("Devices of Bass")
            .value
            .starts_with("Bass, Echo, Drive")
    );
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn continue_a_compact_search_in_the_browser_without_losing_a_phrase() {
    let mut d = instruments(jam());
    let before = d.screen.state.studio.project().clone();
    d.click("Devices of Bass");
    d.click("New device");
    d.letters("north");
    d.click("Browse instruments and effects");
    assert_eq!(d.get(SEARCH).value, "north");
    assert!(d.get(SEARCH).focused);
    assert!(d.get("Audio effects").checked);
    assert!(d.find(VST).is_none());
    assert!(d.get(EFFECT).selected);
    d.click("All");
    assert!(d.find(VST).is_some());
    assert!(d.find(EFFECT).is_some());
    d.click("Plugins");
    d.click("Audio effects");
    assert!(d.find(CLAP).is_none());
    d.key(Key::Enter, Mods::NONE);
    let song = d.screen.state.studio.project();
    assert_eq!(song.tracks.len(), 2);
    assert_eq!(song.clips, before.clips);
    assert_eq!(song.plugins()[0].track, 1);
    assert_eq!(song.plugins()[0].format, Format::Clap);
    assert!(!d.screen.state.studio.is_playing());
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn a_plugin_track_has_a_working_editor_and_its_own_phrase() {
    let (mut d, rack) = hosted(Project::default());
    d.click("Choose an instrument");
    d.click("Plugins");
    d.click("VST3");
    assert!(d.find(CLAP).is_none());
    assert!(d.find("Bass, Built-in, Instrument").is_none());
    assert!(d.find("New track with Daybreak").is_some());
    d.click("New track with Daybreak");
    assert_eq!(rack.shown().len(), 0);
    d.click("Open Daybreak 1");
    assert_eq!(rack.shown(), ["Daybreak, Daybreak"]);
    d.click("New clip on Daybreak");
    assert!(d.get("Notes of Clip 1").focused);
    assert!(!d.screen.state.studio.is_playing());
    assert_eq!(d.screen.state.studio.slot(0, 0), project::Slot::Clip(0));
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().clips[0].notes.len(), 1);
}

#[test]
fn text_input_accepts_spaces_and_unsupported_formats_are_explained() {
    let mut d = instruments(jam());
    d.click(OPEN);
    d.letters("vst2 north ");
    d.wait(480);
    assert!(!d.screen.state.studio.is_playing());
    d.get("Supported formats · VST3 and CLAP");
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get(OPEN).focused);
}

#[test]
fn a_rack_is_not_an_instrument_card_and_a_drop_inside_one_chain_stays_there() {
    use project::{Device, Layer, Track, racks::INSTRUMENT};
    let bass = || {
        studio::KNOWN
            .iter()
            .find(|k| k.kind == "bass")
            .unwrap()
            .device()
    };
    let low = Layer::new("Low");
    let high = Layer::new("High");
    let rack = Device::rack(INSTRUMENT, vec![low.clone(), high.clone()]);
    let track = Track {
        name: "Pair".into(),
        devices: vec![rack, bass().inside(&low), bass().inside(&high)],
        ..Track::default()
    };
    let mut d = instruments(Project {
        tracks: vec![track].into(),
        ..Project::default()
    });
    let before = d.screen.state.studio.project().clone();
    d.click("Devices of Pair");
    d.click(OPEN);
    carry(&mut d, VST, "Instrument rack 1", 0.15, false);
    assert_eq!(d.screen.state.studio.project(), &before);
    d.click("Chains of Instrument rack 1");
    d.click("Devices in chain 1 · Low");
    carry(&mut d, VST, "Bass 2", 0.6, false);
    let s = d.screen.state.studio.project();
    assert_eq!(s.plugins()[0].format, Format::Vst3);
    assert_eq!(s.tracks[0].devices[1].layer, Some(low.id));
    assert_eq!(s.tracks[0].devices[2], before.tracks[0].devices[2]);
    carry(&mut d, DRIVE, "Insert after Daybreak 2", 0.5, false);
    let devices = &d.screen.state.studio.project().tracks[0].devices;
    assert_eq!(devices.len(), 4);
    assert_eq!(devices[2].layer, Some(low.id));
    assert_eq!(devices[2].kind, "drive");
    assert_eq!(devices[3], before.tracks[0].devices[2]);
    d.click("Undo");
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn the_end_of_a_chain_is_a_click_target_and_a_drop_target() {
    let mut d = instruments(jam());
    d.click("Devices of Mix");
    d.click(OPEN);
    d.click("Audio effects");
    d.click(DRIVE);
    d.click("Add Drive to Mix");
    assert_eq!(d.get("Devices of Mix").value, "Soft clipper, Drive");
    carry(&mut d, ECHO, "Browse effects for Mix", 0.5, false);
    assert_eq!(d.get("Devices of Mix").value, "Soft clipper, Drive, Echo");
    d.click("Browse effects for Mix");
    assert!(d.get(SEARCH).focused);
    assert!(d.get("Audio effects").checked);
}

#[test]
fn the_browser_keeps_the_keyboard_on_the_track_that_was_playing() {
    let mut d = instruments(jam());
    d.click("Keys play Bass");
    assert_eq!(d.screen.state.studio.plays_on(), Some(1));
    d.click(OPEN);
    d.click("VST3");
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().tracks.len(), 3);
    assert_eq!(d.screen.state.studio.plays_on(), Some(1));
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn an_empty_instrument_slot_accepts_a_voice_and_keeps_the_existing_effects() {
    let mut song = jam();
    song.tracks[0].devices.clear();
    let mut d = instruments(song);
    d.click("Devices of Drums");
    d.click(OPEN);
    carry(&mut d, DRIVE, "Instrument", 0.5, false);
    assert_eq!(d.screen.state.studio.project().tracks[0].devices.len(), 0);
    d.click(DRIVE);
    d.click("Add Drive to Drums");
    assert_eq!(d.get("Devices of Drums").value, "Drive");
    carry(&mut d, VST, "Instrument", 0.5, false);
    assert_eq!(d.get("Devices of Drums").value, "Daybreak, Drive");
    d.click("Undo");
    assert_eq!(d.get("Devices of Drums").value, "Drive");
}

#[test]
fn a_gap_does_not_follow_focus_onto_another_track() {
    let mut d = instruments(jam());
    d.click("Devices of Bass");
    d.click(OPEN);
    d.click("Insert after Bass 1");
    d.click("Devices of Mix");
    d.click(SEARCH);
    d.letters("echo");
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.get("Devices of Mix").value, "Soft clipper, Echo");
    assert!(d.get("Devices of Bass").value.starts_with("Bass, Drive"));
}

#[test]
fn the_format_filter_applies_to_broken_files_too() {
    let mut d = instruments(jam());
    let failure = "Absent.vst3, Could not start";
    d.click(OPEN);
    d.click("VST3");
    d.get(failure);
    d.click("CLAP");
    assert!(d.find(failure).is_none());
    d.click("Built-in");
    assert!(d.find(failure).is_none());
}

#[test]
fn a_long_catalog_keeps_duplicate_names_distinct_for_the_keyboard() {
    let mut list = Vec::new();
    for n in 0..210 {
        list.push(Listed {
            name: "Keys".into(),
            vendor: "North".into(),
            format: Format::Vst3,
            is_instrument: true,
            id: format!("North.Keys.{n:03}"),
        });
    }
    let rack = Understudies::having(list, vec![]);
    let room = Rehearsal::default();
    let studio = Studio::new(Project::default(), Box::new(room.clone())).with(Box::new(rack));
    let mut d = Desk::around(studio, room, (1064., 320.));
    d.click(OPEN);
    d.letters("north");
    assert!(d.find("10 more · Refine search").is_some());
    let bottom = "Keys, North, VST3, Instrument, 200";
    assert!(d.find("Keys, North, VST3, Instrument, 201").is_none());
    d.key(Key::Down, Mods::NONE);
    d.key(Key::End, Mods::NONE);
    d.wait(0);
    let target = d.get(bottom);
    assert!(target.focused);
    let [_, y, _, h] = target.bounds;
    let [_, top, _, height] = d.get("Device results").bounds;
    assert!(
        y >= top && y + h <= top + height,
        "row at {y}, list at {top}, height {height}"
    );
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(
        d.screen.state.studio.project().plugins()[0].id,
        "North.Keys.199"
    );
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn start_a_vst_track_route_its_keys_and_share_an_effect_before_the_first_note() {
    let (mut d, rack) = hosted(Project::default());
    d.click("Choose an instrument");
    d.click("VST3");
    d.click("New track with Daybreak");
    d.click("Inputs and outputs");
    assert_eq!(d.get("MIDI input of Daybreak").value, "Off");
    d.click("MIDI input of Daybreak");
    assert_eq!(d.get("MIDI input of Daybreak").value, "All inputs");
    assert_eq!(d.get("Daybreak input").value, "No input");
    assert_eq!(d.get("Daybreak goes into").value, "Mix");
    d.click("Sends");
    d.click("New return");
    let send = "Daybreak to Return 1";
    let spot = d.spot(send, 1.);
    d.pull(spot, (118. / 66. * 48., 0.));
    assert_eq!(d.get(send).value, "−12.0 dB");
    d.click("Devices of Return 1");
    d.click("New device");
    d.click("Echo");
    assert!(d.get("Devices of Return 1").value.contains("Echo"));
    d.click("Devices of Daybreak");
    d.click("New clip on Daybreak");
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().clips[0].notes.len(), 1);
    d.click("Show Arrangement");
    d.click("Inputs and sends of Daybreak");
    assert_eq!(d.get(send).value, "−12.0 dB");
    assert_eq!(d.get("MIDI input of Daybreak").value, "All inputs");
    assert!(!d.get("Monitor Daybreak").checked);
    assert_eq!(d.room.open_inputs(), 0);
    assert!(!d.screen.state.studio.is_playing());
    assert_eq!(rack.shown(), Vec::<String>::new());
    let text = d.screen.state.studio.project().to_text();
    let mut reopened = Project::from_text(&text).unwrap();
    reopened.plug_in(&mut 1);
    assert_eq!(reopened.plugins()[0].format, Format::Vst3);
    assert_eq!(reopened.send(0, 1).unwrap().volume, -12.);
    assert_eq!(reopened.tracks[1].devices[0].kind, "echo");
}

mod destination;
mod makers;
mod missing;
mod scan;
#[test]
fn a_drag_distinguishes_an_insert_from_an_instrument_replacement() {
    for replace in [false, true] {
        let mut d = instruments(jam());
        d.click("Devices of Bass");
        d.click(OPEN);
        let before = d.screen.state.studio.project().clone();
        let count = before.tracks[1].devices.len();
        let (item, target, expected) = if replace {
            d.click("VST3");
            (
                VST,
                "Bass 1",
                format!("Replace Bass 1 with Daybreak on Bass, position 1 of {count}"),
            )
        } else {
            (
                ECHO,
                "Insert after Bass 1",
                format!("Insert Echo on Bass, position 2 of {}", count + 1),
            )
        };
        let [x, y, row_width, row_height] = d.get(item).bounds;
        let [left, top, width, height] = d.get(target).bounds;
        let (tx, ty) = (left + width / 2., top + height / 2.);
        d.screen
            .pointer_down(x + row_width / 2., y + row_height / 2.);
        d.screen
            .pointer_move(x + row_width / 2. + 14., y + row_height / 2.);
        d.screen.frame(0.);
        d.screen.take_announcements();
        d.screen.pointer_move(tx, ty);
        d.screen.frame(0.);
        assert_eq!(d.get("Drop position").value, expected);
        assert_eq!(d.screen.take_announcements()[0].0, expected);
        assert_eq!(d.screen.state.studio.project(), &before);
        d.screen.pointer_up(tx, ty);
        d.screen.frame(0.);
        assert!(d.find("Drop position").is_none());
        let song = d.screen.state.studio.project();
        if replace {
            assert_eq!(song.plugins()[0].format, Format::Vst3);
            assert_eq!(song.tracks[1].devices[1..], before.tracks[1].devices[1..]);
        } else {
            assert_eq!(song.tracks[1].devices[1].kind, "echo");
        }
    }
}

#[test]
fn an_effect_after_the_first_vst_phrase_goes_on_its_instrument_track() {
    for arranged in [false, true] {
        let (mut d, rack) = hosted(Project::default());
        if arranged {
            d.click("Show Arrangement");
        }
        d.click(OPEN);
        d.letters("north day vst3 inst");
        d.key(Key::Enter, Mods::NONE);
        d.click("New clip on Daybreak");
        d.key(Key::Enter, Mods::NONE);
        let before = d.screen.state.studio.project().clone();
        assert_eq!(before.clips[0].notes.len(), 1);
        d.key(Key::Command('f'), Mods::CMD);
        d.key(Key::Command('a'), Mods::CMD);
        d.letters("north mist");
        assert_eq!(d.get(SEARCH).value, "north mist");
        assert!(d.get(EFFECT).selected);
        d.get("Add to Daybreak");
        d.get("New track with Mist");
        d.key(Key::Enter, Mods::NONE);
        let added = d.screen.state.studio.project();
        assert_eq!(added.tracks.len(), 1);
        assert_eq!(added.tracks[0].devices.len(), 2);
        assert_eq!(
            added.tracks[0].devices[0].id,
            before.tracks[0].devices[0].id
        );
        d.click("Undo");
        d.click("Back to Daybreak, Clip 1");
        assert_eq!(d.screen.state.studio.project(), &before);
        assert!(d.get("Notes of Clip 1").focused);
        assert_eq!(rack.shown(), Vec::<String>::new());
        assert_eq!(d.room.open_inputs(), 0);
        assert!(!d.screen.state.studio.is_playing());
    }
}
