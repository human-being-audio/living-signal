//! A song that has stopped, or never started, and can still be played by hand.

use std::{
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU32, Ordering::Relaxed},
    },
    time::Duration,
};

use engine::{Inputs, Now, Outputs, Piece, Processor, Told};
use headless::{
    Frame, Moment, Outside, Player, Remote, Rig, Session, Setup, Stage, Which, build, build_with,
};
use model::{NoteEvent, Placement, Song, Step};
use project::{Address, Clip, Device, Id, Note, Project, Track, What};
use serde_json::{Value, json};
use timing::{Latency, ProjectFrame, Quarters};

const RATE: u32 = 48_000;
const CALLBACK: usize = 480;

const LIVE: Setup = Setup {
    ahead: 2_400,
    from: Quarters::ZERO,
    looping: None,
    warm_up: Some(480_000),
    engine: Which::Live,
};

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn device(kind: &str, settings: &Value) -> Device {
    Device::new(kind, settings.as_object().cloned().unwrap_or_default())
}

fn late(frames: u32) -> Device {
    device("lookahead", &json!({ "frames": frames }))
}

fn echo(beats: &str) -> Device {
    device("echo", &json!({ "beats": beats }))
}

/// The same tracks in every version of the song.
static TRACKS: LazyLock<[Id; 2]> = LazyLock::new(|| [Id::new(), Id::new()]);

/// 174 BPM: a kick with an echo, and a bass with long notes that is 128 ms late.
fn project(nudges: [i64; 2]) -> Project {
    let clip = |length, notes: &[(i64, i64, u8)]| Clip {
        length: q(length, 1),
        notes: notes
            .iter()
            .map(|&(at, length, key)| Note {
                at: q(at, 4),
                length: q(length, 4),
                key,
                ..Note::default()
            })
            .collect(),
        ..Clip::default()
    };
    let plain = |kind| device(kind, &json!({}));
    let track = |clip: u32, nudge_microseconds, devices| Track {
        id: TRACKS[clip as usize],
        placements: vec![project::Placement {
            clip,
            at: q(0, 1),
            length: q(64, 1),
            offset: q(0, 1),
            ..project::Placement::default()
        }],
        nudge_microseconds,
        devices,
        ..Track::default()
    };
    let first = vec![plain("kick"), echo("3/4")];
    let second = vec![plain("bass"), plain("drive"), late(6_144), echo("1/2")];
    Project {
        speed: q(174, 1),
        clips: vec![
            clip(4, &[(0, 1, 36), (3, 2, 40), (10, 1, 36)]),
            clip(8, &[(0, 6, 29), (6, 8, 32), (16, 14, 27)]),
        ]
        .into(),
        tracks: vec![track(0, nudges[0], first), track(1, nudges[1], second)].into(),
        ..Project::default()
    }
}

fn rig(project: &Project) -> Rig {
    build(project, RATE).expect("it can be played").rig
}

fn song(project: &Project) -> Song {
    project.song(RATE).expect("a valid song")
}

/// Let some time pass, a callback at a time.
fn go_on(player: &mut Player, stage: &mut Stage, callbacks: usize) -> Vec<Frame> {
    let mut heard = vec![[0.0; 2]; callbacks * CALLBACK];
    for block in heard.chunks_mut(CALLBACK) {
        player.keep_up().expect("nothing goes wrong");
        stage.play(block);
    }
    assert_eq!(player.health(), engine::Health::default());
    heard
}

fn is_loud(frame: Frame) -> bool {
    frame.iter().any(|&side| side != 0.0)
}

fn loudest(heard: &[Frame]) -> f32 {
    let sides = heard.iter().flatten();
    sides.fold(0.0, |loudest, side| loudest.max(side.abs()))
}

/// The first frame that isn't the same to the last bit.
fn differs(heard: &[Frame], expected: &[Frame]) -> Option<usize> {
    let bits = |frame: &Frame| frame.map(f32::to_bits);
    let mut pairs = heard.iter().zip(expected);
    pairs.position(|(heard, expected)| bits(heard) != bits(expected))
}

/// The same song, if somebody had written it to end on this frame, played by the
/// other engine. All notes end there, and everything rings out.
fn ended(project: &Project, on: i64, frames: usize) -> Vec<Frame> {
    let whole = song(project);
    let end = whole.tempo().quarters_at(ProjectFrame::new(on));
    let cut = |track: usize| {
        let placed = whole.track(track).iter();
        let placed = placed.map(|placed| Placement {
            length: placed.length.min(end),
            ..*placed
        });
        placed.collect::<Vec<_>>()
    };
    let tracks = (0..whole.track_count()).map(cut).collect();
    let song = Song::new(whole.tempo(), whole.clips().to_vec(), tracks).expect("it ends");
    let ids = (0..whole.track_count()).map(|track| whole.track_id(track));
    let song = song.with_track_ids(ids.collect());
    let setup = Setup {
        engine: Which::Reference,
        ..Setup::default()
    };
    let mut session = Session::new(song, rig(project), setup).expect("it fits");
    let end = i64::try_from(frames).expect("small");
    while session.next().get() < end {
        session.render(1_000).expect("nothing goes wrong");
    }
    session.heard()[..frames].to_vec()
}

/// Notes are handed over long before they are needed. None that would have come
/// after the stop is heard, and every tail is.
#[test]
fn a_song_that_stops_sounds_as_if_it_had_been_written_to_end_there() {
    for (nudges, callbacks) in [
        ([0, 0], 1),
        ([0, 0], 37),
        ([0, 0], 100),
        ([0, -10_000], 100),
        ([-7_000, 12_000], 163),
    ] {
        let project = project(nudges);
        let (mut player, mut stage) = Player::live(song(&project), rig(&project), LIVE).unwrap();
        let mut heard = go_on(&mut player, &mut stage, callbacks);
        assert!(!player.is_at_rest());
        assert!(!player.stop(), "nothing was changing");
        assert!(player.is_at_rest());
        heard.extend(go_on(&mut player, &mut stage, 400));
        let stops = i64::try_from(callbacks * CALLBACK).unwrap();
        let expected = ended(&project, stops, heard.len());
        assert!(loudest(&expected[expected.len() / 4..]) > 0.0, "a tail");
        assert_eq!(differs(&heard, &expected), None, "{nudges:?}, {callbacks}");
    }
}

#[test]
fn nothing_is_heard_until_somebody_plays() {
    let project = project([0, -10_000]);
    let live = Player::at_rest(&song(&project), rig(&project), LIVE);
    let (mut player, mut stage) = live.unwrap();
    assert!(player.is_at_rest());
    let heard = go_on(&mut player, &mut stage, 500);
    assert!(!heard.iter().any(|&frame| is_loud(frame)));
    let on = NoteEvent::on(40);
    player.press(1, on, None).unwrap();
    assert!(loudest(&go_on(&mut player, &mut stage, 40)) > 0.05);
    // A key that is held keeps sounding.
    assert!(loudest(&go_on(&mut player, &mut stage, 400)[96_000..]) > 0.05);
    let off = NoteEvent::off(40);
    player.press(1, off, None).unwrap();
    let after = go_on(&mut player, &mut stage, 1_500);
    assert!(
        !after[after.len() - 48_000..]
            .iter()
            .any(|&frame| is_loud(frame))
    );
}

/// When a key is pressed, counted by the sound card, and when it is heard.
struct Keys {
    /// How many frames the sound card has asked for.
    asked: i64,
    /// The first loud frame since a key was pressed.
    sounded: Option<i64>,
}

impl Keys {
    /// One callback goes by. A key can go down some frames into it, and that is
    /// dealt with before the next.
    fn go_by(&mut self, (player, stage): &mut (Player, Stage), pressed: Option<i64>) {
        player.keep_up().expect("nothing goes wrong");
        let mut block = [[0.0; 2]; CALLBACK];
        let first = stage.arrive(CALLBACK);
        stage.play(&mut block);
        // The last of an echo is still there when it wakes, at −120 dB.
        let loud = block.iter().position(|frame| frame[0].abs() > 1e-4);
        let loud = loud.map(|at| self.asked + i64::try_from(at).expect("small"));
        self.sounded = self.sounded.or(loud);
        if let Some(into) = pressed {
            let moment = Moment {
                sound: first + into,
                margin: 480 + 96,
            };
            let kick = NoteEvent::on(36);
            player.press(0, kick, Some(moment)).expect("there is room");
            self.sounded = None;
        }
        self.asked += 480;
    }

    /// How many frames later a key is heard that goes down some frames into the
    /// callback after these.
    fn heard_after(&mut self, live: &mut (Player, Stage), callbacks: usize, into: i64) -> i64 {
        for _ in 0..callbacks {
            self.go_by(live, None);
        }
        let pressed = self.asked + into;
        self.go_by(live, Some(into));
        while self.sounded.is_none() {
            self.go_by(live, None);
            assert!(self.asked < pressed + 48_000, "it is never heard");
        }
        self.sounded.expect("it was heard") - pressed
    }
}

/// Before the song, during it, after it, and once everything has fallen asleep.
#[test]
fn a_key_is_heard_after_the_same_time_whatever_the_song_does() {
    let project = project([0; 2]);
    let whole = song(&project);
    let silent = whole.at_rest(&[], whole.pulse().clone());
    let new = || Keys {
        asked: 0,
        sounded: None,
    };
    let mut rolling = Player::live(silent.clone(), rig(&project), LIVE).unwrap();
    // One buffer and 2 ms. The bass waits 6,176 frames, the kick none.
    assert_eq!(rolling.0.wait().get(), 6_176);
    let expected = 480 + 96;
    let mut keys = new();
    assert_eq!(keys.heard_after(&mut rolling, 20, 123), expected);

    let mut resting = Player::at_rest(&silent, rig(&project), LIVE).unwrap();
    let mut keys = new();
    for (callbacks, into) in [(3, 5), (900, 0), (900, 479), (1_300, 250)] {
        let after = keys.heard_after(&mut resting, callbacks, into);
        assert_eq!(after, expected, "{into} into a callback");
    }

    let mut stopped = Player::live(silent, rig(&project), LIVE).unwrap();
    let mut keys = new();
    for _ in 0..50 {
        keys.go_by(&mut stopped, None);
    }
    stopped.0.stop();
    for (callbacks, into) in [(1, 77), (900, 78), (2_000, 479)] {
        let after = keys.heard_after(&mut stopped, callbacks, into);
        assert_eq!(after, expected, "{into} into a callback");
    }
}

/// Counts how often it is asked for anything.
struct Counting(Arc<AtomicU32>, Box<dyn Processor>);

impl Processor for Counting {
    fn process(&mut self, now: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        self.0.fetch_add(1, Relaxed);
        self.1.process(now, inputs, outputs);
    }

    fn remembers(&self) -> Option<u32> {
        self.1.remembers()
    }
}

#[test]
fn an_engine_that_has_nothing_to_do_does_nothing() {
    let mut project = project([0; 2]);
    // Four seconds of silence between two repeats.
    project.speed = q(60, 1);
    project.tracks[0].devices[1] = echo("4");
    let calls = Arc::new(AtomicU32::new(0));
    let counted = || {
        let mut rig = rig(&project);
        let kick = rig.devices.remove(0);
        let kick = Box::new(Counting(Arc::clone(&calls), kick));
        rig.devices.insert(0, kick);
        rig
    };
    let (mut player, mut stage) = Player::at_rest(&song(&project), counted(), LIVE).unwrap();
    let asked = |player: &mut Player, stage: &mut Stage, seconds: usize| {
        calls.store(0, Relaxed);
        let heard = go_on(player, stage, seconds * 100);
        (calls.load(Relaxed), heard)
    };
    asked(&mut player, &mut stage, 10);
    assert!(player.is_asleep());
    let (count, heard) = asked(&mut player, &mut stage, 10);
    assert!(count == 0 && !heard.iter().any(|&frame| is_loud(frame)));

    // An echo is never cut in the middle, however long the gaps are.
    player.press(0, NoteEvent::on(36), None).unwrap();
    let mut repeats = 0;
    while !player.is_asleep() || repeats == 0 {
        let (count, heard) = asked(&mut player, &mut stage, 4);
        assert!(count > 0);
        repeats += u32::from(loudest(&heard) > 1e-6);
        assert!(repeats < 40, "it never falls asleep");
    }
    // Each is 0.45 times as loud as the one before: 0.6 × 0.45^16 is 1.7e-6.
    assert!((16..=19).contains(&repeats), "{repeats}");

    // Somebody is looking, so everything goes on.
    player.stay_awake(true);
    let (count, heard) = asked(&mut player, &mut stage, 3);
    assert!(count >= 300 && !player.is_asleep());
    assert!(!heard.iter().any(|&frame| is_loud(frame)) || loudest(&heard) < 1e-6);
    player.stay_awake(false);
    asked(&mut player, &mut stage, 10);
    assert!(player.is_asleep());

    // A change of the mix is taken in, and so are new devices.
    let mut mix = project.mixed();
    mix[0].1 = [0.5; 2];
    player.mix(&mix);
    let (count, _) = asked(&mut player, &mut stage, 1);
    assert!(count > 0);
    asked(&mut player, &mut stage, 20);
    assert!(player.is_asleep());
    // The key is still down, and its sound is long over. It isn't struck again.
    player.change(counted()).unwrap();
    let (count, heard) = asked(&mut player, &mut stage, 1);
    assert!(count > 0 && !heard.iter().any(|&frame| is_loud(frame)));
    assert!(!player.is_changing() && player.refused().is_none());
    let (_, heard) = asked(&mut player, &mut stage, 10);
    assert!(player.is_asleep() && !heard.iter().any(|&frame| is_loud(frame)));
}

/// The new devices play what the old ones did, so nobody hears anything.
#[test]
fn devices_change_under_a_key_that_is_held() {
    let mut other = project([0; 2]);
    other.tracks[1].devices[2] = late(1_000);
    let before = project([0; 2]);
    let live = Player::at_rest(&song(&before), rig(&before), LIVE);
    let (mut player, mut stage) = live.unwrap();
    let mut without = Player::at_rest(&song(&before), rig(&before), LIVE).unwrap();
    go_on(&mut player, &mut stage, 10);
    go_on(&mut without.0, &mut without.1, 10);
    for player in [&mut player, &mut without.0] {
        player.press(1, NoteEvent::on(40), None).unwrap();
    }
    let (mut heard, mut expected) = (vec![], vec![]);
    for round in 0..4 {
        let next = if round % 2 == 0 { &other } else { &before };
        player.change(rig(next)).unwrap();
        while player.is_changing() {
            heard.extend(go_on(&mut player, &mut stage, 5));
        }
        assert!(player.refused().is_none());
        heard.extend(go_on(&mut player, &mut stage, 50));
    }
    expected.extend(go_on(
        &mut without.0,
        &mut without.1,
        heard.len() / CALLBACK,
    ));
    assert!(loudest(&heard[heard.len() - 480..]) > 0.05);
    assert_eq!(differs(&heard, &expected), None);
    // It goes up in the engine that is there by now.
    for player in [&mut player, &mut without.0] {
        player.press(1, NoteEvent::off(40), None).unwrap();
    }
    let after = go_on(&mut player, &mut stage, 300);
    let expected = go_on(&mut without.0, &mut without.1, 300);
    assert_eq!(differs(&after, &expected), None);
}

/// New devices that were on their way in had already played past the stop.
#[test]
fn a_change_that_is_under_way_when_the_song_stops_is_given_up() {
    let before = project([0; 2]);
    let mut other = project([0; 2]);
    other.tracks[1].devices[2] = late(1_000);
    let (mut given_up, mut came_in) = (0, 0);
    for wait in 0..14 {
        let live = Player::live(song(&before), rig(&before), LIVE);
        let (mut player, mut stage) = live.unwrap();
        let mut heard = go_on(&mut player, &mut stage, 80);
        player.change(rig(&other)).unwrap();
        // However slow this computer is, it is ready to be offered.
        for _ in 0..1_000 {
            player.keep_up().unwrap();
        }
        heard.extend(go_on(&mut player, &mut stage, wait));
        let was_changing = player.is_changing();
        assert_eq!(player.stop(), was_changing);
        let stops = i64::try_from(heard.len()).unwrap();
        heard.extend(go_on(&mut player, &mut stage, 400));
        assert!(!player.is_changing());
        let expected = ended(&before, stops, heard.len());
        if player.changed_at().is_none() {
            given_up += 1;
            assert_eq!(differs(&heard, &expected), None, "after {wait} callbacks");
        } else {
            // Then both are as far as each other when it stops.
            came_in += 1;
            let until = usize::try_from(stops).unwrap();
            assert_eq!(differs(&heard[..until], &expected[..until]), None);
        }
    }
    assert!(given_up > 2 && came_in > 2, "{given_up} and {came_in}");
}

/// A gate has no beats to open on, and must not keep hands from being heard.
#[test]
fn a_gate_stays_open_while_there_are_no_beats() {
    let mut project = project([0; 2]);
    project.tracks[0].placements.clear();
    let gate = device("gate", &json!({}));
    project.tracks[1].devices.push(gate);
    let live = Player::at_rest(&song(&project), rig(&project), LIVE);
    let (mut player, mut stage) = live.unwrap();
    player.press(1, NoteEvent::on(40), None).unwrap();
    go_on(&mut player, &mut stage, 100);
    let quietest = |heard: &[Frame]| {
        let blocks = heard.chunks(2_400).map(loudest);
        blocks.fold(f32::MAX, f32::min)
    };
    assert!(quietest(&go_on(&mut player, &mut stage, 100)) > 0.05);
    // During a run it closes on every sixteenth, which is 4,138 frames.
    let live = Player::live(song(&project), rig(&project), LIVE);
    let (mut player, mut stage) = live.unwrap();
    go_on(&mut player, &mut stage, 50);
    let heard = go_on(&mut player, &mut stage, 100);
    let blocks = heard.chunks(480).map(loudest);
    assert!(blocks.fold(f32::MAX, f32::min) < 0.01);
    player.stop();
    player.press(1, NoteEvent::on(40), None).unwrap();
    go_on(&mut player, &mut stage, 100);
    assert!(quietest(&go_on(&mut player, &mut stage, 100)) > 0.05);
}

/// Oversampling is on when the song stops, and stays on.
#[test]
fn a_control_stays_where_it_was() {
    let mut project = project([0; 2]);
    project.controls = vec![project::Control {
        turns: Address::new(project.tracks[1].devices[1].id, What::OVERSAMPLING),
        ..project::Control::default()
    }];
    let step = Step::new(Quarters::ZERO, 1.0);
    let whole = song(&project).with_controls(vec![vec![step]]).unwrap();
    let (mut player, mut stage) = Player::live(whole.clone(), rig(&project), LIVE).unwrap();
    go_on(&mut player, &mut stage, 100);
    assert_eq!(player.control(0), Some(1.0));
    player.stop();
    go_on(&mut player, &mut stage, 100);
    assert_eq!(player.control(0), Some(1.0));
    // One that never rolled has it where the song would start.
    let (mut player, mut stage) = Player::at_rest(&whole, rig(&project), LIVE).unwrap();
    go_on(&mut player, &mut stage, 100);
    assert_eq!(player.control(0), Some(1.0));
}

/// Says what it hears, and remembers when it was asked and where the song was.
#[derive(Debug, Default)]
struct Diary(Mutex<Vec<(Piece, Vec<Frame>)>>);

impl Remote for Diary {
    fn latency(&self) -> Latency {
        Latency::ZERO
    }

    fn ask(&self, piece: &Piece, heard: &[Frame], _: &[Told]) -> Option<u32> {
        let mut diary = self.0.lock().expect("nobody panics");
        diary.push((*piece, heard.to_vec()));
        u32::try_from(diary.len() - 1).ok()
    }

    fn answer(&self, ticket: u32, out: &mut [Frame], _: Duration) -> bool {
        let diary = self.0.lock().expect("nobody panics");
        out.copy_from_slice(&diary[ticket as usize].1);
        true
    }
}

/// A plugin knows that the song is stopped, also from devices that are new. Its
/// own time goes on while everything sleeps, and it isn't asked for anything.
#[test]
fn a_plugin_hears_one_steady_stream_of_time_from_the_start_on() {
    let diary = Arc::new(Diary::default());
    let outside = Arc::new(Outside::new(Arc::clone(&diary) as _, 1 << 17));
    let rig = |after: u32| {
        let mut project = project([0; 2]);
        let plugin = device("plugin", &json!({}));
        project.tracks[1].devices = vec![device("bass", &json!({})), plugin, late(after)];
        let find = |_: usize, _: usize| Some(Arc::clone(&outside));
        let built = build_with(&project, RATE, &find);
        built.expect("it can be played").rig
    };
    let song = song(&project([0; 2]));
    let (mut player, mut stage) = Player::live(song, rig(0), LIVE).unwrap();
    let mut asked = 0;
    let mut wait = |player: &mut Player, callbacks: usize| {
        go_on(player, &mut stage, callbacks);
        asked += u64::try_from(callbacks * CALLBACK).unwrap();
        asked
    };
    let ask = |from: usize| -> Vec<Piece> {
        let diary = diary.0.lock().unwrap();
        diary[from..].iter().map(|(piece, _)| *piece).collect()
    };
    wait(&mut player, 50);
    player.stop();
    let rolled = ask(0).len();
    assert!(ask(0).iter().all(|piece| piece.place.is_some()));
    wait(&mut player, 2_000);
    assert!(player.is_asleep());
    let before = ask(0).len();
    let slept = wait(&mut player, 1_000);
    assert_eq!(ask(0).len(), before, "it was left alone");
    for after in [5_000, 0] {
        player.change(rig(after)).unwrap();
        wait(&mut player, 100);
        assert!(!player.is_changing() && player.refused().is_none());
    }
    // Whoever opens its window wakes it.
    player.stay_awake(true);
    wait(&mut player, 10);
    let pieces = ask(0);
    assert!(pieces[rolled..].iter().all(|piece| piece.place.is_none()));
    assert!(pieces.len() > before + 10);
    // It is where the sound card is, before it slept and after.
    assert_eq!(pieces[before].steady, slept);
    let last = pieces.last().unwrap().steady;
    assert_eq!(last, wait(&mut player, 0) - 480);
    assert_eq!(pieces.iter().filter(|piece| piece.starts_over).count(), 1);
}

#[test]
fn what_was_played_at_rest_is_forgotten_after_a_while() {
    let project = project([0; 2]);
    let live = Player::at_rest(&song(&project), rig(&project), LIVE);
    let (mut player, mut stage) = live.unwrap();
    let is_empty = |player: &Player| {
        let performance = player.performance();
        *performance == performance.clone().without_hands()
    };
    for _ in 0..100 {
        player.press(0, NoteEvent::on(36), None).unwrap();
        go_on(&mut player, &mut stage, 2);
        player.press(0, NoteEvent::off(36), None).unwrap();
        go_on(&mut player, &mut stage, 2);
    }
    assert!(!is_empty(&player), "new devices still need to know");
    // Something else goes on for longer than new devices are warmed up for.
    player.stay_awake(true);
    go_on(&mut player, &mut stage, 1_400);
    assert!(is_empty(&player));
}
