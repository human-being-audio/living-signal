//! Sound files that are dropped on the window.

use std::{fs, path::PathBuf, time::Duration};

use project::{Exact, Project, Reading, Row, Track};
use rune::{Key, Mods};
use studio::Command;

use crate::{Desk, clips::BEAT};

/// A folder of its own, removed afterwards.
pub(crate) struct Folder(pub(crate) PathBuf);

impl Folder {
    pub(crate) fn new(name: &str) -> Self {
        let name = format!("window-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder).expect("a folder");
        Self(folder)
    }

    /// So many beats of sound at 120 beats in a minute.
    fn sound(&self, name: &str, beats: usize) -> PathBuf {
        let path = self.0.join(name);
        let frames = vec![[0.5, -0.5]; beats * 24_000];
        fs::write(&path, sound::write(48_000, &frames)).expect("there is room");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

impl Desk {
    /// Three tracks and a scene, with nothing in them.
    fn empty() -> Self {
        Self::for_sounds((900.0, 600.0))
    }

    fn for_sounds(size: (f32, f32)) -> Self {
        let named = |name: &str| Track {
            name: name.into(),
            ..Track::default()
        };
        let project = Project {
            tracks: vec![named("Drums"), named("Voice"), named("Pads")].into(),
            scenes: vec![Row {
                name: "Intro".into(),
                ..Row::default()
            }]
            .into(),
            ..Project::default()
        };
        Self::with(project, size)
    }

    /// Draw until every file has been read.
    pub(super) fn read(&mut self) {
        // What was dropped is taken in with the next picture.
        self.screen.frame(0.02);
        let mut looks = 0;
        while self.screen.state.studio.reads() > 0 {
            self.screen.frame(0.02);
            std::thread::sleep(Duration::from_millis(2));
            looks += 1;
            assert!(looks < 5_000, "the files were never read");
        }
        self.screen.frame(0.02);
    }
}

#[test]
fn a_file_over_the_arrangement_shows_where_it_lands() {
    let folder = Folder::new("landing");
    let file = folder.sound("Vocal.wav", 6);
    let mut desk = Desk::empty();
    desk.click("Show Arrangement");
    let voice = desk.get("Mute Voice").bounds;
    // The lanes begin where the header ends.
    let at = |beat: f32| Some((HEADER + beat * BEAT, voice[1] + voice[3] / 2.0));
    desk.screen.drag_files(vec![file.clone()], at(8.4));
    desk.screen.frame(0.0);
    assert!(desk.find("Lands at 3").is_some());
    desk.screen.drag_files(vec![file.clone()], at(16.5));
    desk.screen.frame(0.1);
    assert!(desk.find("Lands at 5").is_some());
    desk.screen.drag_files_leave();
    desk.screen.frame(0.1);
    assert!(desk.find("Lands at 5").is_none());

    desk.screen.drop_files(vec![file], at(16.5));
    desk.read();
    assert!(desk.find("Lands at 5").is_none());
    assert_eq!(desk.clips(), ["Voice, Vocal at 5, 2 bars"]);
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    desk.key(Key::Command('z'), command);
    assert_eq!(desk.clips(), [""; 0]);
}

#[test]
fn several_files_go_one_below_the_other() {
    let folder = Folder::new("several");
    let files: Vec<_> = ["One", "Two", "Three"]
        .iter()
        .map(|name| folder.sound(&format!("{name}.wav"), 1))
        .collect();
    let mut desk = Desk::empty();
    desk.click("Edit");
    let slot = desk.get("New clip on Voice in Intro").bounds;
    let middle = (slot[0] + slot[2] / 2.0, slot[1] + slot[3] / 2.0);
    desk.screen.drop_files(files.clone(), Some(middle));
    desk.read();
    for name in ["Voice, One", "Voice, Two", "Voice, Three"] {
        assert!(desk.find(name).is_some(), "{name}");
    }

    desk.click("Show Arrangement");
    let voice = desk.get("Mute Voice").bounds;
    let at = (HEADER + 1.0, voice[1] + voice[3] / 2.0);
    desk.screen.drop_files(files, Some(at));
    desk.read();
    let there = ["Voice, One at 1, 1 bar", "Pads, Two at 1, 1 bar"];
    let mut clips = desk.clips();
    clips.sort_by_key(|clip| clip.starts_with("Pads"));
    assert_eq!(clips, there);
    let problem = desk.screen.state.studio.problem().map(str::to_owned);
    assert_eq!(problem.as_deref(), Some("No room for 1 more file there"));
}

#[test]
fn a_clip_shows_its_sound_and_can_lose_it() {
    let folder = Folder::new("open");
    let (one, two) = (folder.sound("One.wav", 6), folder.sound("Two.wav", 1));
    let mut desk = Desk::empty();
    desk.click("Show Arrangement");
    let voice = desk.get("Mute Voice").bounds;
    let at = (HEADER + 1.0, voice[1] + voice[3] / 2.0);
    desk.screen.drop_files(vec![one], Some(at));
    desk.read();
    desk.click("Voice, One at 1, 2 bars");
    desk.key(Key::Enter, Mods::default());
    assert!(desk.find("Sound One").is_some());
    let sheet = desk.get("Notes of One").bounds;
    let sheet = (sheet[0] + 20.0, sheet[1] + 200.0);
    desk.screen.drop_files(vec![two], Some(sheet));
    desk.read();
    assert!(desk.find("Sound Two").is_some() && desk.find("Sound One").is_none());
    desk.click("Delete sound from One");
    assert!(desk.find("Sound Two").is_none());
    assert!(desk.find("Delete sound from One").is_none());
    assert!(desk.find("Choose a sound for One").is_some());
}

#[test]
fn a_deferred_open_leaves_the_previous_songs_devices_behind() {
    let folder = Folder::new("switch");
    let path = folder.0.join("Other.song");
    project::save(&path, &desktop::jam()).unwrap();
    let mut desk = Desk::with(desktop::jam(), (900.0, 700.0));
    desk.click("Devices of Bass");
    assert!(desk.find("Bass chain").is_some());
    desk.click("Play");
    desk.wait(48_000);
    desk.screen.state.act(Command::Open(path.clone()));
    assert!(desk.screen.state.studio.path().is_none());
    desk.wait(9_600);
    assert_eq!(desk.screen.state.studio.path(), Some(path.as_path()));
    assert!(desk.find("Bass chain").is_none());
}

#[test]
fn a_clip_says_when_its_sound_is_missing() {
    let folder = Folder::new("missing");
    let one = folder.sound("One.wav", 1);
    let song = folder.0.join("Jam.song");
    let mut desk = Desk::empty();
    desk.click("Show Arrangement");
    let voice = desk.get("Mute Voice").bounds;
    let at = (HEADER + 1.0, voice[1] + voice[3] / 2.0);
    desk.screen.drop_files(vec![one], Some(at));
    desk.read();
    let studio = &mut desk.screen.state.studio;
    studio.act(Command::SaveAs(song.clone()));
    desk.read();
    fs::remove_dir_all(folder.0.join("Sounds")).unwrap();
    let mut desk = Desk::empty();
    desk.screen.state.act(Command::Open(song));
    desk.read();
    desk.click("Show Arrangement");
    assert_eq!(desk.clips(), ["Voice, One at 1, 1 bar, sound missing"]);
    let problem = desk.screen.state.studio.problem().map(str::to_owned);
    let why = "Sounds are missing: One: the file isn't there";
    assert_eq!(problem.as_deref(), Some(why));
}

/// How wide the name of a track is on the Arrangement.
const HEADER: f32 = 180.0;

#[test]
fn a_wave_and_a_note_clip_move_as_one_while_playing() {
    use timing::Quarters;

    let folder = Folder::new("mixed-edit");
    let file = folder.sound("Room.wav", 2);
    let mut desk = Desk::arrangement();
    let drums = "Drums, Two step at 1, 4 bars";
    let y = desk.spot("Bass, Long at 5, 4 bars", 8.0).1;
    desk.screen
        .drop_files(vec![file], Some((HEADER + 4.5 * BEAT, y)));
    desk.read();
    let room = "Bass, Room at 2, 1 bar";
    let started = desk.screen.state.studio.project().clone();
    let audio = started.tracks[1].placements[0];
    assert_eq!(audio.at, Quarters::whole(4));
    assert_eq!(started.clips[audio.clip as usize].sounds.len(), 1);
    assert_eq!(started.clips[0].notes.len(), 2);

    desk.click("Play");
    desk.wait(4096);
    let (x, top) = desk.spot(drums, 4.0 * BEAT);
    desk.pull((x - 8.0, y), (28.0, top - y));
    assert!(desk.get(room).selected && desk.get(drums).selected);
    desk.pull(desk.spot(room, 10.0), (8.0 * BEAT, 0.0));
    desk.wait(4096);
    let moved = desk.screen.state.studio.project();
    assert_eq!(moved.tracks[0].placements[0].at, Quarters::whole(8));
    assert_eq!(moved.tracks[1].placements[0].at, Quarters::whole(12));
    assert_eq!(moved.tracks[1].placements[0].id, audio.id);
    assert_eq!(moved.clips, started.clips);
    assert!(desk.screen.state.studio.now().is_some());
    desk.key(
        Key::Command('z'),
        Mods {
            cmd: true,
            ..Mods::NONE
        },
    );
    desk.wait(4096);
    assert_eq!(desk.screen.state.studio.project(), &started);
    assert!(desk.get(room).selected && desk.get(drums).selected);
}

#[test]
fn zooming_a_wave_keeps_the_same_time_under_the_pointer_and_preserves_the_file() {
    let folder = Folder::new("zoom-wave");
    let file = folder.sound("Phrase.wav", 7);
    let mut desk = Desk::empty();
    desk.click("Show Arrangement");
    let voice = desk.get("Mute Voice").bounds;
    let at = (HEADER + 1.0, voice[1] + voice[3] / 2.0);
    desk.screen.drop_files(vec![file], Some(at));
    desk.read();
    desk.click("Voice, Phrase at 1, 2 bars");
    desk.key(Key::Enter, Mods::NONE);
    let start = desk.screen.state.studio.project().clone();
    desk.set_note_scale(8.);
    let under = desk.spot("Sound Phrase", 88.0);
    crate::zoom::pinch(&mut desk, under, 2.0);
    let [left, _, width, _] = desk.get("Sound Phrase").bounds;
    assert!((width - 1408.0).abs() < 0.1);
    assert!((left + 176.0 - under.0).abs() < 0.1);
    assert_eq!(desk.screen.state.studio.project(), &start);
}

#[test]
fn split_a_wave_and_midi_together_then_slip_the_two_right_halves() {
    use timing::Quarters;

    let folder = Folder::new("mixed-split");
    let file = folder.sound("Room.wav", 2);
    let mut desk = Desk::arrangement();
    let y = desk.spot("Bass, Long at 5, 4 bars", 8.0).1;
    desk.screen
        .drop_files(vec![file], Some((HEADER + 4.5 * BEAT, y)));
    desk.read();
    let before = desk.screen.state.studio.project().clone();
    let cmd = Mods {
        cmd: true,
        ..Mods::NONE
    };
    desk.click("Play");
    desk.wait(4096);
    desk.key(Key::Command('a'), cmd);
    desk.click("Arrangement grid");
    desk.click("1/4");
    desk.press("Start", 6.0 * BEAT, 1);
    desk.key(Key::Command('e'), cmd);
    desk.wait(4096);
    let divided = desk.screen.state.studio.project().clone();
    assert_eq!(divided.tracks[0].placements.len(), 2);
    assert_eq!(divided.tracks[1].placements.len(), 3);
    assert_eq!(divided.clips, before.clips);
    assert_eq!(divided.sounds, before.sounds);
    for track in divided.tracks.iter().take(2) {
        assert_eq!(track.placements[1].at, Quarters::whole(6));
        assert_eq!(track.placements[1].offset, Quarters::whole(2));
    }
    desk.key(Key::Escape, Mods::NONE);
    let drums = "Drums, Two step at 2.3, 10 beats";
    let room = "Bass, Room at 2.3, 2 beats";
    desk.click(drums);
    desk.hold(Mods {
        shift: true,
        ..Mods::NONE
    });
    desk.click(room);
    desk.hold(Mods::NONE);
    desk.click("Clip actions");
    desk.click("Slip left");
    desk.wait(4096);
    let now = desk.screen.state.studio.project();
    for track in now.tracks.iter().take(2) {
        assert_eq!(track.placements[1].at, Quarters::whole(6));
        assert_eq!(track.placements[1].offset, Quarters::whole(3));
    }
    assert_eq!(now.clips, before.clips);
    assert!(desk.screen.state.studio.now().is_some());
    desk.key(Key::Command('z'), cmd);
    assert_eq!(desk.screen.state.studio.project(), &divided);
    assert!(desk.get(drums).selected && desk.get(room).selected);
    desk.key(Key::Command('z'), cmd);
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn a_mixed_scene_can_be_made_while_playing_without_reimporting_the_wave() {
    use project::Slot;
    use timing::Quarters;

    let folder = Folder::new("mixed-scene");
    let file = folder.sound("Room.wav", 2);
    let mut desk = Desk::arrangement();
    let y = desk.spot("Bass, Long at 5, 4 bars", 8.0).1;
    desk.screen
        .drop_files(vec![file], Some((HEADER + 4.5 * BEAT, y)));
    desk.read();
    let before = desk.screen.state.studio.project().clone();
    desk.click("Play");
    desk.wait(4096);
    let cmd = Mods {
        cmd: true,
        ..Mods::NONE
    };
    desk.key(Key::Command('a'), cmd);
    desk.key(Key::Command('c'), Mods { shift: true, ..cmd });
    desk.wait(4096);
    assert!(desk.screen.state.studio.is_playing());
    let song = desk.screen.state.studio.project();
    assert_eq!(song.sounds, before.sounds);
    assert_eq!(song.scenes.len(), before.scenes.len() + 1);
    let scene = &song.scenes[before.scenes.len()];
    let Slot::Clip(copy) = scene.slots[1] else {
        panic!("missing bass")
    };
    let clip = &song.clips[copy as usize];
    assert_eq!(clip.length, Quarters::whole(32));
    assert_eq!(clip.sounds.len(), 1);
    assert_eq!(clip.sounds[0].at, Quarters::whole(4));
    assert_eq!(clip.notes[0].at, Quarters::whole(16));
    desk.key(Key::Command('z'), cmd);
    desk.wait(4096);
    assert!(desk.screen.state.studio.is_playing());
    assert_eq!(*desk.screen.state.studio.project(), before);
}

#[test]
fn reopening_even_the_same_file_clears_the_window_clipboard() {
    let folder = Folder::new("clipboard");
    let mut desk = Desk::with(desktop::jam(), (1100.0, 680.0));
    desk.click("Show Arrangement");
    desk.key(Key::Command('a'), Mods::CMD);
    desk.key(Key::Command('c'), Mods::CMD);
    let file = folder.0.join("Clip.song");
    desk.screen.state.act(Command::SaveAs(file.clone()));
    desk.read();
    desk.click("Clip actions");
    assert!(!desk.get("Paste at start").disabled);
    desk.key(Key::Escape, Mods::NONE);
    desk.screen.state.act(Command::Open(file));
    desk.read();
    assert!(desk.get("Clip actions").disabled);
    desk.key(Key::Command('a'), Mods::CMD);
    desk.click("Clip actions");
    assert!(desk.get("Paste at start").disabled);
    assert!(!desk.get("Copy clips").disabled);
}

const CMD: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};
const SHIFT: Mods = Mods { shift: true, ..CMD };
const ONE: &str = "Voice, One at 1, 1 bar";

pub(super) fn with_sound(name: &str, beats: usize) -> (Folder, Desk) {
    let folder = Folder::new(name);
    let mut desk = Desk::empty();
    desk.click("Show Arrangement");
    let onto = project::Onto::At {
        track: 1,
        at: timing::Quarters::ZERO,
    };
    desk.screen.state.act(Command::AddSound {
        path: folder.sound("One.wav", beats),
        onto,
    });
    desk.read();
    desk.click(ONE);
    (folder, desk)
}

/// So many frames of the project, which the file has as well.
fn lasts(frames: u32) -> Exact {
    Exact::new(frames.into(), 48_000).expect("part of a second")
}

/// All of a file from its beginning, as it was recorded.
fn is_unchanged(reading: &Reading) -> bool {
    *reading == Reading::new(reading.sound, 0)
}

#[test]
fn a_linked_reversal_from_the_menu_goes_to_both_copies_and_undo_keeps_the_selection() {
    let (_folder, mut desk) = with_sound("reverse-copies", 3);
    desk.key(Key::Command('d'), CMD);
    let two = "Voice, One at 2, 1 bar";
    let before = desk.screen.state.studio.project().clone();
    desk.click("Clip actions");
    assert_eq!(desk.get("Reverse sound").role, "menu-item");
    desk.click("Reverse sound");
    assert!(desk.get(two).selected);
    for place in [ONE, two] {
        assert!(desk.get(place).description.contains("Reversed"));
    }
    let song = desk.screen.state.studio.project();
    let w = &song.clips[0].sounds[0].reading;
    assert_eq!((w.backwards, w.to), (true, None));
    desk.key(Key::Command('z'), CMD);
    assert_eq!(*desk.screen.state.studio.project(), before);
    assert!(desk.get(two).selected);
    desk.key(Key::Command('d'), SHIFT);
    desk.key(Key::Command('r'), CMD);
    let song = desk.screen.state.studio.project();
    assert!(is_unchanged(&song.clips[0].sounds[0].reading));
    assert!(song.clips[1].sounds[0].reading.backwards);
    assert!(desk.get(two).description.contains("Reversed"));
    assert!(!desk.get(ONE).description.contains("Reversed"));
}

#[test]
fn a_combined_preview_changes_nothing_until_apply_and_returns_in_one_step() {
    let (_folder, mut desk) = with_sound("fade-pair", 2);
    let before = desk.screen.state.studio.project().clone();
    let step = desk.screen.state.studio.undo_step();
    desk.key(Key::Command('r'), SHIFT);
    assert_eq!(desk.get("Sound edits").role, "dialog");
    assert!(desk.get("Fade in").focused);
    assert_eq!(desk.get("Fade out").role, "slider");
    assert!(desk.get("Apply sound edits").disabled);
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(desk.get("Fade in").value, "1 ms · 48 frames");
    desk.key(
        Key::Right,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    assert_eq!(desk.get("Fade in").value, "1.021 ms · 49 frames");
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(*desk.screen.state.studio.project(), before);
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    assert!(desk.find("Sound edits").is_none());
    desk.key(Key::Command('r'), SHIFT);
    for c in ["1", "0", ".", "5"] {
        desk.letter(c);
    }
    desk.key(Key::Tab, Mods::NONE);
    assert_eq!(desk.get("Fade in").value, "10.5 ms · 504 frames");
    assert!(desk.get("Fade out").focused);
    desk.letter("2");
    desk.letter("0");
    desk.click("Reverse");
    assert!(desk.get("Reverse").checked);
    assert_eq!(*desk.screen.state.studio.project(), before);
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    desk.click("Apply sound edits");
    assert!(desk.find("Sound edits").is_none());
    let after = desk.screen.state.studio.project().clone();
    let w = &after.clips[0].sounds[0].reading;
    assert_eq!(
        (w.fade_in, w.fade_out, w.backwards),
        (lasts(504), lasts(960), true)
    );
    assert!(desk.get(ONE).selected);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(*desk.screen.state.studio.project(), before);
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    desk.key(Key::Command('z'), SHIFT);
    assert_eq!(*desk.screen.state.studio.project(), after);
}

#[test]
fn the_clip_editor_can_set_an_exact_fade_in_frames_and_remove_it() {
    let (_folder, mut desk) = with_sound("sample-fades", 1);
    desk.key(Key::Enter, Mods::NONE);
    desk.click("Edit sound of One");
    desk.click("Frames");
    desk.key(Key::Tab, Mods::NONE);
    let moved = desk
        .screen
        .accessibility_action_by_role("slider", "Fade in", rune::a11y::Action::Focus, None)
        .unwrap();
    assert!(moved);
    desk.screen.frame(0.0);
    desk.letter("7");
    desk.key(Key::Enter, Mods::NONE);
    let song = desk.screen.state.studio.project();
    assert_eq!(song.clips[0].sounds[0].reading.fade_in, lasts(7));
    assert!(desk.get("Edit sound of One").focused);
    desk.click("Edit sound of One");
    desk.click("Remove fades");
    desk.click("Apply sound edits");
    assert!(is_unchanged(
        &desk.screen.state.studio.project().clips[0].sounds[0].reading
    ));
}

#[test]
fn overlap_cannot_be_applied_and_the_settings_can_be_corrected() {
    let (_folder, mut desk) = with_sound("fade-bounds", 1);
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Command('r'), SHIFT);
    desk.letter("4");
    desk.letter("0");
    desk.letter("0");
    desk.key(Key::Tab, Mods::NONE);
    desk.letter("4");
    desk.letter("0");
    desk.letter("0");
    assert!(desk.get("Apply sound edits").disabled);
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(*desk.screen.state.studio.project(), before);
    desk.key(Key::Backspace, Mods::NONE);
    assert!(!desk.get("Apply sound edits").disabled);
    desk.key(Key::Enter, Mods::NONE);
    let w = &desk.screen.state.studio.project().clips[0].sounds[0].reading;
    assert_eq!((w.fade_in, w.fade_out), (lasts(19_200), lasts(1_920)));
}

mod anchors;
mod bounce;
mod crossfades;
mod edits;
mod finding;
mod gain;
mod sampler;
mod slicing;
mod speed;
mod transients;

#[test]
fn a_copied_groove_belongs_only_to_the_current_song() {
    let folder = Folder::new("groove");
    let file = folder.0.join("Groove.song");
    let mut desk = Desk::with(desktop::jam(), (1100.0, 680.0));
    desk.screen.state.act(Command::SaveAs(file.clone()));
    desk.read();
    desk.screen.update(|window, _| window.show_notes(0, true));
    desk.screen.frame(0.1);
    desk.click("Note actions");
    desk.click("Copy groove");
    desk.get("Apply copied groove");
    desk.screen.state.act(Command::Open(file));
    desk.read();
    desk.screen.update(|window, _| window.show_notes(0, true));
    desk.screen.frame(0.1);
    assert!(desk.find("Apply copied groove").is_none());
    desk.click("Note actions");
    assert!(desk.get("Apply groove").disabled);
    assert!(!desk.get("Copy groove").disabled);
}

#[test]
fn a_stack_of_files_cannot_bury_an_unavailable_action() {
    let folder = Folder::new("unavailable");
    let files: Vec<_> = ["One", "Two", "Three", "Four"]
        .iter()
        .map(|name| folder.sound(&format!("{name}.wav"), 1))
        .collect();
    let mut file: serde_json::Value = serde_json::from_str(&super::jam().to_text()).unwrap();
    let track = file["tracks"][0]["id"].as_str().unwrap().to_owned();
    file["scenes"][2]["slots"][track] = serde_json::json!({"does":"breathe"});
    let project = Project::read(&file.to_string()).unwrap().project;
    let mut desk = Desk::with(project, (1100., 640.));
    let before = desk.screen.state.studio.project().clone();
    let [x, y, width, height] = desk.get("Select Drums, Rolling").bounds;
    desk.screen
        .drop_files(files, Some((x + width / 2., y + height / 2.)));
    desk.screen.frame(0.);
    assert_eq!(desk.screen.state.studio.reads(), 0);
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert_eq!(
        desk.screen.state.studio.problem(),
        Some("A slot keeps an unavailable action. Drop these sounds elsewhere.")
    );
}

#[test]
fn dropping_a_file_directly_on_a_kept_slot_explains_the_refusal() {
    let folder = Folder::new("direct-unavailable");
    let sound = folder.sound("A.wav", 1);
    let mut file: serde_json::Value = serde_json::from_str(&super::jam().to_text()).unwrap();
    let track = file["tracks"][0]["id"].as_str().unwrap().to_owned();
    file["scenes"][2]["slots"][track] = serde_json::json!({"does":"breathe"});
    let project = Project::read(&file.to_string()).unwrap().project;
    let mut desk = Desk::with(project, (1100., 640.));
    let before = desk.screen.state.studio.project().clone();
    let [x, y, w, h] = desk.get("Unavailable action on Drums in Break").bounds;
    let at = Some((x + w / 2., y + h / 2.));
    desk.screen.drag_files(vec![sound.clone()], at);
    desk.screen.frame(0.);
    assert!(desk.screen.drop_rejected_hovered().is_some());
    assert!(desk.screen.state.studio.problem().is_none());
    desk.screen.drop_files(vec![sound], at);
    desk.screen.frame(0.);
    assert_eq!(
        desk.screen.state.studio.problem(),
        Some("A slot keeps an unavailable action. Drop these sounds elsewhere.")
    );
    assert_eq!(desk.screen.state.studio.reads(), 0);
    assert_eq!(desk.screen.state.studio.project(), &before);
}
