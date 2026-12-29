use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use engine::{
    Controls, Engine, Frame, Inputs, Live, Now, Outputs, Outside, Payload, Piece, Place, Processor,
    Remote, Renderer, Schedule, Sound, Start, Told, Turn, What, compile, split,
};
use timing::{
    AcceptedPlan, Graph, Latency, Loop, NodeId, Occurrence, ProjectFrame, Quarters, RenderFrame,
    Tempo,
};
use touch::{Tuning, Velocity};

use crate::{
    compiling::ROOMY,
    support::{BUFFERS, Devices, Echo, Lag, beat, node, steady},
};

mod editor;
mod ports;
mod recovery;

/// Adds how many frames it has worked on so far to what it hears, so that it can
/// be told if anything was skipped or done twice.
#[derive(Debug, Default)]
struct Counter(Mutex<Counted>);

#[derive(Debug, Default)]
struct Counted {
    frames: u16,
    next: u32,
    ready: HashMap<u32, Vec<Frame>>,
    asked: Vec<(usize, Piece, Vec<Told>)>,
    heard: Vec<f32>,
    /// It hasn't finished what came before, so it takes nothing this time.
    refuse_once: bool,
    /// It never answers.
    is_gone: bool,
}

impl Remote for Counter {
    fn latency(&self) -> Latency {
        Latency::ZERO
    }

    fn ask(&self, piece: &Piece, heard: &[Frame], told: &[Told]) -> Option<u32> {
        let mut now = self.0.lock().expect("nobody panics");
        if std::mem::take(&mut now.refuse_once) {
            return None;
        }
        now.asked.push((heard.len(), *piece, told.to_vec()));
        now.heard.extend(heard.iter().map(|frame| frame[0]));
        let count = |frame: &Frame| {
            now.frames += 1;
            [frame[0] + f32::from(now.frames), frame[1]]
        };
        let said = heard.iter().map(count).collect();
        let ticket = now.next;
        now.next += 1;
        now.ready.insert(ticket, said);
        Some(ticket)
    }

    fn answer(&self, ticket: u32, out: &mut [Frame], _: Duration) -> bool {
        let mut now = self.0.lock().expect("nobody panics");
        let said = now.ready.remove(&ticket).expect("it was asked for");
        if now.is_gone {
            return false;
        }
        out.copy_from_slice(&said);
        true
    }
}

const TEMPO: u32 = 120;

/// A source that clicks, a remote device, and the speakers.
fn graph() -> Graph {
    Graph {
        nodes: vec![
            node(&[], &[0]),
            node(&[(0, 0, 0)], &[0]),
            node(&[(1, 0, 0)], &[0]),
            node(&[(2, 0, 0)], &[]),
        ],
    }
}

const REMOTE: NodeId = NodeId::new(1);
const SPEAKERS: NodeId = NodeId::new(3);

fn start(first: i64, looping: Option<Loop>) -> Start {
    Start {
        first: RenderFrame::new(first),
        pre_roll: 0,
        from: Quarters::ZERO,
        looping,
        pulse: steady(TEMPO),
    }
}

fn plan() -> AcceptedPlan {
    let plan = compile(&graph()).expect("a valid graph");
    AcceptedPlan::check(graph(), plan, ROOMY).expect("a valid plan")
}

fn devices(outside: &Arc<Outside>) -> (Devices, Turn) {
    let (ask, answer, turn) = outside.split(0);
    let devices: Devices = vec![
        Box::new(Lag::new(&[0])),
        Box::new(ask),
        Box::new(answer),
        Box::new(Echo),
    ];
    (devices, turn)
}

fn engine(outside: &Arc<Outside>, start: &Start) -> (Controls, Sound, Turn) {
    let (devices, turn) = devices(outside);
    let (controls, sound) = split(plan(), devices, start, BUFFERS, SPEAKERS).expect("it fits");
    (controls, sound, turn)
}

fn play(sound: &mut Sound, frames: usize) -> Vec<f32> {
    let mut out = vec![[0.0; 2]; frames];
    for block in out.chunks_mut(100) {
        sound.play(block);
    }
    out.into_iter().map(|frame| frame[0]).collect()
}

/// The numbers after one up to and with another.
fn counted(after: u16, to: u16) -> Vec<f32> {
    (after + 1..=to).map(f32::from).collect()
}

#[test]
fn whoever_is_heard_asks_and_the_others_read_what_was_said() {
    let counter = Arc::<Counter>::default();
    let outside = Arc::new(Outside::new(counter.clone(), 4_096));
    let (_controls, mut old, turn) = engine(&outside, &start(0, None));
    turn.begin();
    turn.hurry(100, Instant::now());
    assert_eq!(play(&mut old, 1_000), counted(0, 1_000));

    // Another one starts further back, and catches up without asking.
    let (_other, mut new, next) = engine(&outside, &start(400, None));
    assert_eq!(play(&mut new, 600), counted(400, 1_000));
    let mut ahead = play(&mut new, 100);
    assert_eq!(ahead, [0.0; 100], "nobody knows that yet");
    assert_eq!(counter.0.lock().unwrap().asked.len(), 10);

    // It takes over, and the old one still plays along for a while.
    assert_eq!(play(&mut old, 100), counted(1_000, 1_100));
    next.take();
    ahead = play(&mut new, 200);
    assert_eq!(ahead, counted(1_100, 1_300));
    assert_eq!(play(&mut old, 200), counted(1_100, 1_300));
    let log = counter.0.lock().unwrap();
    let steady: Vec<_> = log.asked.iter().map(|(_, piece, _)| piece.steady).collect();
    let hundreds: Vec<u64> = (0..13).map(|n| 100 * n).collect();
    assert_eq!(steady, hundreds, "the device never noticed");
    let starts = log.asked.iter().filter(|(_, piece, _)| piece.starts_over);
    assert_eq!(starts.count(), 1);
}

#[test]
fn one_that_takes_over_in_the_middle_of_a_block_asks_for_the_rest() {
    let counter = Arc::<Counter>::default();
    let outside = Arc::new(Outside::new(counter.clone(), 4_096));
    let (mut controls, mut old, turn) = engine(&outside, &start(0, None));
    let on = Payload::on(1);
    controls.schedule(REMOTE, Occurrence::new(100), on).unwrap();
    turn.begin();
    play(&mut old, 130);
    let (mut controls, mut new, next) = engine(&outside, &start(60, None));
    for (frame, key) in [(100, 1), (130, 2), (150, 3)] {
        let on = Payload::on(key);
        controls
            .schedule(REMOTE, Occurrence::new(frame), on)
            .unwrap();
    }
    next.take();
    assert_eq!(play(&mut new, 100), counted(60, 160));
    let log = counter.0.lock().unwrap();
    let (frames, _, told) = log.asked.last().unwrap();
    assert_eq!(*frames, 30);
    let note = |at, key| Told {
        at,
        what: What::on(key),
    };
    assert_eq!(
        told,
        &[note(0, 2), note(20, 3)],
        "the first was told before"
    );
}

/// Says the same thing for ever.
struct Steady(f32);

impl Processor for Steady {
    fn process(&mut self, _: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        outputs.audio(0).fill([self.0; 2]);
    }
}

/// An engine whose remote device hears this all the time.
fn hearing(outside: &Arc<Outside>, value: f32) -> (Controls, Sound, Turn) {
    let (mut devices, turn) = devices(outside);
    devices[0] = Box::new(Steady(value));
    let start = start(0, None);
    let (controls, sound) = split(plan(), devices, &start, BUFFERS, SPEAKERS).expect("it fits");
    (controls, sound, turn)
}

#[test]
fn what_a_device_hears_never_jumps_when_another_engine_takes_over() {
    let heard = |then: f32| {
        let counter = Arc::<Counter>::default();
        let outside = Arc::new(Outside::new(counter.clone(), 4_096));
        let (_controls, mut old, turn) = hearing(&outside, 0.5);
        turn.begin();
        play(&mut old, 130);
        let (_others, mut new, next) = hearing(&outside, then);
        play(&mut new, 100);
        next.take();
        play(&mut new, 400);
        let mut log = counter.0.lock().unwrap();
        std::mem::take(&mut log.heard)
    };
    assert_eq!(heard(0.5), [0.5; 500], "not a bit of it changes");

    let slid = heard(-0.5);
    assert_eq!(slid[..130], [0.5; 130]);
    let steps = slid.windows(2).map(|pair| pair[0] - pair[1]);
    assert!(steps.into_iter().all(|step| (0.0..0.004).contains(&step)));
    assert_eq!(slid[386..], [-0.5; 114]);
}

#[test]
fn keys_are_as_the_engine_that_takes_over_knows_them() {
    let counter = Arc::<Counter>::default();
    let outside = Arc::new(Outside::new(counter.clone(), 4_096));
    let on = |key| Payload::on(key);
    let (mut controls, mut old, turn) = engine(&outside, &start(0, None));
    turn.begin();
    for (frame, key) in [(10, 1), (20, 2)] {
        let frame = Occurrence::new(frame);
        controls.schedule(REMOTE, frame, on(key)).unwrap();
    }
    play(&mut old, 130);
    // The song was edited in between, so this one was never told of the first
    // and has one that the other had not.
    let (mut controls, mut new, next) = engine(&outside, &start(0, None));
    for (frame, key) in [(20, 2), (40, 100), (140, 3)] {
        let frame = Occurrence::new(frame);
        controls.schedule(REMOTE, frame, on(key)).unwrap();
    }
    play(&mut new, 100);
    next.take();
    play(&mut new, 100);
    let log = counter.0.lock().unwrap();
    let told = |at, what| Told { at, what };
    let expected = [
        told(0, What::off(1)),
        told(0, What::on(100)),
        told(10, What::on(3)),
    ];
    assert_eq!(log.asked.last().unwrap().2, expected);
}

/// However hard or far off its pitch a key is, the device is told of it as it was
/// played, also if that was in another engine and a while ago.
#[test]
fn a_key_that_is_put_right_is_played_as_it_was() {
    let counter = Arc::<Counter>::default();
    let outside = Arc::new(Outside::new(counter.clone(), 4_096));
    let how = |velocity, tuning| (Velocity::new(velocity), Tuning::new(tuning));
    let play_on = |controls: &mut Controls, frame, key, (velocity, tuning)| {
        let on = Payload::NoteOn {
            key,
            velocity,
            tuning,
        };
        let frame = Occurrence::new(frame);
        controls.schedule(REMOTE, frame, on).unwrap();
    };
    let off = |velocity| Payload::NoteOff {
        key: 1,
        velocity: Velocity::new(velocity),
    };
    let (mut controls, mut old, turn) = engine(&outside, &start(0, None));
    turn.begin();
    play_on(&mut controls, 10, 1, how(1, -3));
    controls
        .schedule(REMOTE, Occurrence::new(20), off(9))
        .unwrap();
    play(&mut old, 100);

    let (mut controls, mut new, next) = engine(&outside, &start(0, None));
    play_on(&mut controls, 10, 1, how(1, -3));
    controls
        .schedule(REMOTE, Occurrence::new(20), off(9))
        .unwrap();
    // It was pressed twice, and the second time counts.
    play_on(&mut controls, 30, 127, how(65_535, i32::MIN));
    play_on(&mut controls, 40, 127, how(500, i32::MAX));
    play(&mut new, 100);
    next.take();
    play_on(&mut controls, 130, 0, how(7, 1));
    play(&mut new, 100);

    let log = counter.0.lock().unwrap();
    let on = |at, key, (velocity, tuning)| Told {
        at,
        what: What::NoteOn {
            key,
            velocity,
            tuning,
        },
    };
    let let_go = What::NoteOff {
        key: 1,
        velocity: Velocity::new(9),
    };
    let let_go = Told {
        at: 20,
        what: let_go,
    };
    assert_eq!(log.asked[0].2, [on(10, 1, how(1, -3)), let_go]);
    let expected = [on(0, 127, how(500, i32::MAX)), on(30, 0, how(7, 1))];
    assert_eq!(log.asked[1].2, expected);
}

#[test]
fn a_device_that_starts_over_has_no_keys_down() {
    let counter = Arc::<Counter>::default();
    let outside = Arc::new(Outside::new(counter.clone(), 4_096));
    let (mut controls, mut sound, turn) = engine(&outside, &start(0, None));
    turn.begin();
    let on = Payload::on(7);
    controls.schedule(REMOTE, Occurrence::new(10), on).unwrap();
    play(&mut sound, 100);
    let (_controls, mut sound, turn) = engine(&outside, &start(0, None));
    turn.begin();
    play(&mut sound, 100);
    let log = counter.0.lock().unwrap();
    assert_eq!(log.asked[1].2, [], "it forgot them by itself");
    assert_eq!(log.asked[1].1.steady, 0);
}

#[test]
fn only_so_much_is_remembered_and_the_rest_is_silent() {
    let outside = Arc::new(Outside::new(Arc::<Counter>::default(), 256));
    let (_controls, mut old, turn) = engine(&outside, &start(100, None));
    turn.begin();
    assert_eq!(play(&mut old, 500), counted(0, 500));
    let (_other, mut new, _) = engine(&outside, &start(300, None));
    let heard = play(&mut new, 300);
    assert_eq!(heard[..44], [0.0; 44]);
    assert_eq!(heard[44..], counted(244, 500));

    // Starting over leaves nothing of it, and is told to the device.
    turn.begin();
    let (_third, mut third, _) = engine(&outside, &start(300, None));
    assert_eq!(play(&mut third, 300), [0.0; 300]);
}

#[test]
fn what_was_skipped_is_silent_for_everyone() {
    let outside = Arc::new(Outside::new(Arc::<Counter>::default(), 4_096));
    let (_controls, mut old, turn) = engine(&outside, &start(0, None));
    turn.begin();
    play(&mut old, 100);
    let (_other, mut late, next) = engine(&outside, &start(150, None));
    next.take();
    assert_eq!(play(&mut late, 100), counted(100, 200));
    let (_third, mut third, _) = engine(&outside, &start(0, None));
    let heard = play(&mut third, 250);
    let expected = [counted(0, 100), vec![0.0; 50], counted(100, 200)].concat();
    assert_eq!(heard, expected);
}

#[test]
fn a_device_that_refused_a_block_gets_the_missing_release_and_setting_once() {
    let counter = Arc::<Counter>::default();
    let outside = Arc::new(Outside::new(counter.clone(), 4_096));
    let (mut controls, mut sound, turn) = engine(&outside, &start(0, None));
    turn.begin();
    turn.hurry(100, Instant::now());
    let change = Payload::Set {
        setting: 2,
        value: 0.75,
    };
    for (at, what) in [(5, Payload::on(60)), (120, Payload::off(60)), (150, change)] {
        controls
            .schedule(REMOTE, Occurrence::new(at), what)
            .unwrap();
    }
    play(&mut sound, 100);
    counter.0.lock().unwrap().refuse_once = true;
    assert_eq!(play(&mut sound, 100), [0.0; 100]);
    play(&mut sound, 200);
    let log = counter.0.lock().unwrap();
    assert_eq!(log.asked.len(), 3);
    let change = What::Set {
        setting: 2,
        value: 0.75,
    };
    let expected = [change, What::off(60)].map(|what| Told { at: 0, what });
    assert_eq!(log.asked[1].2, expected);
    assert_eq!(log.asked[1].1.steady, 200);
    assert_eq!(log.asked[2].2, []);
}

#[test]
fn starting_over_waits_for_the_first_block_that_was_accepted() {
    let counter = Arc::<Counter>::default();
    let outside = Arc::new(Outside::new(counter.clone(), 4_096));
    let (mut controls, mut sound, turn) = engine(&outside, &start(0, None));
    turn.begin();
    turn.hurry(100, Instant::now());
    controls
        .schedule(REMOTE, Occurrence::new(5), Payload::on(60))
        .unwrap();
    counter.0.lock().unwrap().refuse_once = true;
    play(&mut sound, 300);
    let log = counter.0.lock().unwrap();
    assert_eq!(log.asked.len(), 2);
    assert!(log.asked[0].1.starts_over);
    assert_eq!(log.asked[0].1.steady, 0);
    assert_eq!(
        log.asked[0].2,
        [Told {
            at: 0,
            what: What::on(60)
        }]
    );
    assert!(!log.asked[1].1.starts_over);
    assert_eq!(log.asked[1].1.steady, 100);
    assert_eq!(log.asked[1].2, []);
}

#[test]
fn a_device_that_does_not_answer_is_silent_or_stops_the_render() {
    let gone = || {
        let counter = Counter::default();
        counter.0.lock().unwrap().is_gone = true;
        Arc::new(Outside::new(Arc::new(counter), 4_096))
    };
    let outside = gone();
    let (controls, mut sound, turn) = engine(&outside, &start(0, None));
    turn.begin();
    turn.hurry(100, Instant::now());
    assert_eq!(play(&mut sound, 200), [0.0; 200]);
    assert_eq!(controls.health(), engine::Health::default());

    // Nobody waits for a render, so there is no excuse.
    let render = |live: bool| {
        let (devices, turn) = devices(&gone());
        turn.begin();
        let mut engine: Box<dyn Engine> = if live {
            Box::new(Live::new(plan(), devices, &start(0, None), BUFFERS).unwrap())
        } else {
            Box::new(Renderer::new(plan(), devices, &start(0, None), BUFFERS).unwrap())
        };
        engine.render(100)
    };
    let node = NodeId::new(2);
    let stopped = Err(engine::RenderError::NotANumber { node });
    assert_eq!([true, false].map(render), [stopped; 2]);
}

#[test]
fn a_device_is_told_where_the_song_is_also_when_it_jumps() {
    let counter = Arc::<Counter>::default();
    let outside = Arc::new(Outside::new(counter.clone(), 4_096));
    // Frames 24 to 84 repeat. That is a thousandth of a beat to four.
    let looping = Loop::new(beat(TEMPO, 24), beat(TEMPO, 84));
    let (_controls, mut sound, turn) = engine(&outside, &start(0, looping));
    turn.begin();
    assert_eq!(
        play(&mut sound, 200),
        counted(0, 200),
        "in one go for the device"
    );
    let log = counter.0.lock().unwrap();
    let pieces: Vec<_> = log
        .asked
        .iter()
        .map(|(frames, piece, _)| (*frames, piece.place.unwrap().beat))
        .collect();
    let frame = |frame: f64| frame / 24_000.0;
    let expected = [
        (84, 0.0),
        (16, frame(24.0)),
        (44, frame(40.0)),
        (56, frame(24.0)),
    ];
    assert_eq!(pieces, expected);
    let speeds = log.asked.iter().map(|(_, piece, _)| piece.speed.to_bits());
    assert!(speeds.into_iter().all(|speed| speed == 120.0_f64.to_bits()));

    let counter = Arc::<Counter>::default();
    let outside = Arc::new(Outside::new(counter.clone(), 4_096));
    // Beat 9 and a half is in the third bar.
    let tempo = Tempo::new(48_000, TEMPO, 1).unwrap();
    let half = tempo.frame_at(Quarters::new(19, 2).unwrap()).unwrap();
    assert_eq!(half, ProjectFrame::new(228_000));
    let (_controls, mut sound, turn) = engine(&outside, &start(half.get(), None));
    turn.begin();
    play(&mut sound, 1);
    let place = Place {
        beat: 9.5,
        bar: 8.0,
        bars: 2,
        seconds: 4.75,
    };
    assert_eq!(counter.0.lock().unwrap().asked[0].1.place, Some(place));
}

/// Says when it is asked and when it is waited for.
#[derive(Debug)]
struct Diary(&'static str, Arc<Mutex<Vec<String>>>);

impl Remote for Diary {
    fn latency(&self) -> Latency {
        Latency::ZERO
    }

    fn ask(&self, _: &Piece, _: &[Frame], _: &[Told]) -> Option<u32> {
        let mut diary = self.1.lock().expect("nobody panics");
        diary.push(format!("ask {}", self.0));
        Some(0)
    }

    fn answer(&self, _: u32, _: &mut [Frame], _: Duration) -> bool {
        let mut diary = self.1.lock().expect("nobody panics");
        diary.push(format!("wait for {}", self.0));
        true
    }
}

/// Three tracks with three remote devices each, one after another. Each has to
/// wait for the one before it, and for nobody else.
#[test]
fn chains_of_remote_devices_move_on_together() {
    let (mut nodes, mut devices) = (vec![], Devices::new());
    let diary = Arc::<Mutex<Vec<String>>>::default();
    let names = [["a1", "a2", "a3"], ["b1", "b2", "b3"], ["c1", "c2", "c3"]];
    let mut ends = vec![];
    for chain in names {
        for (place, name) in chain.into_iter().enumerate() {
            let before = u32::try_from(nodes.len()).unwrap();
            let hears = (before.wrapping_sub(1), 0, 0);
            let hears = if place == 0 { vec![] } else { vec![hears] };
            nodes.push(node(&hears, &[0]));
            nodes.push(node(&[(before, 0, 0)], &[0]));
            let outside = Outside::new(Arc::new(Diary(name, Arc::clone(&diary))), 64);
            let (ask, answer, turn) = Arc::new(outside).split(0);
            turn.begin();
            devices.push(Box::new(ask));
            devices.push(Box::new(answer));
        }
        ends.push((u32::try_from(nodes.len()).unwrap() - 1, 0, 0));
    }
    nodes.push(node(&ends, &[]));
    devices.push(Box::new(Lag::new(&[])));
    let graph = Graph { nodes };
    let plan = AcceptedPlan::check(graph.clone(), compile(&graph).unwrap(), ROOMY).unwrap();
    let mut live = Live::new(plan, devices, &start(1_000, None), BUFFERS).unwrap();
    live.render(64).unwrap();

    let diary = diary.lock().unwrap();
    let place = |line: String| diary.iter().position(|other| *other == line).unwrap();
    let last = |line: &str, step: usize| {
        let lines = names.map(|chain| place(format!("{line} {}", chain[step - 1])));
        lines.into_iter().max().unwrap()
    };
    let first = |line: &str, step: usize| {
        let lines = names.map(|chain| place(format!("{line} {}", chain[step - 1])));
        lines.into_iter().min().unwrap()
    };
    assert!(last("ask", 1) < first("wait for", 1), "{diary:?}");
    assert!(last("ask", 2) < first("wait for", 2), "{diary:?}");
    assert!(last("ask", 3) < first("wait for", 3), "{diary:?}");
}

/// Two tracks. One has a device in front of its remote one, and a second remote
/// one that hears the first.
#[test]
fn everything_that_can_be_asked_is_asked_before_anything_is_waited_for() {
    let graph = Graph {
        nodes: vec![
            // One track: a remote device right away.
            node(&[], &[0]),
            node(&[(0, 0, 0)], &[0]),
            node(&[(1, 0, 0)], &[0]),
            // The other: two devices, and two remote ones in a row.
            node(&[], &[0]),
            node(&[(3, 0, 5)], &[7]),
            node(&[(4, 0, 0)], &[0]),
            node(&[(5, 0, 0)], &[0]),
            node(&[(6, 0, 0)], &[0]),
            node(&[(7, 0, 0)], &[0]),
            node(&[(2, 0, 0), (8, 0, 0)], &[]),
        ],
    };
    let diary = Arc::<Mutex<Vec<String>>>::default();
    let remote = |name| {
        let outside = Outside::new(Arc::new(Diary(name, Arc::clone(&diary))), 64);
        let (ask, answer, turn) = Arc::new(outside).split(0);
        turn.begin();
        (Box::new(ask), Box::new(answer))
    };
    let [(ask_a, wait_a), (ask_b, wait_b), (ask_c, wait_c)] = ["a", "b", "c"].map(remote);
    let lag = || Box::new(Lag::new(&[0]));
    let devices: Devices = vec![
        lag(),
        ask_a,
        wait_a,
        lag(),
        Box::new(Lag::new(&[7])),
        ask_b,
        wait_b,
        ask_c,
        wait_c,
        Box::new(Echo),
    ];
    let plan = AcceptedPlan::check(graph.clone(), compile(&graph).unwrap(), ROOMY).unwrap();
    // Late enough that all of it is in one piece.
    let mut live = Live::new(plan, devices, &start(1_000, None), BUFFERS).unwrap();
    live.render(64).unwrap();
    let order = [
        "ask a",
        "ask b",
        "wait for a",
        "wait for b",
        "ask c",
        "wait for c",
    ];
    assert_eq!(*diary.lock().unwrap(), order);
}

/// Even a caller with unusually large buffers must not get a partial block
/// that omits the release. Both engines stop before asking the device.
#[test]
fn a_remote_request_that_cannot_fit_is_an_error_in_both_engines() {
    for live in [false, true] {
        let counter = Arc::<Counter>::default();
        let outside = Arc::new(Outside::new(counter.clone(), 240_000));
        let (devices, turn) = devices(&outside);
        turn.begin();
        let buffers = engine::Buffers {
            events: 4_097,
            ..BUFFERS
        };
        let start = start(0, None);
        let mut engine: Box<dyn Engine> = if live {
            Box::new(Live::new(plan(), devices, &start, buffers).unwrap())
        } else {
            Box::new(Renderer::new(plan(), devices, &start, buffers).unwrap())
        };
        for _ in 0..4_096 {
            engine
                .schedule(REMOTE, Occurrence::new(0), Payload::on(60))
                .unwrap();
        }
        engine
            .schedule(REMOTE, Occurrence::new(1), Payload::off(60))
            .unwrap();
        assert_eq!(
            engine.render(1_024),
            Err(engine::RenderError::EventsFull { node: REMOTE })
        );
        assert_eq!(counter.0.lock().unwrap().asked, []);
    }
}
