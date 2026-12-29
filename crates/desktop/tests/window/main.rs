//! The window, used by what its controls are called.

mod automation;
mod beginning;
mod buffers;
mod chords;
mod clipboard;
mod clips;
#[cfg(not(target_family = "wasm"))]
mod comping;
mod controls;
mod directions;
mod editing;
mod follow;
mod groove;
mod inputs;
mod metronome;
mod mix_lanes;
mod mixing;
mod names;
mod note_ruler;
mod note_selection;
mod note_tools;
mod notes;
mod outputs;
mod phrase;
mod plugins;
mod ports;
mod racks;
#[cfg(not(target_family = "wasm"))]
mod sounds;
mod sources;
mod strip;
mod takes;

use desktop::{Window, app, crowd, jam};
use project::Project;
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::Value;
use studio::{Command, Midi, Rehearsal, Studio};
use touch::Velocity;

mod lanes;
mod problems;
mod tempos;
mod tracks;
mod transfer;
mod zoom;

struct Desk {
    screen: Runtime<Window>,
    room: Rehearsal,
}

/// One thing on screen, as a screen reader finds it.
#[derive(Debug)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent accessibility states of the same element"
)]
struct Found {
    role: String,
    value: String,
    description: String,
    checked: bool,
    selected: bool,
    disabled: bool,
    focused: bool,
    bounds: [f32; 4],
}

impl Desk {
    fn with(project: Project, size: (f32, f32)) -> Self {
        let room = Rehearsal::default();
        let studio = Studio::new(project, Box::new(room.clone()));
        Self::around(studio, room, size)
    }

    /// A window of some size on a studio, which plays in this room.
    fn around(studio: Studio, room: Rehearsal, size: (f32, f32)) -> Self {
        let window = Window::new(studio);
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut screen = app(move || window).headless_runtime(size, env);
        screen.frame(0.0);
        Self { screen, room }
    }

    fn new() -> Self {
        Self::with(jam(), (900.0, 400.0))
    }

    /// Let time pass, in frames of sound, and draw what became of it.
    fn wait(&mut self, frames: usize) {
        self.room.wait(frames);
        self.screen.frame(0.1);
    }

    fn all(&self) -> Vec<(String, Found)> {
        let tree = self.screen.accessibility_json().to_string();
        let tree: Value = serde_json::from_str(&tree).expect("it is JSON");
        let (mut all, mut left) = (vec![], vec![&tree]);
        while let Some(node) = left.pop() {
            let text = |name: &str| node[name].as_str().unwrap_or_default().to_owned();
            let number = |index: usize| node["bounds"][index].as_f64().unwrap_or_default();
            #[expect(clippy::cast_possible_truncation, reason = "a place on screen")]
            let bounds = [0, 1, 2, 3].map(|index| number(index) as f32);
            let states = node["states"].as_array();
            let is = |state| states.is_some_and(|states| states.iter().any(|on| on == state));
            let found = Found {
                role: text("role"),
                value: text("value"),
                description: text("description"),
                checked: is("checked"),
                selected: is("selected"),
                disabled: is("disabled"),
                focused: is("focused"),
                bounds,
            };
            all.push((text("name"), found));
            left.extend(node["children"].as_array().into_iter().flatten());
        }
        all
    }

    fn find(&self, name: &str) -> Option<Found> {
        let mut all = self.all().into_iter();
        all.find(|(called, _)| called == name)
            .map(|(_, found)| found)
    }

    #[track_caller]
    fn get(&self, name: &str) -> Found {
        self.find(name).expect(name)
    }

    #[track_caller]
    fn click(&mut self, name: &str) {
        let [x, y, width, height] = self.get(name).bounds;
        let (x, y) = (x + width / 2.0, y + height / 2.0);
        self.screen.pointer_down(x, y);
        self.screen.pointer_up(x, y);
        self.screen.frame(0.0);
    }

    fn key(&mut self, key: Key, mods: Mods) {
        self.screen.key(KeyEvent { key, mods });
        self.screen.frame(0.0);
    }

    fn letter(&mut self, letter: &str) {
        self.key(Key::Text(letter.into()), Mods::default());
    }

    fn letters(&mut self, letters: &str) {
        for letter in letters.chars() {
            self.letter(&letter.to_string());
        }
    }

    /// What can be chosen from the list that is open, from top to bottom.
    fn choices(&self) -> Vec<String> {
        let all = self.all().into_iter();
        let mut all: Vec<_> = all
            .filter(|(_, found)| found.role == "menu-item-radio")
            .map(|(name, found)| (found.bounds[1], name))
            .collect();
        all.sort_by(|(one, _), (other, _)| one.total_cmp(other));
        all.into_iter().map(|(_, name)| name).collect()
    }
}

/// Draw until something is so that somebody else has to say, like the thread that writes a
/// recording down. No sound passes meanwhile, and a rehearsal is much faster than they are.
#[track_caller]
fn until(desk: &mut Desk, mut is_so: impl FnMut(&Desk) -> bool) {
    let mut tries = 0;
    while !is_so(desk) {
        tries += 1;
        assert!(tries < 4_000, "it never was");
        desk.wait(0);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn a_scene_is_launched_and_shows_where_it_will_land() {
    let mut desk = Desk::new();
    desk.click("Play");
    desk.wait(40_000);
    assert_eq!(desk.get("Drums, Rolling").value, "");
    desk.click("Launch Drop");
    desk.wait(480);
    assert_eq!(desk.get("Drums, Rolling").value, "plays at 2");
    assert_eq!(desk.get("Bass, Reese").value, "plays at 2");
    desk.wait(66_240);
    assert_eq!(desk.get("Bass, Reese").value, "playing");
    desk.click("Stop Bass");
    desk.wait(480);
    assert_eq!(desk.get("Bass, Reese").value, "stops at 3");
    desk.click("Stop");
    assert!(desk.find("Play").is_some());
}

#[test]
fn a_late_launch_says_what_held_it() {
    let mut desk = Desk::new();
    desk.click("Play");
    // Bar 2 is heard at frame 72,414, and it is too late 129 ms before.
    desk.wait(70_080);
    desk.click("Launch Drop");
    desk.wait(480);
    assert_eq!(
        desk.get("Drums, Rolling").value,
        "plays at 3 · Spectral 85 ms"
    );
    assert_eq!(desk.get("3 · Spectral 85 ms").role, "status");
    desk.click("Latency 129 ms");
    assert!(desk.find("Equalizer").is_some());
    desk.key(Key::Escape, Mods::default());
    assert!(desk.find("Equalizer").is_none());
}

#[test]
fn a_single_device_that_delays_the_track_is_named() {
    let mut song = jam();
    song.master.devices.clear();
    song.tracks[1].devices.retain(|device| {
        device.kind == "bass"
            || device.settings.get("frames").and_then(Value::as_u64) == Some(4_096)
    });
    song.controls.clear();
    let mut desk = Desk::with(song, (1_064.0, 400.0));
    desk.click("Latency 85 ms");
    assert!(desk.find("Spectral").is_some());
}

#[test]
fn capture_can_be_mapped_before_playing() {
    let mut desk = Desk::new();
    let pads = desk.screen.state.studio.controller();
    let pad = Midi::NoteOn {
        channel: 0,
        key: 36,
        velocity: Velocity::from_7_bits(100),
    };
    assert!(desk.get("Capture").disabled);
    desk.click("Map");
    desk.click("Capture");
    pads.say(pad);
    desk.screen.frame(0.1);
    assert_eq!(desk.get("Capture").description, "C1");
    desk.click("Map");
    desk.click("Launch Drop");
    desk.wait(48_000);
    desk.click("Stop");
    desk.wait(9_600);
    pads.say(pad);
    desk.screen.frame(0.1);
    assert_eq!(desk.screen.state.studio.undo_name(), Some("Capture"));
}

#[test]
fn everything_on_stage_works_from_the_keyboard() {
    let mut desk = Desk::new();
    desk.letter("1");
    desk.wait(9_600);
    assert_eq!(desk.get("Drums, Rolling").value, "playing");
    desk.letter("2");
    desk.wait(480);
    assert_eq!(desk.get("Drums, Fours").value, "plays at 2");
    desk.letter("0");
    desk.wait(480);
    assert_eq!(desk.get("Drums, Rolling").value, "stops at 2");
    desk.letter("b");
    desk.wait(66_240);
    assert_eq!(desk.get("Drums, Rolling").value, "");
    // Space plays and stops, even while a button has the focus.
    desk.click("Launch Drop");
    desk.wait(480);
    desk.letter(" ");
    assert!(desk.find("Play").is_some());
    desk.letter(" ");
    assert!(desk.find("Stop").is_some());
}

#[test]
fn opening_from_the_menu_or_keyboard_keeps_the_take() {
    let mut desk = Desk::new();
    desk.click("Launch Drop");
    desk.wait(96_000);
    desk.click("Stop");
    desk.wait(9_600);
    desk.click("Project");
    desk.click("Open");
    let why = Some("Capture your take first");
    assert_eq!(desk.screen.state.studio.problem(), why);
    desk.screen.state.act(Command::Dismiss);
    desk.key(
        Key::Command('o'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    assert_eq!(desk.screen.state.studio.problem(), why);
    assert!(!desk.get("Capture").disabled);
}

#[test]
fn a_captured_jam_is_undone_and_done_again() {
    let mut desk = Desk::new();
    assert!(desk.get("Capture").disabled);
    assert!(desk.get("Undo").disabled);
    desk.click("Launch Drop");
    desk.wait(96_000);
    desk.click("Capture");
    desk.wait(480);
    assert!(desk.find("Jam (unsaved)").is_some());
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    desk.key(Key::Command('z'), command);
    assert!(desk.find("Jam").is_some());
    let shift = Mods {
        shift: true,
        ..command
    };
    desk.key(Key::Command('z'), shift);
    assert!(desk.find("Jam (unsaved)").is_some());
    desk.click("Undo");
    assert!(desk.get("Undo").disabled);
}

#[test]
fn a_problem_waits_until_it_is_dismissed() {
    let mut broken = jam();
    broken.tracks[1].devices.swap(0, 1);
    let mut desk = Desk::with(broken, (1_400.0, 400.0));
    desk.click("Play");
    let problem = "Bass: an instrument comes first";
    assert!(desk.find(problem).is_some());
    desk.key(Key::Escape, Mods::default());
    assert!(desk.find(problem).is_none());
}

/// There is little room for it, and pressing it shows the rest.
#[test]
fn all_of_a_problem_can_be_read() {
    let mut desk = Desk::with(jam(), (1_400.0, 320.0));
    let problem = "Damaged and left out or set back: a clip on Drums that isn't there, a note in \
                   Two step, the loop and 3 more";
    desk.screen.state.studio.report(problem.into());
    desk.wait(480);
    let [_, _, narrow, _] = desk.get(problem).bounds;
    assert!(desk.find("Dismiss").is_none());
    desk.click("Problem");
    let all = desk.all();
    let whole = all.iter().filter(|(name, _)| name == problem);
    let tall = whole.map(|(_, found)| found.bounds[3]).fold(0.0, f32::max);
    assert!(
        narrow > 60.0 && narrow < 400.0 && tall > 20.0,
        "{narrow} wide, {tall} high"
    );
    desk.click("Dismiss");
    assert!(desk.find("Problem").is_none());
    assert!(desk.find(problem).is_none());
    // The next one isn't opened by itself.
    desk.screen.state.studio.report("Something else".into());
    desk.wait(480);
    assert!(desk.find("Dismiss").is_none());
}

/// One can't push away another that nobody has read.
#[test]
fn all_problems_can_be_read_and_the_first_says_how_many_there_are() {
    let mut desk = Desk::with(jam(), (1_400.0, 320.0));
    let (one, two) = ("The first of them", "Something else");
    for problem in [one, two] {
        desk.screen.state.studio.report(problem.into());
    }
    desk.wait(480);
    assert!(desk.find("2 problems: The first of them").is_some());
    assert!(desk.find(two).is_none());
    // Whoever steps back without opening them has only seen the first.
    desk.key(Key::Escape, Mods::default());
    assert!(desk.find(two).is_some());
    desk.screen.state.studio.report(one.into());
    desk.wait(480);
    desk.click("Problem");
    assert!(desk.find(one).is_some() && desk.find(two).is_some());
    // However many there are, they fit into the window.
    for problem in 0..40 {
        let problem = format!("Number {problem} of all that can go wrong with one song");
        desk.screen.state.studio.report(problem);
    }
    desk.wait(480);
    let [_, top, _, height] = desk.get("Dismiss").bounds;
    assert!(top + height < 320.0, "{top}, {height} high");
    let [_, _, _, height] = desk.get(one).bounds;
    assert!(height > 10.0, "{height} high");
    desk.click("Dismiss");
    assert_eq!(desk.screen.state.studio.problem(), None);
    assert!(desk.find("Problem").is_none());
}

#[test]
fn everything_that_can_be_pressed_has_a_name_of_its_own() {
    for project in [jam(), crowd()] {
        let desk = Desk::with(project, (1_400.0, 900.0));
        let buttons = desk.all().into_iter().filter(|(_, on)| on.role == "button");
        let mut count = 0;
        for (name, found) in buttons {
            assert!(!name.is_empty(), "{found:?}");
            assert!(found.bounds[3] >= 24.0, "{name} is too small to hit");
            count += 1;
        }
        assert!(count > 15);
    }
}

/// Track names and scene buttons stay in sight, and nothing is drawn over
/// anything else.
#[test]
fn nothing_overlaps_on_a_big_song() {
    let mut desk = Desk::with(crowd(), (1_400.0, 900.0));
    desk.click("Launch Scene 2");
    desk.wait(40_000);
    desk.click("Launch Scene 4");
    desk.wait(480);
    let slots: Vec<_> = desk
        .all()
        .into_iter()
        .filter(|(name, on)| on.role == "button" && name.contains(", "))
        .collect();
    assert!(slots.len() > 500, "{}", slots.len());
    for (name, slot) in slots {
        assert_eq!(slot.bounds[2..], [118.0, 24.0], "{name}");
    }
}

#[test]
fn a_pad_is_mapped_by_pressing_a_button_and_then_the_pad() {
    let mut desk = Desk::new();
    let pads = desk.screen.state.studio.controller();
    let pad = |key| Midi::NoteOn {
        channel: 0,
        key,
        velocity: Velocity::from_7_bits(100),
    };
    desk.click("Map");
    desk.click("Launch Drop");
    assert!(desk.find("Play").is_some(), "nothing was launched");
    pads.say(pad(36));
    desk.screen.frame(0.1);
    assert_eq!(desk.get("Launch Drop").description, "C1");
    desk.click("Map");
    pads.say(pad(36));
    desk.screen.frame(0.1);
    desk.wait(9_600);
    assert_eq!(desk.get("Drums, Rolling").value, "playing");

    desk.click("Map");
    desk.click("Launch Drop");
    desk.key(Key::Backspace, Mods::default());
    assert_eq!(desk.get("Launch Drop").description, "");
    desk.key(Key::Escape, Mods::default());
    desk.click("Launch Second drop");
    desk.wait(480);
    assert_eq!(desk.get("Drums, Fours").value, "plays at 2");
}

#[test]
fn a_control_is_switched_and_shows_it() {
    let mut desk = Desk::new();
    let on = |desk: &Desk| desk.get("Bass, Oversampling").checked;
    desk.click("Play");
    desk.wait(48_000);
    assert!(!on(&desk));
    desk.click("Bass, Oversampling");
    desk.wait(9_600);
    assert!(on(&desk));
    desk.click("Bass, Oversampling");
    desk.wait(9_600);
    assert!(!on(&desk));
}

#[test]
fn keys_play_the_track_whose_name_was_pressed() {
    let mut desk = Desk::new();
    let keys = desk.screen.state.studio.controller();
    desk.click("Keys play Bass");
    assert!(desk.get("Keys play Bass").checked);
    desk.click("Play");
    desk.wait(48_000);
    keys.say(Midi::NoteOn {
        channel: 0,
        key: 40,
        velocity: Velocity::from_7_bits(100),
    });
    desk.wait(9_600);
    desk.click("Capture");
    desk.wait(480);
    let clips = &desk.screen.state.studio.project().clips;
    assert_eq!(clips.last().unwrap().name, "Take 1");
    desk.click("Keys play Bass");
    assert!(!desk.get("Keys play Bass").checked);
}

#[test]
fn an_export_shows_how_far_it_is_and_where_it_went() {
    let folder = std::env::temp_dir().join(format!("window-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let mut song = jam();
    for track in song.tracks.iter_mut() {
        track.placements[0].length = timing::Quarters::whole(64);
    }
    let mut desk = Desk::with(song, (1_600.0, 400.0));
    let room = desk.room.clone();
    let held = room.hold_files();
    let export = Command::Export(folder.clone());
    desk.screen.update(|window, _| window.act(export));
    desk.screen.frame(0.1);
    assert!(
        desk.get("Stop export")
            .description
            .starts_with("Exporting ")
    );
    drop(held);
    let began = std::time::Instant::now();
    while desk.find("Stop export").is_some() {
        assert!(began.elapsed().as_secs() < 30, "it never ends");
        std::thread::sleep(std::time::Duration::from_millis(5));
        desk.screen.frame(0.1);
    }
    assert!(folder.join("Jam/Mix.wav").exists());
    desk.screen.state.studio.report("Something else".into());
    desk.click("Dismiss export");
    assert!(desk.find("Dismiss export").is_none());
    assert!(desk.find("Something else").is_some(), "nobody has read it");
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn everything_in_the_transport_fits_in_the_smallest_window() {
    let mut desk = Desk::with(jam(), (1_064.0, 320.0));
    desk.click("Launch Drop");
    // Late enough that latency moves it to the bar after.
    desk.wait(65_280);
    desk.click("Launch Break");
    desk.wait(480);
    let held = "3 · Spectral 85 ms";
    assert!(
        desk.all()
            .iter()
            .any(|(_, found)| found.role == "status" && found.bounds[2] > 104.0),
        "{held}"
    );
    let mut names = vec!["Stop", "Latency 129 ms", "Show Launcher"];
    names.splice(1..1, ["Loop", "Metronome", "Tempo", "Time signature"]);
    names.extend(["Show Arrangement", "Capture", "Undo", "Redo", "Edit", "Map"]);
    names.push("Project");
    let mut end = 0.0;
    for name in names {
        let [x, _, width, _] = desk.get(name).bounds;
        assert!(
            x >= end && x + width <= 1_064.0,
            "{name} at {x}, {width} wide"
        );
        end = x + width;
    }
}

#[test]
fn the_song_itself_is_behind_its_name() {
    let mut desk = Desk::new();
    assert_eq!(desk.get("Project").description, "Jam");
    assert!(desk.find("Save").is_none());
    desk.click("Project");
    for name in ["New", "Open", "Save", "Save As", "Export"] {
        assert_eq!(desk.get(name).role, "menu-item");
    }
    desk.key(Key::Escape, Mods::default());
    assert!(desk.find("Save").is_none());
    // Space still plays, and pressing anything else closes it.
    desk.click("Project");
    desk.letter(" ");
    assert!(desk.find("Save").is_some());
    assert!(desk.screen.state.studio.is_playing());
    desk.click("Project");
    assert!(desk.find("Save").is_none());
}

#[test]
fn a_song_is_made_from_nothing() {
    let mut desk = Desk::with(Project::default(), (960.0, 500.0));
    assert!(desk.find("New track").is_none());
    desk.click("Edit");
    desk.click("New track");
    desk.click("New scene");
    desk.click("Rename Track 1");
    assert_eq!(desk.get("Name").value, "Track 1");
    for letter in ["S", "u", "b", " ", "2"] {
        desk.letter(letter);
    }
    assert!(desk.find("Play").is_some(), "the space went into the name");
    desk.key(Key::Enter, Mods::default());
    assert!(desk.find("Name").is_none());
    assert!(desk.find("Rename Sub 2").is_some());
    desk.letter(" ");
    assert!(desk.find("Stop").is_some(), "and now it plays");
    desk.click("Stop");

    desk.click("Rename Scene 1");
    desk.letter("x");
    desk.key(Key::Escape, Mods::default());
    assert!(desk.find("Rename Scene 1").is_some());
    // Going on with something else keeps the name.
    desk.click("Rename Scene 1");
    desk.letter("A");
    desk.click("New clip on Sub 2 in Scene 1");
    assert!(desk.find("Rename A").is_some());
    desk.click("Rename Clip 1");
    desk.letter("B");
    desk.key(Key::Enter, Mods::default());
    assert!(desk.find("Rename B").is_some());

    desk.click("Delete A");
    assert!(desk.find("Rename A").is_none());
    desk.click("Delete Sub 2");
    assert!(desk.screen.state.studio.project().tracks.is_empty());
    desk.click("Undo");
    desk.click("Undo");
    assert!(desk.find("Sub 2, B").is_some(), "and all of it is back");
}

#[test]
fn a_scene_that_is_deleted_plays_on_and_the_others_keep_their_place() {
    let mut desk = Desk::new();
    desk.click("Launch Second drop");
    desk.wait(9_600);
    assert_eq!(desk.get("Drums, Fours").value, "playing");
    desk.click("Edit");
    desk.click("Delete Drop");
    desk.wait(960);
    assert_eq!(desk.get("Drums, Fours").value, "playing");
    desk.click("Undo");
    desk.wait(960);
    assert_eq!(desk.get("Drums, Fours").value, "playing");
    desk.click("Delete Second drop");
    desk.wait(960);
    let playing = |desk: &Desk| desk.all().iter().any(|(_, on)| on.value == "playing");
    assert!(!playing(&desk), "nothing else is lit instead");
    assert!(desk.screen.state.studio.is_playing());
}

#[test]
fn the_tempo_is_pulled_and_typed_while_the_song_is_stopped() {
    let mut desk = Desk::new();
    let tempo = |desk: &Desk| desk.get("Tempo").value;
    assert_eq!(tempo(&desk), "174 BPM");
    let spot = desk.spot("Tempo", 20.0);
    desk.pull(spot, (-8.0, 0.0));
    assert_eq!(tempo(&desk), "170 BPM");
    desk.click("Undo");
    assert_eq!(tempo(&desk), "174 BPM", "it was one step");
    desk.pull(spot, (0.0, 0.0));
    assert!(desk.get("Undo").disabled, "nothing changed");
    for letter in ["1", "4", "0", ".", "2", "5"] {
        desk.letter(letter);
    }
    desk.key(Key::Enter, Mods::default());
    assert_eq!(tempo(&desk), "140.25 BPM");
    desk.key(Key::Up, Mods::default());
    assert_eq!(tempo(&desk), "141.25 BPM");
    desk.press("Tempo", 20.0, 2);
    assert_eq!(tempo(&desk), "120 BPM");
    desk.click("Play");
    desk.wait(480);
    desk.pull(spot, (-8.0, 0.0));
    assert_eq!(tempo(&desk), "120 BPM", "not while it plays");
    let why = "The tempo can only change while the song is stopped";
    assert_eq!(desk.get("Problem").description, why);
}

#[test]
fn deleting_a_track_never_shows_the_devices_of_another() {
    let mut desk = Desk::with(crowd(), (1_200.0, 600.0));
    desk.click("Devices of Kick 1");
    assert!(desk.find("Kick 1 chain").is_some());
    desk.click("Edit");
    desk.click("Delete Kick 1");
    assert!(desk.find("Rename Kick 1").is_none());
    let all = desk.all();
    let chains = all.iter().filter(|(name, _)| name.ends_with(" chain"));
    assert_eq!(chains.count(), 0);
}
