//! Exercise the actual window and its accessibility tree in rehearsal.

use project::Project;
use rune::{Key, Mods, a11y::Action};

use super::{
    CMD, Desk, Folder, SHIFT,
    finding::{choose, until},
    with_sound,
};
use crate::controls::action;

const ROOT: &str = "Sampler 1 Root key";
const MODE: &str = "Sampler 1 One shot";

fn ready(desk: &mut Desk) {
    until(desk, |s| !s.loading_sample());
    assert_eq!(desk.screen.state.studio.sample_problem(), None);
    assert_eq!(desk.get("Sample").role, "dialog");
    assert_eq!(desk.get("From").role, "slider");
    assert!(desk.get("From").focused);
    assert!(!desk.screen.state.studio.auditioning_sample());
}

fn done(desk: &mut Desk) {
    until(desk, |s| !s.applying_sample());
    assert_eq!(desk.screen.state.studio.sample_problem(), None);
    assert!(desk.screen.state.studio.sample_draft().is_none());
    assert!(desk.find("On keys").is_none());
    assert!(desk.get(ROOT).focused);
}

fn cut(name: &str) -> (Folder, Desk) {
    let (folder, mut desk) = with_sound(name, 2);
    desk.key(Key::Command('r'), SHIFT);
    assert!(!desk.get("On keys").disabled);
    desk.click("On keys");
    ready(&mut desk);
    (folder, desk)
}

fn type_in(desk: &mut Desk, name: &str, keys: &str) {
    action(desk, name, Action::Focus, None);
    desk.letters(keys);
}

#[test]
fn from_the_folder_to_an_empty_song_in_one_edit() {
    let mut desk = Desk::with(Project::default(), (840.0, 320.0));
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Command('f'), CMD);
    let _folder = choose(&mut desk, "sample-folder");
    desk.letters("blue kick");
    desk.key(Key::Enter, Mods::NONE);
    desk.click("On keys");
    ready(&mut desk);
    for (name, value) in [
        ("From", "0 frames"),
        ("To", "96000 frames"),
        ("Speed", "100%"),
        ("Gain", "0.0 dB"),
    ] {
        let found = desk.get(name);
        assert_eq!(found.value, value);
        assert_ne!(found.description, "");
    }
    for name in [
        "Apply",
        "Cancel",
        "Zoom in",
        "Waveform, From",
        "Audition sample",
        "Reverse",
    ] {
        let [x, y, w, h] = desk.get(name).bounds;
        assert!(
            x >= 0. && y >= 0. && x + w <= 840. && y + h <= 320. && h >= 22.,
            "{name} at {x}, {y}, {w}, {h}"
        );
    }
    desk.letters("120");
    type_in(&mut desk, "To", "1805");
    type_in(&mut desk, "Speed", "3/2");
    type_in(&mut desk, "Gain", "-3.7");
    desk.click("Reverse");
    assert!(desk.get("Reverse").checked);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.click("Apply");
    done(&mut desk);
    assert_eq!(desk.get(ROOT).value, "C3 (60)");
    assert_eq!(desk.get("Sampler 1 Tune").value, "0 cents");
    assert_eq!(desk.get(MODE).value, "Gate");
    assert!(!desk.get(MODE).checked);
    assert!(desk.get(MODE).description.contains("key up"));
    let p = desk.screen.state.studio.project();
    assert_eq!(p.tracks.len(), 1);
    assert_eq!(p.sounds.len(), 1);
    assert!(p.clips.is_empty());
    let r = p.tracks[0].devices[0].reading.as_ref().unwrap();
    assert_eq!(r.from.as_whole(), Some(120));
    assert_eq!(r.to.unwrap().as_whole(), Some(1805));
    assert_eq!(r.speed.ratio(), (3, 2));
    assert_eq!(r.gain.tenths(), -37);
    assert!(r.backwards);
    let after = p.clone();
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.key(Key::Command('z'), SHIFT);
    assert_eq!(desk.screen.state.studio.project(), &after);
}

#[test]
fn a_cut_keeps_its_source_and_cancel_restores_its_editor() {
    let (_folder, mut desk) = cut("sample-cancel");
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(desk.get("From").value, "1 frame");
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(desk.get("Sound edits").role, "dialog");
    assert!(desk.get("On keys").focused);
    assert!(desk.screen.state.studio.sample_draft().is_none());
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.click("On keys");
    ready(&mut desk);
    assert_eq!(desk.get("From").value, "0 frames");
    assert_eq!(desk.get("To").value, "48000 frames");
    desk.key(Key::Enter, Mods::NONE);
    done(&mut desk);
    let project = desk.screen.state.studio.project();
    assert_eq!(project.sounds, before.sounds);
    assert_eq!(project.tracks.len(), 4);
    assert_eq!(project.clips, before.clips);
    let mut voice = before.tracks[1].clone();
    voice.hue = Some(345);
    assert_eq!(project.tracks[1], voice);
    let on = project.tracks[3].devices[0].id;
    type_in(&mut desk, ROOT, "C#3");
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.get(ROOT).value, "C#3 (61)");
    desk.click(MODE);
    assert!(desk.get(MODE).checked);
    assert_eq!(desk.get(MODE).value, "One shot");
    let step = desk.screen.state.studio.undo_step();
    desk.click("Edit sample");
    ready(&mut desk);
    desk.click("Apply");
    done(&mut desk);
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    desk.click("Edit sample");
    ready(&mut desk);
    type_in(&mut desk, "To", "9876");
    desk.key(Key::Enter, Mods::NONE);
    done(&mut desk);
    let device = desk.screen.state.studio.project().device(on).unwrap();
    assert_eq!(
        device.reading.as_ref().unwrap().to.unwrap().as_whole(),
        Some(9876)
    );
    assert_eq!(desk.get(ROOT).value, "C#3 (61)");
    assert_eq!(desk.get(MODE).value, "One shot");
}

#[test]
fn audition_and_wave_are_separate_from_the_transport() {
    let (_folder, mut desk) = cut("sample-play");
    let before = desk.screen.state.studio.project().clone();
    desk.click("Audition sample");
    until(&mut desk, |s| {
        s.sample_progress().is_some() || s.sample_problem().is_some()
    });
    assert_eq!(desk.screen.state.studio.sample_problem(), None);
    assert!(!desk.screen.state.studio.is_playing());
    assert_eq!(
        desk.screen.state.studio.sample_progress(),
        Some((0, 48_000))
    );
    desk.wait(480);
    assert_eq!(desk.room.heard(), [[0.125, -0.125]; 480]);
    assert_eq!(
        desk.screen.state.studio.sample_progress(),
        Some((480, 48_000))
    );
    action(&mut desk, "To", Action::Decrement, None);
    assert_eq!(desk.get("To").value, "47999 frames");
    assert!(!desk.screen.state.studio.auditioning_sample());
    desk.wait(480);
    let mut expected = [[0.0; 2]; 480];
    for (sample, level) in expected.iter_mut().zip((0_u16..64).rev()) {
        let amplitude = f32::from(level) / 512.0;
        *sample = [amplitude, -amplitude];
    }
    assert_eq!(desk.room.heard(), expected);
    desk.letter(" ");
    assert!(desk.screen.state.studio.is_playing());
    desk.letter(" ");
    until(&mut desk, |s| !s.is_playing());
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.click("Cancel");
    assert!(desk.screen.state.studio.sample_draft().is_none());
}

#[test]
fn a_bad_number_stays_bad_on_tab_and_blocks_audition_and_apply() {
    let (_folder, mut desk) = cut("sample-bad");
    let before = desk.screen.state.studio.project().clone();
    desk.letters("48000");
    desk.key(Key::Tab, Mods::NONE);
    assert!(desk.get("From").value.contains("Invalid 48000"));
    type_in(&mut desk, "Speed", "1/3");
    desk.key(Key::Tab, Mods::NONE);
    assert!(desk.get("Speed").value.contains("Invalid 1/3"));
    type_in(&mut desk, "Gain", "6.01");
    desk.key(Key::Enter, Mods::NONE);
    for name in ["Apply", "Audition sample"] {
        assert!(desk.get(name).disabled);
        desk.click(name);
    }
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert!(!desk.screen.state.studio.applying_sample());
    assert!(!desk.screen.state.studio.auditioning_sample());
    action(&mut desk, "From", Action::SetValue, Some(125.0));
    action(&mut desk, "Speed", Action::SetValue, Some(150.0));
    assert!(desk.get("Apply").disabled);
    action(&mut desk, "Gain", Action::SetValue, Some(5.7));
    assert!(!desk.get("Apply").disabled);
    desk.click("Apply");
    done(&mut desk);
    let p = desk.screen.state.studio.project();
    let r = p.tracks[3].devices[0].reading.as_deref().unwrap();
    assert_eq!(r.from.as_whole(), Some(125));
    assert_eq!(r.speed.ratio(), (3, 2));
    assert_eq!(r.gain.tenths(), 57);
}

#[test]
fn moving_an_end_in_the_wave_keeps_its_grab_and_escape_puts_it_back() {
    let (_folder, mut desk) = cut("sample-wave");
    let [x, y, w, h] = desk.get("Waveform, From").bounds;
    let top = y + 0.25 * h;
    let bottom = y + 0.75 * h;
    desk.screen.pointer_down(x + 2.0, top);
    desk.screen.pointer_move(x + 2.0 + w * 0.25, top);
    desk.screen.pointer_up(x + 2.0 + w * 0.25, top);
    desk.screen.frame(0.0);
    assert_eq!(desk.get("From").value, "12000 frames");
    desk.screen.pointer_down(x + w - 2.0, bottom);
    desk.screen.pointer_move(x + 0.75 * w - 2.0, bottom);
    desk.screen.frame(0.0);
    assert_eq!(desk.get("To").value, "36000 frames");
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(desk.get("From").value, "12000 frames");
    assert_eq!(desk.get("To").value, "48000 frames");
    assert!(desk.get("Zoom out").disabled);
    action(&mut desk, "From", Action::Focus, None);
    desk.letter("+");
    assert!(!desk.get("Zoom out").disabled);
    assert!(desk.find("Showing 0 – 24000").is_some());
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(desk.get("From").value, "12001 frames");
    desk.click("Zoom to selection");
    desk.click("Show whole file");
    assert!(desk.get("Zoom out").disabled);
    assert_eq!(desk.get("From").value, "12001 frames");
}

#[test]
fn a_long_sound_can_be_shortened_at_either_end_without_losing_a_frame() {
    let mut desk = Desk::with(Project::default(), (1064.0, 320.0));
    desk.key(Key::Command('f'), CMD);
    let folder = Folder::new("sample-long");
    folder.sound("Long.wav", 50);
    desk.click("Choose folder");
    desk.screen
        .resolve_file_dialog(Some(folder.0.clone()))
        .unwrap();
    until(&mut desk, |s| s.found().is_some());
    desk.click("On keys");
    ready(&mut desk);
    assert_eq!(desk.get("To").value, "1200000 frames");
    assert!(desk.get("Apply").disabled);
    assert!(desk.get("Audition sample").disabled);
    assert!(
        desk.find("choose a shorter sample, up to 1,048,576 frames")
            .is_some()
    );
    desk.letters("151423");
    assert!(desk.get("Apply").disabled);
    desk.key(Key::Right, Mods::NONE);
    assert!(!desk.get("Apply").disabled);
    desk.key(Key::End, Mods::NONE);
    assert_eq!(desk.get("From").value, "1199999 frames");
    desk.click("Zoom to selection");
    assert!(desk.get("Zoom in").disabled);
    desk.click("Apply");
    done(&mut desk);
    let p = desk.screen.state.studio.project();
    let r = p.tracks[0].devices[0].reading.as_ref().unwrap();
    assert_eq!(r.from.as_whole(), Some(1_199_999));
    assert_eq!(r.to, None);
    assert_eq!(p.sounds[0].frames, 1_200_000);
}

#[test]
fn a_cancelled_replacement_leaves_the_same_file_selected_and_the_same_knobs() {
    let (_folder, mut desk) = cut("sample-source");
    desk.click("Apply");
    done(&mut desk);
    let before = desk.screen.state.studio.project().clone();
    desk.click("Find sound");
    let _choices = choose(&mut desk, "sample-other");
    desk.letters("snare");
    desk.key(Key::Enter, Mods::NONE);
    desk.key(Key::Down, Mods::NONE);
    assert!(desk.get("2 · Green/Snare.wav").checked);
    desk.click("On keys");
    ready(&mut desk);
    desk.letters("90");
    desk.click("Cancel");
    assert!(desk.get("Search sounds").focused);
    assert!(desk.get("2 · Green/Snare.wav").checked);
    assert!(desk.find("Add to new track at 1.1.1").is_none());
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.get(ROOT).focused);
    desk.click("Edit sample");
    ready(&mut desk);
    assert_eq!(desk.get("From").value, "0 frames");
    desk.click("Reverse");
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.get(ROOT).focused);
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn duration_follows_the_untuned_key_and_a_drag_keeps_the_keyboard_until_release() {
    let (_folder, mut desk) = cut("sample-duration");
    type_in(&mut desk, "To", "12000");
    type_in(&mut desk, "Speed", "150");
    assert!(desk.find("12000 frames · 166.667 ms at root").is_some());
    let [x, y, _, h] = desk.get("Speed").bounds;
    let y = y + h * 0.5;
    desk.screen.pointer_down(x + 15.0, y);
    desk.screen.pointer_move(x + 40.0, y);
    desk.screen.frame(0.0);
    let dragged = desk.get("Speed").value;
    assert_ne!(dragged, "150%");
    desk.letters("90");
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.get("Speed").value, dragged);
    assert!(!desk.screen.state.studio.applying_sample());
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(desk.get("Speed").value, "150%");
    type_in(&mut desk, "From", "12.3");
    assert!(desk.get("Apply").disabled);
    assert_eq!(desk.get("From").value, "Invalid 12.3 frames");
}

#[test]
fn changed_sound_edits_have_to_be_applied_before_the_piece_goes_on_the_keys() {
    let (_folder, mut desk) = with_sound("sample-first", 2);
    desk.key(Key::Command('r'), SHIFT);
    desk.click("Reverse");
    assert!(desk.get("On keys").disabled);
    desk.click("On keys");
    assert!(desk.screen.state.studio.sample_draft().is_none());
    desk.click("Apply sound edits");
    desk.key(Key::Command('r'), SHIFT);
    desk.click("On keys");
    ready(&mut desk);
    assert!(desk.get("Reverse").checked);
}
