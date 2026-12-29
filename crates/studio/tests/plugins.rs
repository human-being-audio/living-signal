//! Plugins on the tracks of a song, with a rack that runs pretend ones.

mod common;
#[path = "common/plugin_ports.rs"]
mod ports;
#[path = "common/plugin_state.rs"]
mod state;

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use common::jam;
use engine::{Piece, Told};
use headless::{Frame, Outside, Remote};
use project::{Chain, Device, Edit, Format, Memory, Project, What};
use studio::{
    Command, Condition, GivenUp, Heard, Listed, Midi, Press, Rack, Rehearsal, Studio, Understudies,
    Wanted,
};
use timing::Latency;

/// Turns everything down by half, some frames later.
#[derive(Debug, Default)]
struct Half {
    latency: Mutex<u32>,
    starts: Mutex<usize>,
    held: Mutex<VecDeque<Frame>>,
    said: Mutex<HashMap<u32, Vec<Frame>>>,
}

impl Remote for Half {
    fn latency(&self) -> Latency {
        Latency::new(*lock(&self.latency))
    }

    fn ask(&self, piece: &Piece, heard: &[Frame], _: &[Told]) -> Option<u32> {
        let mut held = lock(&self.held);
        if piece.starts_over {
            held.clear();
            *lock(&self.starts) += 1;
        }
        let late = (*lock(&self.latency) as usize).max(held.len());
        held.resize(late, [0.0; 2]);
        held.extend(heard);
        let said = held.drain(..heard.len());
        let said = said.map(|frame| frame.map(|side| side / 2.0)).collect();
        let ticket = u32::try_from(piece.steady).ok()?;
        lock(&self.said).insert(ticket, said);
        Some(ticket)
    }

    fn answer(&self, ticket: u32, out: &mut [Frame], _: Duration) -> bool {
        let said = lock(&self.said).remove(&ticket);
        out.copy_from_slice(&said.expect("it was asked for"));
        true
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A rack that does what a test tells it to.
#[derive(Clone, Default)]
struct Pretend(Arc<Mutex<Inside>>);

#[derive(Default)]
struct Inside {
    wanted: Vec<Wanted>,
    running: HashMap<u64, (Arc<Half>, Arc<Outside>)>,
    stopped: HashMap<u64, String>,
    news: Vec<Heard>,
    /// What each says when it is asked.
    remembers: HashMap<u64, Memory>,
    silent: Vec<u64>,
    asked: Vec<Duration>,
    rates: Vec<u32>,
    shown: Vec<(u64, String)>,
    offline: Option<Pretend>,
}

impl Pretend {
    fn inside(&self) -> MutexGuard<'_, Inside> {
        lock(&self.0)
    }

    /// The numbers of what the song wants.
    fn wanted(&self) -> Vec<u64> {
        self.inside()
            .wanted
            .iter()
            .map(|wanted| wanted.number)
            .collect()
    }

    fn start(&self, number: u64, latency: u32) {
        let half = Arc::new(Half {
            latency: Mutex::new(latency),
            ..Half::default()
        });
        let outside = Arc::new(Outside::new(Arc::clone(&half) as _, 1 << 16));
        let mut inside = self.inside();
        inside.running.insert(number, (half, outside));
        inside.stopped.remove(&number);
        inside.news.push(Heard::Changed(number));
    }

    fn stop(&self, number: u64, why: &str) {
        let mut inside = self.inside();
        inside.running.remove(&number);
        inside.stopped.insert(number, why.into());
        inside.news.push(Heard::Stopped(number, why.into()));
    }

    fn say(&self, news: Heard) {
        self.inside().news.push(news);
    }
}

impl Rack for Pretend {
    fn plugins(&self) -> Arc<[Listed]> {
        Arc::default()
    }

    fn given_up(&self) -> Vec<GivenUp> {
        vec![]
    }

    fn look_again(&mut self) {}

    fn is_looking(&self) -> bool {
        false
    }

    fn run(&mut self, wanted: Vec<Wanted>) {
        let mut inside = self.inside();
        let is_wanted = |number: &u64| wanted.iter().any(|one| one.number == *number);
        inside.running.retain(|number, _| is_wanted(number));
        inside.rates.extend(wanted.iter().map(|wanted| wanted.rate));
        inside.wanted = wanted;
    }

    fn find(&self, number: u64) -> Option<Arc<Outside>> {
        let inside = self.inside();
        inside
            .running
            .get(&number)
            .map(|(_, outside)| Arc::clone(outside))
    }

    fn condition(&self, number: u64) -> Condition {
        let inside = self.inside();
        if let Some(why) = inside.stopped.get(&number) {
            Condition::Stopped(why.clone())
        } else if inside.running.contains_key(&number) {
            Condition::Running
        } else {
            Condition::Starting
        }
    }

    fn start_again(&mut self, number: u64) {
        self.start(number, 0);
    }

    fn has_editor(&self, _: u64) -> bool {
        true
    }

    fn show(&mut self, number: u64, title: &str) {
        self.inside().shown.push((number, title.to_owned()));
    }

    fn is_showing(&self) -> bool {
        !self.inside().shown.is_empty()
    }

    fn missed(&self, _: u64) -> u32 {
        0
    }

    fn news(&mut self) -> Vec<Heard> {
        std::mem::take(&mut self.inside().news)
    }

    fn recall(&mut self, longest: Duration) -> (Vec<(u64, Memory)>, Vec<u64>) {
        let mut inside = self.inside();
        inside.asked.push(longest);
        let said = inside.remembers.iter();
        let said = said.map(|(&number, memory)| (number, memory.clone()));
        (said.collect(), inside.silent.clone())
    }

    fn offline(&self) -> Box<dyn Rack + Send> {
        Box::new(self.inside().offline.clone().unwrap_or_default())
    }
}

/// The bass alone, so that a plugin on it can be told by how loud it is.
fn bass() -> Project {
    let mut song = jam();
    song.tracks[0].placements.clear();
    // Quiet enough that the master leaves its peaks alone.
    song.tracks[1].mix.volume = -20.0;
    song.tracks[1]
        .devices
        .retain(|device| device.kind == "bass");
    song.controls.clear();
    song
}

fn half() -> Device {
    Device::plugin(Format::Clap, "test.half", "Half", false)
}

fn add(device: Device) -> Command {
    Command::Edit(Edit::Chain {
        track: 1,
        change: Chain::Add {
            at: 9,
            device,
            control: None,
        },
    })
}

fn studio(song: Project) -> (Studio, Rehearsal, Pretend) {
    let (room, rack) = (Rehearsal::default(), Pretend::default());
    let studio = Studio::new(song, Box::new(room.clone())).with(Box::new(rack.clone()));
    (studio, room, rack)
}

/// Let time pass, and see what became of it.
fn wait(studio: &mut Studio, room: &Rehearsal, frames: usize) {
    for _ in 0..frames / 480 {
        room.wait(480);
        studio.look();
    }
}

/// The loudest sample of the next second.
fn peak(studio: &mut Studio, room: &Rehearsal) -> f32 {
    let _before = room.heard();
    wait(studio, room, 96_000);
    let heard = room.heard();
    heard
        .iter()
        .flatten()
        .fold(0.0, |peak, side| peak.max(side.abs()))
}

/// Close enough to tell all of it from half. Notes that go on peak a little
/// differently every time.
fn near(one: f32, other: f32) -> bool {
    (one - other).abs() < other * 0.15
}

#[test]
fn a_plugin_is_heard_once_it_runs_and_not_before() {
    let (mut studio, room, rack) = studio(bass());
    studio.act(Command::Play);
    let dry = peak(&mut studio, &room);
    studio.act(add(half()));
    let numbers = rack.wanted();
    assert_eq!(numbers.len(), 1);
    assert_eq!(studio.condition(1, 1), Some(Condition::Starting));
    assert_eq!(studio.names()[1][1].0, "Half");
    assert!(near(peak(&mut studio, &room), dry), "the sound goes on");

    rack.start(numbers[0], 1_000);
    wait(&mut studio, &room, 48_000);
    let wet = peak(&mut studio, &room);
    assert!(near(wet * 2.0, dry), "{wet} instead of half of {dry}");
    assert_eq!(studio.condition(1, 1), Some(Condition::Running));
    assert_eq!(studio.names()[1][1].1, Latency::new(1_000));
    assert_eq!(studio.condition(1, 0), None, "that is no plugin");
    assert_eq!(studio.problem(), None);
}

#[test]
fn a_song_plays_on_without_a_plugin_that_stops() {
    let mut song = bass();
    song.tracks[1].devices.push(half());
    let (mut studio, room, rack) = studio(song);
    let number = rack.wanted()[0];
    rack.start(number, 0);
    studio.act(Command::Play);
    let wet = peak(&mut studio, &room);
    rack.stop(number, "it crashed");
    wait(&mut studio, &room, 48_000);
    assert_eq!(studio.problem(), Some("Half stopped: it crashed"));
    let dry = peak(&mut studio, &room);
    assert!(near(wet * 2.0, dry), "{wet} instead of half of {dry}");
    studio.act(Command::StartAgain {
        track: 1,
        device: 1,
    });
    wait(&mut studio, &room, 48_000);
    assert!(near(peak(&mut studio, &room), wet));
}

/// The same bass, held by hand while the song is stopped.
fn held(rack: &Pretend, studio: &mut Studio, room: &Rehearsal) -> u64 {
    let number = rack.wanted()[0];
    rack.start(number, 0);
    wait(studio, room, 48_000);
    studio.act(Command::PlayOn(Some(1)));
    studio.controller().say(Midi::NoteOn {
        channel: 0,
        key: 29,
        velocity: touch::Velocity::from_7_bits(100),
    });
    wait(studio, room, 48_000);
    number
}

#[test]
fn a_plugin_that_stops_at_rest_is_treated_as_one_that_stops_while_it_plays() {
    let mut song = bass();
    song.tracks[1].devices.push(half());
    let (mut studio, room, rack) = studio(song);
    let number = held(&rack, &mut studio, &room);
    let wet = peak(&mut studio, &room);
    assert!(wet > 0.01);
    rack.stop(number, "it crashed");
    wait(&mut studio, &room, 48_000);
    assert_eq!(studio.problem(), Some("Half stopped: it crashed"));
    let dry = peak(&mut studio, &room);
    assert!(near(wet * 2.0, dry), "{wet} instead of half of {dry}");
    studio.act(Command::StartAgain {
        track: 1,
        device: 1,
    });
    wait(&mut studio, &room, 48_000);
    assert!(near(peak(&mut studio, &room), wet));
    assert!(!studio.is_playing());
}

/// It has meters and curves to draw, and perhaps keys of its own to press.
#[test]
fn a_plugin_that_somebody_looks_at_gets_sound_while_the_song_is_stopped() {
    let mut song = bass();
    song.tracks[1].devices.push(half());
    let (mut studio, room, rack) = studio(song);
    let number = rack.wanted()[0];
    rack.start(number, 0);
    wait(&mut studio, &room, 480_000);
    assert!(!studio.is_sounding(), "it sleeps");
    let show = Command::ShowPlugin {
        track: 1,
        device: 1,
    };
    studio.act(show);
    wait(&mut studio, &room, 480_000);
    assert!(studio.is_sounding());
    // The song starts from the window that has the focus, as ever.
    let space = Press {
        text: " ".into(),
        command: false,
        shift: false,
    };
    rack.say(Heard::Pressed(space.clone()));
    studio.look();
    assert_eq!(studio.take_presses(), [space]);
    rack.inside().shown.clear();
    wait(&mut studio, &room, 480_000);
    assert!(!studio.is_sounding(), "it is closed again");
}

/// Its own time goes on, and it starts over with every run and never in between.
#[test]
fn a_plugin_starts_over_with_a_run_and_not_with_a_stop() {
    let mut song = bass();
    song.tracks[1].devices.push(half());
    let (mut studio, room, rack) = studio(song);
    let number = held(&rack, &mut studio, &room);
    let starts = || {
        let inside = rack.inside();
        *lock(&inside.running[&number].0.starts)
    };
    let before = starts();
    for run in 1..=3 {
        studio.act(Command::Play);
        wait(&mut studio, &room, 48_000);
        assert_eq!(starts(), before + run);
        studio.act(Command::Stop);
        wait(&mut studio, &room, 48_000);
        studio.act(add(half()));
        wait(&mut studio, &room, 48_000);
        studio.act(Command::Undo);
        wait(&mut studio, &room, 48_000);
        assert_eq!(starts(), before + run);
    }
}

#[test]
fn a_plugin_that_delays_its_sound_differently_is_made_up_for() {
    let mut song = bass();
    song.tracks[1].devices.push(half());
    let (mut studio, room, rack) = studio(song);
    let number = rack.wanted()[0];
    rack.start(number, 0);
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    let before = studio.latency();
    *lock(&rack.inside().running[&number].0.latency) = 300;
    rack.say(Heard::Changed(number));
    wait(&mut studio, &room, 48_000);
    assert_eq!(studio.latency().get(), before.get() + 300);
}

#[test]
fn a_plugin_comes_back_as_it_was_when_its_deletion_is_undone() {
    let (mut studio, _room, rack) = studio(bass());
    studio.act(add(half()));
    let numbers = rack.wanted();
    let memory = Memory::of(b"turned");
    rack.say(Heard::Remembers(numbers[0], memory.clone()));
    studio.look();
    let remove = |device| Edit::Chain {
        track: 1,
        change: Chain::Remove(device),
    };
    studio.act(Command::Edit(remove(1)));
    assert_eq!(rack.wanted(), [0; 0]);
    studio.act(Command::Undo);
    assert_eq!(rack.wanted(), numbers);
    assert_eq!(rack.inside().wanted[0].memory, Some(memory));
    // A new one of the same kind is another one.
    studio.act(add(half()));
    let both = rack.wanted();
    assert_eq!((both.len(), both[0]), (2, numbers[0]));
    assert_ne!(both[1], numbers[0]);
    assert_eq!(rack.inside().wanted[1].memory, None);
}

#[test]
fn a_plugin_is_shown_under_the_name_of_its_track_and_leaves_keys_to_the_song() {
    let (mut studio, _room, rack) = studio(bass());
    studio.act(add(half()));
    let number = rack.wanted()[0];
    let show = |device| Command::ShowPlugin { track: 1, device };
    studio.act(show(0));
    assert!(!studio.is_showing(), "that is no plugin");
    studio.act(show(1));
    assert_eq!(rack.inside().shown, [(number, "Bass, Half".into())]);
    let space = Press {
        text: " ".into(),
        command: false,
        shift: false,
    };
    rack.say(Heard::Pressed(space.clone()));
    studio.look();
    assert_eq!(studio.take_presses(), [space]);
    assert_eq!(studio.take_presses(), []);
}

/// A plugin of this name, with an ID that every format has.
fn listed(format: Format, name: &str) -> Listed {
    Listed {
        format,
        id: "one for all".into(),
        name: name.into(),
        vendor: "Tests".into(),
        is_instrument: false,
    }
}

#[test]
fn a_rack_is_asked_for_a_plugin_in_the_format_that_was_chosen() {
    let (mut studio, _room, rack) = studio(bass());
    for format in [Format::Vst3, Format::Clap] {
        studio.act(add(listed(format, "Silk").device()));
    }
    let inside = rack.inside();
    let wanted = inside.wanted.iter();
    let wanted: Vec<_> = wanted.map(|one| (one.format, one.id.as_str())).collect();
    let expected = [(Format::Vst3, "one for all"), (Format::Clap, "one for all")];
    assert_eq!(wanted, expected);
}

#[test]
fn the_same_plugin_in_two_formats_is_two_plugins() {
    let both = [Format::Vst3, Format::Clap].map(|format| listed(format, "Silk"));
    let rack = Understudies::having(both.to_vec(), vec![]);
    let room = Rehearsal::default();
    let mut studio = Studio::new(bass(), Box::new(room)).with(Box::new(rack.clone()));
    for one in &both {
        studio.act(add(one.device()));
    }
    let stopped = Condition::Stopped("it crashed".into());
    rack.set(Format::Vst3, "Silk", &stopped);
    rack.miss(Format::Clap, "Silk", 3);
    assert_eq!(studio.condition(1, 1), Some(stopped));
    assert_eq!(studio.condition(1, 2), Some(Condition::Running));
    let numbers = studio.project().plugins().into_iter();
    let missed: Vec<_> = numbers.map(|one| rack.missed(one.number)).collect();
    assert_eq!(missed, [0, 3]);
    studio.act(Command::StartAgain {
        track: 1,
        device: 1,
    });
    assert_eq!(studio.condition(1, 1), Some(Condition::Running));
}

#[test]
fn plugins_are_sorted_by_name_and_then_by_format() {
    let mut all = [
        listed(Format::Vst3, "tape"),
        listed(Format::Vst3, "Silk"),
        listed(Format::Clap, "Tape"),
        listed(Format::Clap, "Silk"),
        listed(Format::Vst3, "Echo"),
    ];
    Listed::sort(&mut all);
    let sorted = all.each_ref().map(|one| (one.name.as_str(), one.format));
    let expected = [
        ("Echo", Format::Vst3),
        ("Silk", Format::Clap),
        ("Silk", Format::Vst3),
        ("Tape", Format::Clap),
        ("tape", Format::Vst3),
    ];
    assert_eq!(sorted, expected);
}

/// Undoing a note is no reason to turn anyone's knobs.
#[test]
fn undoing_something_else_leaves_a_plugin_alone() {
    let (mut studio, _room, rack) = studio(bass());
    studio.act(add(half()));
    let number = rack.wanted()[0];
    let track = studio.project().tracks[1].id;
    studio.act(Command::Edit(Edit::set(track, What::MUTED, true)));
    let memory = Memory::of(b"turned");
    rack.say(Heard::Remembers(number, memory.clone()));
    studio.look();
    assert_eq!(studio.undo_name(), Some("Mute"), "it is no step");
    studio.act(Command::Undo);
    // The plugins are only asked for again when the devices change.
    studio.act(add(half()));
    assert_eq!(rack.wanted().len(), 2);
    assert_eq!(rack.inside().wanted[0].memory, Some(memory));
}

/// `WebAssembly` has no files to try this on.
#[cfg(not(target_family = "wasm"))]
mod on_disk;
