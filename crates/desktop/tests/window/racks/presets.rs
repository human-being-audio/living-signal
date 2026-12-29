//! The rack file picker, through the keyboard and the reader's tree.

use project::{
    Device, Format, Layer, Project, RackPreset,
    racks::{EFFECT, INSTRUMENT, NOTES},
};
use rune::{FileDialogKind, Key, Mods};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use studio::Command;

use super::{devices, keyboard, open, order, pair};
use crate::{Desk, sounds::Folder};

const LARGE: (f32, f32) = (1_200., 720.);
const SMALL: (f32, f32) = (1_064., 320.);
const NEW: &str = "Load rack on new track";

fn tab_to(d: &mut Desk, name: &str) {
    for _ in 0..16 {
        if d.get(name).focused {
            return;
        }
        keyboard(d, Key::Tab);
    }
    assert!(d.get(name).focused, "Tab did not reach {name}");
}

fn answer(d: &mut Desk, file: Option<PathBuf>) {
    d.screen.resolve_file_dialog(file).expect("choosing a rack");
    let until = Instant::now() + Duration::from_secs(20);
    loop {
        d.screen.frame(0.04);
        if d.screen.state.studio.rack_file().is_none() {
            break;
        }
        assert!(Instant::now() < until, "rack file worker");
        std::thread::yield_now();
    }
    d.screen.frame(0.04);
}

fn save(d: &mut Desk, path: &Path) {
    d.click("Save rack");
    answer(d, Some(path.to_owned()));
    assert_eq!(d.screen.state.studio.rack_file_problem(), None);
}

fn saved(folder: &Folder) -> PathBuf {
    let path = folder.0.join("Shade.rack");
    let mut d = open(pair(), LARGE);
    d.click("Chains of Instrument rack 1");
    save(&mut d, &path);
    assert!(d.find("Saved Shade.rack").is_some());
    path
}

#[test]
fn save_one_sound_by_keyboard_and_use_it_in_an_empty_song_then_undo() {
    let folder = Folder::new("rack-empty");
    let path = folder.0.join("Shade.rack");
    let mut d = open(pair(), SMALL);
    let old = devices(&d)[0].id;
    d.click("Chains of Instrument rack 1");
    tab_to(&mut d, "Save rack");
    keyboard(&mut d, Key::Enter);
    let (kind, options) = d.screen.file_dialog().unwrap();
    assert_eq!(kind, FileDialogKind::Save);
    assert_eq!(options.title, "Save rack");
    assert_eq!(options.file_name.as_deref(), Some("Instrument.rack"));
    assert_eq!(options.filters, [("Rack".into(), vec!["rack".into()])]);
    answer(&mut d, Some(path.clone()));
    assert_eq!(d.get("Saved Shade.rack").role, "status");
    assert!(!d.screen.state.studio.is_unsaved());
    assert!(d.screen.state.studio.undo_name().is_none());
    let preset = RackPreset::open(&path).unwrap();
    assert_eq!(preset.devices().len(), 3);

    let mut next = Desk::with(Project::default(), SMALL);
    next.click("Project");
    for _ in 0..12 {
        if next.get(NEW).focused {
            break;
        }
        keyboard(&mut next, Key::Down);
    }
    assert!(next.get(NEW).focused);
    keyboard(&mut next, Key::Enter);
    let (kind, options) = next.screen.file_dialog().unwrap();
    assert_eq!(kind, FileDialogKind::Open);
    assert_eq!(options.title, "Load rack");
    assert_eq!(options.file_name, None);
    assert_eq!(options.filters, [("Rack".into(), vec!["rack".into()])]);
    answer(&mut next, Some(path));
    assert_eq!(next.screen.state.studio.problem(), None);
    assert_eq!(order(&next), [INSTRUMENT, "bass", "bass"]);
    assert_ne!(devices(&next)[0].id, old);
    assert!(next.get("Devices in chain 1 · Main").focused);
    assert!(next.find("Loaded Shade.rack").is_some());
    assert_eq!(next.screen.state.studio.undo_name(), Some("Load rack"));
    next.key(Key::Command('z'), Mods::CMD);
    assert!(next.screen.state.studio.project().tracks.is_empty());
    assert!(next.find("Save rack").is_none());
}

#[test]
fn loading_inside_a_chain_keeps_its_voice_and_adds_one_parallel_copy() {
    let folder = Folder::new("rack-inside");
    let path = saved(&folder);
    let mut d = open(pair(), LARGE);
    let before = devices(&d).to_vec();
    d.click("Chains of Instrument rack 1");
    d.click("Devices in chain 2 · Attack");
    d.click("Racks");
    keyboard(&mut d, Key::End);
    assert!(d.get("Load rack").focused);
    keyboard(&mut d, Key::Enter);
    answer(&mut d, Some(path));
    assert_eq!(d.screen.state.studio.problem(), None);
    assert_eq!(d.screen.state.studio.project().tracks.len(), 1);
    assert_eq!(
        order(&d),
        [INSTRUMENT, "bass", "bass", INSTRUMENT, "bass", "bass"]
    );
    let after = devices(&d);
    assert_eq!(
        after[3].layer,
        Some(after[0].rack.as_ref().unwrap().layers[2].id)
    );
    assert_eq!(after[1..3], before[1..3]);
    assert!(d.get("Devices in chain 1 · Main").focused);
    d.key(Key::Command('z'), Mods::CMD);
    assert_eq!(devices(&d), before);
}

#[test]
fn load_on_an_empty_strip_then_on_one_that_already_has_a_voice() {
    let folder = Folder::new("rack-strip");
    let path = saved(&folder);
    let mut d = open(vec![], LARGE);
    d.click("Racks");
    assert!(d.get("Load rack").focused);
    d.click("Load rack");
    answer(&mut d, Some(path.clone()));
    assert_eq!(d.screen.state.studio.project().tracks.len(), 1);
    assert_eq!(order(&d), [INSTRUMENT, "bass", "bass"]);
    assert!(d.get("Devices in chain 1 · Main").focused);
    let first = devices(&d).to_vec();
    d.click("Back");
    d.click("Load rack");
    answer(&mut d, Some(path));
    let song = d.screen.state.studio.project();
    assert_eq!(song.tracks.len(), 2);
    assert_eq!(song.tracks[0].devices, first);
    assert_ne!(song.tracks[0].devices[0].id, song.tracks[1].devices[0].id);
    assert!(d.get("Devices in chain 1 · Main").focused);
    d.key(Key::Command('z'), Mods::CMD);
    assert_eq!(d.screen.state.studio.project().tracks.len(), 1);
}

#[test]
fn the_chooser_can_be_cancelled_and_another_song_keeps_the_old_answer_out() {
    let folder = Folder::new("rack-cancel");
    let path = saved(&folder);
    let mut d = open(pair(), LARGE);
    d.click("Chains of Instrument rack 1");
    d.click("Save rack");
    answer(&mut d, None);
    assert!(d.screen.state.studio.undo_name().is_none());
    assert!(d.find("Save rack").is_some());
    d.click("Back");
    d.click("Load rack");
    answer(&mut d, None);
    assert!(d.get("Load rack").focused);
    d.click("Load rack");
    d.screen.update(|w, _| w.act(Command::New));
    answer(&mut d, Some(path));
    assert!(d.screen.state.studio.project().tracks.is_empty());
    assert!(d.screen.state.studio.problem().is_none());
    assert!(d.screen.state.studio.undo_name().is_none());
}

#[test]
fn a_note_rack_needs_a_voice_and_an_unreadable_file_leaves_the_track_intact() {
    let folder = Folder::new("rack-refusal");
    let path = folder.0.join("Fifths.rack");
    let mut d = open(
        vec![
            Device::rack(NOTES, vec![Layer::new("First")]),
            super::voice("bass"),
        ],
        LARGE,
    );
    d.click("Chains of Note rack 1");
    save(&mut d, &path);
    let mut other = open(vec![], LARGE);
    other.click("Racks");
    other.click("Load rack");
    answer(&mut other, Some(path.clone()));
    let why = other.screen.state.studio.connection_problem().unwrap();
    assert!(why.contains("instrument"));
    assert_eq!(other.get(why).role, "status");
    assert_eq!(devices(&other), []);
    fs::write(&path, "{}").unwrap();
    other.click("Load rack");
    answer(&mut other, Some(path));
    let why = other.screen.state.studio.rack_file_problem().unwrap();
    assert!(why.contains("Fifths.rack"));
    assert_eq!(other.get(why).role, "status");
    assert_eq!(devices(&other), []);
    assert_eq!(other.screen.state.studio.undo_name(), None);
}

#[test]
fn settings_left_in_the_song_and_unavailable_plugins_have_keyboard_details() {
    let folder = Folder::new("rack-details");
    let path = folder.0.join("Ghost.rack");
    let mut chain = pair();
    let first = chain[0].rack.as_ref().unwrap().layers[0].clone();
    chain.insert(
        2,
        Device::plugin(Format::Clap, "test.missing", "Colour", false).inside(&first),
    );
    let track = project::Track {
        name: "Low".into(),
        devices: chain,
        ..project::Track::default()
    };
    let mut song = Project::default();
    song.controls.push(project::Control {
        name: "Shade".into(),
        turns: project::Address::new(track.devices[1].id, "cutoff"),
        ..project::Control::default()
    });
    song.tracks.push(track);
    let mut d = Desk::with(song, SMALL);
    d.click("Devices of Low");
    d.click("Chains of Instrument rack 1");
    save(&mut d, &path);
    // Both splits still fit above the devices while the report is present.
    let main = d.get("Devices in chain 1 · Main");
    let hard = d.get("Devices in chain 2 · Attack");
    let above = d.get("Saved Ghost.rack").bounds;
    assert!(main.bounds[1] >= above[1] + above[3]);
    assert!(hard.bounds[1] >= main.bounds[1] + main.bounds[3]);
    assert!(
        hard.bounds[1] + hard.bounds[3] <= SMALL.1 - 136.,
        "{hard:?}"
    );
    assert!(hard.value.contains("42–88"));
    let details = "Details · 2";
    tab_to(&mut d, details);
    assert!(d.get(details).description.contains("unavailable"));
    keyboard(&mut d, Key::Enter);
    let first_line = "Kept in song · Automation of Shade";
    assert!(d.get(first_line).focused);
    keyboard(&mut d, Key::Down);
    let last = d.get("Colour unavailable · Kept settings from the song");
    assert!(last.focused, "{last:?}");
    assert!(last.bounds[1] + last.bounds[3] <= SMALL.1);
    keyboard(&mut d, Key::Escape);
    assert!(d.get(details).focused);
    assert!(d.find(first_line).is_none());
}

#[test]
fn a_long_report_names_the_last_plugin_and_returns_to_the_first() {
    let folder = Folder::new("rack-many");
    let path = folder.0.join("Echoes.rack");
    let layer = Layer::new("Through");
    let mut chain = vec![Device::rack(EFFECT, vec![layer.clone()])];
    for n in 1..=17 {
        let name = format!("Ghost {n}");
        chain.push(Device::plugin(Format::Clap, "test.missing", &name, false).inside(&layer));
    }
    let mut d = open(chain, LARGE);
    d.click("Chains of Effect rack 1");
    save(&mut d, &path);
    d.click("Details · 17");
    let first = "Ghost 1 unavailable · Kept settings from the song";
    let last = "Ghost 17 unavailable · Kept settings from the song";
    assert!(d.get(first).focused);
    assert!(d.find(last).is_none());
    keyboard(&mut d, Key::End);
    assert!(d.get("More details").focused);
    keyboard(&mut d, Key::Enter);
    assert!(d.get(last).focused);
    keyboard(&mut d, Key::Down);
    assert!(d.get("Previous details").focused);
    keyboard(&mut d, Key::Enter);
    assert!(d.get(first).focused);
}

#[test]
fn the_project_menu_scrolls_through_its_last_item_in_the_smallest_window() {
    let mut d = Desk::with(Project::default(), SMALL);
    d.screen
        .update(|w, _| w.studio.report("a test problem".into()));
    d.screen.frame(0.1);
    d.click("Project");
    keyboard(&mut d, Key::End);
    for _ in 0..24 {
        d.screen.frame(1. / 60.);
    }
    let menu = d.get("Project menu").bounds;
    let opener = d.get("Project").bounds;
    assert!(
        menu[1] >= opener[1] + opener[3] + 4.0,
        "{menu:?} over {opener:?}"
    );
    assert!(menu[1] + menu[3] <= SMALL.1 - 8.0, "{menu:?}");
    let last = d.get("Problems");
    assert!(last.focused);
    assert!(
        last.bounds[1] >= 50. && last.bounds[1] + last.bounds[3] <= SMALL.1,
        "{last:?}"
    );
    keyboard(&mut d, Key::Enter);
    assert!(d.find("Project menu").is_none());
}

#[test]
fn reading_a_file_while_playing_never_opens_a_chain_or_takes_keyboard_focus() {
    let folder = Folder::new("rack-playing");
    let path = saved(&folder);
    let mut d = open(vec![super::voice("bass")], LARGE);
    d.screen.update(|w, _| w.act(Command::Play));
    d.wait(4800);
    assert!(d.screen.state.studio.is_playing());
    d.click("Racks");
    keyboard(&mut d, Key::End);
    keyboard(&mut d, Key::Enter);
    answer(&mut d, Some(path));
    assert!(d.screen.state.studio.is_playing());
    assert_eq!(d.screen.state.studio.project().tracks.len(), 2);
    assert!(d.get("Load rack").focused);
    assert!(d.find("Saved Shade.rack").is_none());
    assert!(d.find("Loaded Shade.rack").is_some());
    assert!(d.find("Save rack").is_none());
}

#[test]
fn an_older_refusal_never_hides_a_new_report_or_brings_back_a_false_success() {
    let folder = Folder::new("rack-notices");
    let path = saved(&folder);
    let layer = Layer::new("Through");
    let fx = Device::rack(EFFECT, vec![layer]);
    let mut d = open(vec![fx], LARGE);
    d.click("Chains of Effect rack 1");
    d.click("Devices in chain 1 · Through");
    d.click("Racks");
    d.click("Load rack");
    answer(&mut d, Some(path));
    let why = d
        .screen
        .state
        .studio
        .connection_problem()
        .unwrap()
        .to_owned();
    assert!(d.find(&why).is_some());
    d.click("Close racks");
    d.click("Back to rack");
    let good = folder.0.join("Empty.rack");
    save(&mut d, &good);
    assert!(d.find("Saved Empty.rack").is_some());
    assert_eq!(
        d.screen.state.studio.connection_problem(),
        Some(why.as_str())
    );
    d.screen.update(|w, _| w.act(Command::Dismiss));
    d.screen.frame(0.1);
    let bad = folder.0.join("Foreign.rack");
    fs::write(&bad, "other work").unwrap();
    d.click("Save rack");
    answer(&mut d, Some(bad.clone()));
    let refused = d.screen.state.studio.rack_file_problem().unwrap();
    assert!(d.find(refused).is_some());
    assert_eq!(fs::read(&bad).unwrap(), b"other work");
    d.screen.update(|w, _| w.act(Command::Dismiss));
    d.screen.frame(0.1);
    assert!(d.find("Saved Empty.rack").is_none());
}

#[test]
fn a_file_that_arrives_after_the_keyboard_moved_leaves_focus_there() {
    let folder = Folder::new("rack-focus");
    let path = saved(&folder);
    let mut d = open(vec![super::voice("bass")], LARGE);
    d.click("Racks");
    d.click("Load rack");
    // Leave the list open, but move away from Load before the answer.
    keyboard(&mut d, Key::Home);
    let first = "Group Bass 1 in rack";
    assert!(d.get(first).focused);
    answer(&mut d, Some(path));
    assert_eq!(d.screen.state.studio.project().tracks.len(), 2);
    assert!(d.get(first).focused);
    assert!(d.find("Save rack").is_none());
}

/// The recorded attack is out of phase. The bass is mono. Each
/// channel therefore tells us which of the two layers is playing.
fn strike(d: &mut Desk) -> Vec<[f32; 2]> {
    crate::until(d, |d| d.screen.state.studio.reads() == 0);
    let keys = d.screen.state.studio.controller();
    let name = &d.screen.state.studio.project().tracks[0].name;
    let play = format!("Keys play {name}");
    if !d.get(&play).checked {
        d.click(&play);
    }
    assert!(d.get(&play).checked);
    d.click("Play");
    d.wait(4800);
    drop(d.room.heard());
    d.room.say(
        &keys,
        studio::Midi::NoteOn {
            channel: 0,
            key: 60,
            velocity: touch::Velocity::from_7_bits(100),
        },
    );
    d.wait(9600);
    let heard = d.room.heard();
    assert_eq!(heard.len(), 9600);
    // The file stops exactly at the chosen edge. The bass carries on.
    let side = heard
        .iter()
        .filter(|[l, r]| l.to_bits() != r.to_bits())
        .count();
    assert_eq!(side, 2400);
    let start = heard
        .iter()
        .position(|[l, r]| l.to_bits() != r.to_bits())
        .expect("the attack");
    // A 480-frame buffer and the 2 ms controller margin at 48 kHz.
    assert_eq!(start, 576);
    assert!(heard[start..start + 2400].iter().all(|[l, r]| l > r));
    assert!(start + 2400 <= 4800);
    assert!(
        heard
            .iter()
            .any(|[l, r]| l.to_bits() != r.to_bits() && (l + r).abs() > 0.01)
    );
    assert!(
        heard[4800..]
            .iter()
            .any(|[l, r]| l.abs() > 0.01 && l.to_bits() == r.to_bits())
    );
    heard
}

#[test]
fn layer_a_recorded_attack_with_bass_then_play_it_in_an_empty_song() {
    let folder = Folder::new("layered-voice");
    let recording = folder.0.join("Bite.wav");
    let mut attack = vec![[0.0; 2]; 16_000];
    attack[1_200..3_600].fill([0.125, -0.125]);
    fs::write(&recording, sound::write(48_000, &attack)).unwrap();
    let path = folder.0.join("Layer.rack");
    let mut d = open(vec![], LARGE);
    d.click("Instrument");
    d.click("Bass");
    d.click("Racks");
    d.click("Group Bass 1 in rack");
    d.click("Add instrument chain");
    d.letters("sampler");
    keyboard(&mut d, Key::Enter);
    assert_eq!(order(&d), [INSTRUMENT, "bass", "sampler"]);
    d.click("Devices in this chain");
    d.click("Controls on Sampler 3");
    let part = devices(&d)[2].id;
    assert!(d.get("Edit sample").disabled);
    d.click("Find sound");
    assert_eq!(d.get("Find sound for Sampler").role, "dialog");
    d.click("Choose folder");
    d.screen
        .resolve_file_dialog(Some(folder.0.clone()))
        .unwrap();
    crate::until(&mut d, |d| d.screen.state.studio.found().is_some());
    assert!(d.find("Add to new track at 1.1.1").is_none());
    d.click("On keys");
    crate::until(&mut d, |d| !d.screen.state.studio.loading_sample());
    assert!(d.get("From").focused);
    d.letters("1200");
    crate::controls::action(&mut d, "To", rune::a11y::Action::Focus, None);
    d.letters("3600");
    keyboard(&mut d, Key::Enter);
    crate::until(&mut d, |d| !d.screen.state.studio.applying_sample());
    assert_eq!(d.screen.state.studio.sample_problem(), None);
    assert!(d.get("Sampler 3 Root key").focused);
    assert_eq!(devices(&d)[2].id, part);
    assert_eq!(d.screen.state.studio.project().tracks.len(), 1);
    assert!(!d.get("Edit sample").disabled);
    d.click("Sampler 3 One shot");
    keyboard(&mut d, Key::Escape);
    d.click("Back to rack");
    save(&mut d, &path);
    assert!(d.find("Saved Layer.rack").is_some());
    let packed = RackPreset::open(&path).unwrap();
    assert_eq!(packed.samples().len(), 1);
    assert_eq!(packed.samples()[0].about().frames, 2400);
    d.click("Close racks");
    let original = strike(&mut d);
    drop(d);
    fs::remove_file(recording).unwrap();
    let mut next = Desk::with(Project::default(), LARGE);
    next.click("Project");
    next.click(NEW);
    answer(&mut next, Some(path.clone()));
    assert_eq!(next.screen.state.studio.rack_file_problem(), None);
    assert_eq!(order(&next), [INSTRUMENT, "bass", "sampler"]);
    assert_ne!(devices(&next)[2].id, part);
    fs::remove_file(path).unwrap();
    next.click("Close racks");
    assert_eq!(strike(&mut next), original);
}
