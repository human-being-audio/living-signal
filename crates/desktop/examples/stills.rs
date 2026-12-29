//! Pictures of the window, with nobody listening.
//!
//! `cargo run -p desktop --example stills -- --still late --settle --snap late.png`

#[path = "stills/comping.rs"]
mod comping;
#[path = "stills/directions.rs"]
mod directions;
#[path = "stills/faders.rs"]
mod faders;
#[path = "stills/first.rs"]
mod first;
#[path = "stills/groove.rs"]
mod groove;
#[path = "stills/joins.rs"]
mod joins;
#[path = "stills/library.rs"]
mod library;
#[path = "stills/lost.rs"]
mod lost;
#[path = "stills/outputs.rs"]
mod outputs;
#[path = "stills/passes.rs"]
mod passes;
#[path = "stills/ports.rs"]
mod ports;
#[path = "stills/problems.rs"]
mod problems;
#[path = "stills/racks.rs"]
mod racks;
#[path = "stills/sounds.rs"]
mod sounds;
#[path = "stills/takes.rs"]
mod takes;
use sounds::{sounding, sounding_for};

use desktop::{NoteLane, Window, app, crowd, jam};
use project::{
    Chain, Device, Does, Edit, Format, LaneEdit, MeterChange, Note, Placement, Project, Region,
    Step, TempoPoint, What,
};
use studio::{Command, Condition, Gesture, GivenUp, Listed, Midi, Rehearsal, Studio, Understudies};
use timing::Quarters;
use touch::{Tuning, Velocity};

/// A window on a song, after doing something every so many frames.
fn after(project: Project, steps: &[(usize, Command)]) -> Window {
    let room = Rehearsal::default();
    let mut window = Window::new(Studio::new(project, Box::new(room.clone())));
    for (frames, command) in steps {
        room.wait(*frames);
        window.look();
        window.act(command.clone());
        room.wait(480);
        window.look();
    }
    window
}

/// Watch while it plays, fifty times a second, so that every scope and meter has seen it.
fn listen(window: &mut Window, room: &Rehearsal, looks: usize) {
    for _ in 0..looks {
        room.wait(960);
        window.look();
    }
}

fn launch(row: usize) -> Command {
    Command::Perform(Gesture::LaunchScene(row))
}

fn crowded(editing: bool) -> Window {
    let nudge = Command::Nudge {
        track: 0,
        microseconds: 1,
    };
    let steps = [(0, launch(1)), (90_000, launch(3)), (40_000, nudge)];
    let mut window = after(crowd(), &steps);
    window.act(launch(5));
    if editing {
        window.edit();
    }
    window
}

fn note_lane(name: &str) -> Window {
    let mut song = accented();
    if name != "velocity" {
        let changes = [0, 2, -3, 6, -2, 4, -6, -1, 2, 0, 3, -4];
        for (note, shift) in song.clips[3].notes.iter_mut().zip(changes) {
            note.tuning = Tuning::new(shift * (1 << 22));
            note.release = Velocity::new(u16::MAX - note.velocity.get());
        }
    }
    if name == "chance" {
        let chances = [1000, 500, 250, 750, 625, 1000, 375, 500, 0, 750, 250, 1000];
        for (note, chance) in song.clips[3].notes.iter_mut().zip(chances) {
            note.chance = chance;
        }
    }
    let mut window = after(song, &[(0, launch(0)), (30_000, Command::Dismiss)]);
    window.show_notes(3, false);
    window.show_note_lane(match name {
        "tuning" => NoteLane::Tuning,
        "chance" => NoteLane::Chance,
        "release" => NoteLane::Release,
        _ => NoteLane::Velocity,
    });
    window
}

/// At 174 BPM a bar is 66,207 frames, and everything is heard 6,207 late.
fn playing(name: &str) -> Option<Window> {
    Some(match name {
        "rack" | "rack-chain" | "rack-devices" | "rack-crowd" | "macros" | "macro-heard"
        | "macro-routes" | "macro-crowd" | "macro-small" | "saved-rack" | "saved-crowd"
        | "rack-details" => racks::view(name),
        "ports" | "missing-ports" | "receivers" | "receiving" | "keys-crowd" => ports::view(name),
        "queued" => after(jam(), &[(0, Command::Play), (40_000, launch(0))]),
        "late" => after(jam(), &[(0, launch(0)), (200_000, launch(2))]),
        "metronome" => {
            let steps = [
                (0, Command::Metronome(true)),
                (0, launch(0)),
                (200_000, launch(2)),
            ];
            after(jam(), &steps)
        }
        "crowd" | "crowd-transfer" => crowded(name == "crowd-transfer"),
        "mix" => {
            let jam = jam();
            let (bass, mix) = (jam.tracks[1].id, jam.master.id);
            let set = |part, what, value: f64| (0, Command::Edit(Edit::set(part, what, value)));
            let solo = Edit::Solo { track: 0, on: true };
            let steps = [
                (0, launch(0)),
                set(bass, What::VOLUME, -8.5),
                set(bass, What::PAN, -0.3),
                (0, Command::Edit(solo)),
                set(mix, What::VOLUME, 6.0),
                (100_000, Command::Dismiss),
            ];
            let mut window = after(jam, &steps);
            window.show_devices(1);
            window
        }
        "notes" => {
            let mut window = after(jam(), &[(0, launch(0))]);
            window.show_notes(3, true);
            window
        }
        "velocity" | "tuning" | "release" | "chance" => note_lane(name),
        "arrangement" => {
            let back = Command::Perform(Gesture::BackToArrangement(Some(0)));
            let region = Region {
                at: Quarters::whole(48),
                length: Quarters::whole(16),
                on: true,
            };
            let steps = [
                (0, Command::StartAt(Quarters::whole(8))),
                (0, Command::Edit(Edit::Loop(region))),
                (0, Command::Play),
                (150_000, launch(0)),
                (400_000, launch(1)),
                (400_000, Command::Capture),
                (480, back),
                (100_000, Command::Dismiss),
            ];
            let mut window = after(jam(), &steps);
            window.show_arrangement();
            window
        }
        // It slows down into two bars of 7/8 and picks up from there.
        "tempos" => {
            let mut song = arranged();
            let point = |beat, speed, ramp| TempoPoint {
                at: Quarters::whole(beat),
                speed: Quarters::whole(speed),
                ramp,
            };
            song.tempos = vec![
                point(16, 174, true),
                point(32, 128, false),
                point(60, 128, true),
                point(80, 174, false),
            ];
            let bar = |bar, beats, unit| MeterChange { bar, beats, unit };
            song.meters = vec![bar(8, 7, 8), bar(12, 4, 4)];
            let steps = [
                (0, Command::StartAt(Quarters::whole(16))),
                (0, Command::Play),
                (170_000, Command::Dismiss),
            ];
            let mut window = after(song, &steps);
            window.show_arrangement();
            window
        }
        // A synth whose filter opens over eight bars, and is played by hand after that.
        "lanes" => swept(),
        // The same in the Launcher, with a fader for each under the bass.
        "turned" => {
            let mut window = swept();
            window.show_launcher();
            window.show_devices(1);
            window
        }
        "grid" | "clip-grid" => editing_grid(name == "clip-grid"),
        "arranged-crowd" => {
            let mut window = after(crowd(), &[(0, Command::Play)]);
            window.show_arrangement();
            window
        }
        _ => return None,
    })
}

/// The shared grid while a song plays.
fn editing_grid(clip: bool) -> Window {
    let mut window = after(
        arranged(),
        &[(0, Command::Play), (240_000, Command::Dismiss)],
    );
    window.show_arrangement();
    if clip {
        window.show_notes(3, true);
    }
    window.show_grid(clip);
    window
}

/// The jam with its clips on the Arrangement.
fn arranged() -> Project {
    let mut song = jam();
    for (track, placed) in song.tracks.iter_mut().enumerate() {
        for bar in 0..4_u32 {
            let slot = track + 3 * (bar as usize % 2);
            let clip = u32::try_from(slot).unwrap_or(0) % 6;
            let (at, length) = (Quarters::whole(bar * 16), Quarters::whole(16));
            let offset = Quarters::ZERO;
            if bar == 0 {
                placed.placements.clear();
            }
            placed.placements.push(Placement {
                clip,
                at,
                length,
                offset,
                ..Placement::default()
            });
        }
    }
    song
}

/// The beat of a point, where it is, and whether it goes in a line to the next.
type Drawn = (u32, f64, bool);

/// The jam with a plugin on the bass that the song turns.
fn swept() -> Window {
    let mut song = arranged();
    song.controls.clear();
    let sweep = Device::plugin(Format::Clap, "test.Sweep", "Sweep", false);
    song.tracks[1].devices.push(sweep);
    let device = song.tracks[1].devices.len() - 1;
    let room = Rehearsal::default();
    let rack = Understudies::of(&[("Sweep", false)], &[]);
    let studio = Studio::new(song, Box::new(room.clone())).with(Box::new(rack));
    let mut window = Window::new(studio);
    let beat = Quarters::whole;
    let lanes: [(u32, &[Drawn]); 3] = [
        (
            10,
            &[
                (0, 400.0, true),
                (32, 16_000.0, false),
                (36, 2_000.0, true),
                (48, 9_000.0, true),
                (64, 9_000.0, false),
            ],
        ),
        (11, &[(0, 0.2, false), (32, 0.7, false), (48, 0.35, false)]),
        (2, &[(0, 1.0, false), (16, 4.0, false), (48, 7.0, false)]),
    ];
    for (control, (setting, points)) in lanes.into_iter().enumerate() {
        window.act(Command::Automate {
            track: 1,
            device,
            setting,
        });
        let control = window.studio.project().controls[control].id;
        for &(at, value, line) in points {
            let at = beat(at);
            let edit = LaneEdit::Add(Step {
                at,
                value,
                line,
                source_line: None,
            });
            window.act(Command::Edit(Edit::Lane { control, edit }));
        }
    }
    window.show_arrangement();
    window.act(Command::StartAt(beat(16)));
    window.act(Command::Play);
    listen(&mut window, &room, 177);
    window
}

/// The jam with a bass line that is played harder and softer.
fn accented() -> Project {
    let mut song = jam();
    let line = [
        (0, 2, 41, 100.0),
        (2, 1, 41, 35.0),
        (3, 2, 44, 80.0),
        (5, 1, 41, 20.0),
        (6, 3, 39, 92.0),
        (9, 1, 39, 45.0),
        (10, 1, 46, 60.0),
        (11, 1, 48, 70.0),
        (12, 4, 36, 80.0),
        (12, 4, 43, 55.0),
    ];
    let sixteenths = |count| Quarters::new(count, 4).unwrap_or_default();
    let note = |(at, length, key, percent): (i64, i64, u8, f32)| {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is up to 65,535"
        )]
        let bits = (percent * 655.35).round() as u16;
        Note {
            at: sixteenths(at),
            length: sixteenths(length),
            key,
            velocity: Velocity::new(bits),
            ..Note::default()
        }
    };
    song.clips[3].notes = line.map(note).to_vec();
    song
}

/// The sound behind every device of the bass, after two bars.
fn signal() -> Window {
    let room = Rehearsal::default();
    let mut window = Window::new(Studio::new(jam(), Box::new(room.clone())));
    window.show_devices(1);
    window.act(Command::Perform(Gesture::LaunchScene(0)));
    listen(&mut window, &room, 250);
    window
}

/// The bass track records the song itself, which is all that a microphone in here can hear.
fn recording(is_arranged: bool) -> Window {
    let room = Rehearsal::default();
    let mut window = Window::new(Studio::new(arranged(), Box::new(room.clone())));
    let choice = window.studio.choices().get(2).cloned();
    window.act(Command::Listen { track: 1, choice });
    if is_arranged {
        window.show_arrangement();
    }
    window.act(Command::Play);
    listen(&mut window, &room, 700);
    window
}

/// Every track can listen to something, and one does.
fn inputs() -> Window {
    let room = Rehearsal::default();
    let mut window = Window::new(Studio::new(jam(), Box::new(room.clone())));
    let choice = window.studio.choices().first().cloned();
    window.act(Command::Listen { track: 1, choice });
    window.edit();
    listen(&mut window, &room, 5);
    window
}

/// A second instrument plays along through the track's devices.
fn monitoring(view: &str) -> Window {
    let room = Rehearsal::default();
    let (song, track) = if matches!(view, "monitor-crowd" | "buffer-crowd") {
        (crowd(), 5)
    } else {
        (arranged(), 1)
    };
    let mut window = Window::new(Studio::new(song, Box::new(room.clone())));
    let choice = window.studio.choices().get(2).cloned();
    window.act(Command::Listen { track, choice });
    window.act(Command::Monitor { track, on: true });
    if view == "monitor-arranged" {
        window.show_arrangement();
        window.act(Command::Play);
    } else {
        window.act(Command::Perform(Gesture::LaunchScene(0)));
    }
    for block in hits(960 * 150, 16_552).as_chunks::<960>().0 {
        room.feed(block);
        window.look();
    }
    match view {
        "monitor" => window.show_inputs(track),
        "monitor-delay" => window.show_latency(true),
        "buffer-crowd" => {
            room.faults(3, 1);
            window.show_latency(true);
        }
        _ => {}
    }
    window
}

/// A beat as it might come from a file: a hit on every quarter, and noise in between.
fn hits(frames: usize, every: usize) -> Vec<[f32; 2]> {
    let mut state = 1_u32;
    let frame = |at: usize| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = f32::from(u16::try_from(state >> 16).unwrap_or(0)) / 32_768.0 - 1.0;
        let gone = |since: usize, length: f32| {
            f32::from(u16::try_from(since).unwrap_or(u16::MAX)) / length
        };
        let hit = libm::expf(-gone(at % every, 4_000.0));
        let hat = 0.3 * libm::expf(-gone((at + every / 2) % every, 1_200.0));
        [noise * (0.9 * hit + hat); 2]
    };
    (0..frames).map(frame).collect()
}

fn phrase(follow: bool) -> Window {
    let mut song = arranged();
    if follow {
        song.controls[0].steps = vec![
            Step::new(Quarters::whole(18), 1.0),
            Step::new(Quarters::whole(28), 0.0),
        ];
    }
    let mut window = after(song, &[(0, Command::StartAt(Quarters::whole(24)))]);
    window.set_automation_follows_clips(follow);
    window.show_clip_actions();
    window
}

fn inactive(arrangement: bool) -> Window {
    let mut song = arranged();
    song.controls[0].name = "Warmth".into();
    song.controls[0].turns.what = "warmth".into();
    song.controls[0].steps = vec![
        Step::new(Quarters::ZERO, 0.625),
        Step::new(Quarters::whole(32), 0.25),
    ];
    let mut window = after(song, &[]);
    if arrangement {
        window.show_arrangement();
    }
    window
}

fn stopped(name: &str) -> Window {
    match name {
        "comp" | "comp-crowd" => comping::still(name == "comp-crowd"),
        "sounds" => sounding(false).expect("there is room for a few files"),
        "crossfade" | "crossfaded" => joins::still(name == "crossfade"),
        "transients" => {
            let mut window = sounding(false).expect("there is room for a few files");
            window.show_transients();
            window
        }
        "sound-edits" | "reversed" | "speed" | "sped" | "speed-crowd" | "gain" | "gained"
        | "gain-crowd" => sounds::edits(name),
        "anchors" | "anchors-crowd" | "anchored" | "pitch" | "pitch-crowd" => sounds::anchors(name),
        "bounce" | "bounce-crowd" | "bounce-menu" | "bouncing" | "bouncing-crowd" => {
            sounds::bounce(name)
        }
        "slices" | "slices-crowd" | "pads" | "pads-crowd" => sounds::slices(name),
        "find" | "find-crowd" | "find-empty" | "sample" | "sample-crowd" | "sampler"
        | "sampler-crowd" => sounds::finder(name),
        "sound" => sounding(true).expect("there is room for a few files"),
        _ => without_sound(name),
    }
}

fn without_sound(name: &str) -> Window {
    let mut window = after(jam(), &[]);
    match name {
        "problem" => {
            let problem = "Damaged and left out or set back: a clip on Drums that isn't \
                           there, a note in Two step, the loop and 3 more";
            window.studio.report(problem.into());
            let other = "Sounds are missing: Vocal: the file isn't there";
            window.studio.report(other.into());
            window.show_problem(true);
        }
        "launcher-transfer" => {
            let mut song = jam();
            song.scenes[1].name = "Second drop with the drums".into();
            window = after(song, &[(0, Command::StartAt(Quarters::whole(12)))]);
            window.edit();
        }
        "groove" | "groove-menu" => window = groove::groove(name == "groove-menu"),
        "quantize" | "note-menu" => {
            let mut song = accented();
            song.clips[3].notes[3].at = Quarters::new(21, 16).unwrap_or_default();
            window = after(song, &[]);
            window.show_notes(3, true);
            if name == "quantize" {
                window.show_quantize();
            } else {
                window.show_note_actions();
            }
        }
        "chords" | "source-menu" => {
            let mut song = arranged();
            song.clips[1].notes.clone_from(&accented().clips[3].notes);
            window = after(song, &[]);
            window.show_clip_actions();
            window.open_selection();
            if name == "source-menu" {
                window.show_sources();
            }
        }
        "phrase" | "follow" => window = phrase(name == "follow"),
        "latency" => window.show_latency(true),
        "buffer" => {
            window = after(
                jam(),
                &[(4_800, Command::Buffer(studio::Buffer::Frames128))],
            );
            window.show_latency(true);
        }
        "outputs" | "outputs-crowd" | "outputs-missing" => window = outputs::still(name),
        name if name.starts_with("takes") => window = takes::still(name),
        name if name.starts_with("lost") => window = lost::still(name),
        name if name.starts_with("passes") => window = passes::still(name),
        "one-problem" | "three-problems" => window = problems::still(name),
        "edit" => window.edit(),
        "project" => window.show_project(),
        "new" => window.act(Command::New),
        "first-clip" | "first-notes" | "first-play" | "first-arrangement" | "first-manual"
        | "first-manual-notes" | "first-note" => {
            window = first::still(name);
        }
        "devices" => window.show_devices(1),
        "controls" => window.show_controls(1, 0),
        "faders" | "fader-choices" | "fader-lanes" | "automation" | "held" | "held-lanes" => {
            window = faders::faders(name);
        }
        "controls-kick" => window.show_controls(0, 0),
        "controls-drive" => window.show_controls(1, 1),
        "routing" => window = routed(false),
        "routes" => window = routed(true),
        "plugins" => window = plugged(),
        "library" => window = library::open(),
        "choosing" => window = choosing(),
        "mapping" => map(&mut window),
        "signal" => window = signal(),
        "recording" => window = recording(false),
        "recorded" => window = recording(true),
        "inactive" | "inactive-arranged" => window = inactive(name == "inactive-arranged"),
        "inputs" => window = inputs(),
        "monitor" | "monitor-arranged" | "monitor-crowd" | "monitor-delay" | "buffer-crowd" => {
            window = monitoring(name);
        }
        _ => {}
    }
    window
}

/// Drums and a bass in a group, and a return that both give something to.
fn routed(editing: bool) -> Window {
    let mut song = jam();
    let send = |track, volume| Edit::Send {
        track,
        to: 3,
        volume: Some(volume),
        before_volume: false,
    };
    let echo = studio::KNOWN.iter().find(|known| known.kind == "echo");
    let change = Chain::Add {
        at: 0,
        device: echo.expect("there is one").device(),
        control: None,
    };
    for edit in [
        Edit::Group(vec![0, 1]),
        Edit::AddReturn,
        send(1, -24.0),
        send(2, -9.5),
        Edit::Chain { track: 3, change },
    ] {
        song.apply(&edit);
    }
    let launch = Command::Perform(Gesture::LaunchScene(0));
    let mut window = after(song, &[(0, launch), (100_000, Command::Dismiss)]);
    if editing {
        window.edit();
    }
    window
}

/// Plugins on a track: one that runs, one that starts, and one that has stopped.
fn plugged() -> Window {
    let plugins = [
        ("Pro-Q 4", false),
        ("Silver Room", false),
        ("Tape", false),
        ("Voice", true),
    ];
    let rack = Understudies::of(&plugins, &[("Old Reverb.clap", "it crashed")]);
    rack.set(Format::Clap, "Silver Room", &Condition::Starting);
    rack.set(
        Format::Clap,
        "Tape",
        &Condition::Stopped("it crashed".into()),
    );
    let room = Rehearsal::default();
    let studio = Studio::new(jam(), Box::new(room)).with(Box::new(rack));
    let plugins = studio.plugins();
    let effects = plugins.iter().filter(|plugin| !plugin.is_instrument);
    let effects: Vec<_> = effects.map(Listed::device).collect();
    let mut window = Window::new(studio);
    for device in effects {
        let (at, control) = (usize::MAX, None);
        let change = Chain::Add {
            at,
            device,
            control,
        };
        window.act(Command::Edit(Edit::Chain { track: 0, change }));
    }
    window.show_devices(0);
    window
}

/// The list of effects, with plugins that are there in one format or in both.
fn choosing() -> Window {
    let one = |format, name: &str, vendor: &str| Listed {
        format,
        id: format!("{name}, {vendor}"),
        name: name.into(),
        vendor: vendor.into(),
        is_instrument: false,
    };
    let listed = vec![
        one(Format::Vst3, "Pro-Q 4", "FabFilter"),
        one(Format::Clap, "Pro-Q 4", "FabFilter"),
        one(Format::Vst3, "Abbey Road Chambers Stereo", "Waves"),
        one(Format::Clap, "Silver Room", "Tests"),
        one(Format::Vst3, "Raum", "Native Instruments"),
    ];
    let given_up = vec![GivenUp {
        name: "Old Reverb.vst3".into(),
        why: "it crashed".into(),
    }];
    let rack = Understudies::having(listed, given_up);
    let room = Rehearsal::default();
    let studio = Studio::new(jam(), Box::new(room)).with(Box::new(rack));
    let mut window = Window::new(studio);
    window.show_devices(1);
    window.show_choices("");
    window
}

fn map(window: &mut Window) {
    let pads = window.studio.controller();
    window.map(true);
    let pressed = [
        (Does::PlayOrStop, 35),
        (Does::LaunchScene(0), 36),
        (Does::LaunchScene(1), 37),
        (Does::LaunchSlot { track: 1, row: 1 }, 40),
        (Does::StopTrack(1), 41),
        (Does::Turn(0), 42),
        (Does::Volume(Some(0)), 43),
        (Does::Mute(Some(0)), 44),
        (Does::Pan(Some(1)), 45),
    ];
    for (does, key) in pressed {
        window.act(Command::Learn(Some(does)));
        pads.say(Midi::NoteOn {
            channel: 0,
            key,
            velocity: Velocity::from_7_bits(100),
        });
        window.look();
    }
    window.act(Command::Learn(Some(Does::LaunchScene(2))));
}

fn main() {
    let name = std::env::args().skip_while(|arg| arg != "--still").nth(1);
    let name = name.unwrap_or_default();
    if name.starts_with("directions") {
        return directions::run(&name);
    }
    if name == "first-review" {
        return first::review();
    }
    app(move || playing(&name).unwrap_or_else(|| stopped(&name))).run();
}
