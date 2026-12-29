//! Songs whose tempo and time signature change, on every engine.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use engine::{
    Frame, Inputs, Now, Outputs, Outside, Piece, Processor, Remote, Schedule, ScheduleError, Start,
    Told, compile, split,
};
use timing::{
    AcceptedPlan, Curve, Graph, Latency, Loop, Meter, MeterChange, MeterMap, NodeId, Nudge,
    Occurrence, ProjectFrame, Pulse, Quarters, RenderFrame, Route, TempoMap, TempoPoint,
};

use crate::{
    compiling::ROOMY,
    support::{BUFFERS, Devices, Dice, Lag, beat, blocks, every, node, random_graph, steady},
};

pub(crate) fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

pub(crate) fn point(at: Quarters, speed: i64, curve: Curve) -> TempoPoint {
    let speed = q(speed, 1);
    TempoPoint { at, speed, curve }
}

fn meters(changes: &[(u32, u8, u8)]) -> MeterMap {
    let change = |&(bar, beats, unit): &_| MeterChange {
        bar,
        meter: Meter::new(beats, unit).expect("a real meter"),
    };
    MeterMap::new(changes.iter().map(change).collect()).expect("valid in these tests")
}

fn start(pulse: Pulse, looping: Option<Loop>) -> Start {
    Start {
        first: RenderFrame::new(0),
        pre_roll: 0,
        from: Quarters::ZERO,
        looping,
        pulse,
    }
}

/// What a device was told on one frame: its place in the song, how fast that goes,
/// and the time signature.
type Said = (usize, i64, Option<Quarters>, Quarters, Meter);

/// Says all of it on every frame it renders.
struct Where {
    node: usize,
    said: Arc<Mutex<Vec<Said>>>,
}

impl Processor for Where {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, _: &mut Outputs<'_>) {
        let mut said = self.said.lock().expect("nobody panics");
        for frame in 0..now.block.len() {
            let at = now.block.offset(frame).expect("inside the block");
            let speed = now.tempo.speed_at(ProjectFrame::new(frame.into()));
            said.push((
                self.node,
                now.block.start().get() + i64::from(frame),
                now.position_at(at),
                speed.expect("a piece knows its own frames"),
                now.meter(),
            ));
        }
    }
}

/// A point every so many hundredths of a beat, which is every 240 frames at 120.
fn song(dice: &mut Dice, known: &[TempoPoint]) -> Vec<TempoPoint> {
    let mut points = known.to_vec();
    let mut at = known.last().map_or(Quarters::ZERO, |last| last.at);
    for _ in 0..12 {
        if !points.is_empty() {
            at = at
                .plus(q(i64::from(1 + dice.below(3)), 100))
                .expect("small");
        }
        let curve = [Curve::Hold, Curve::Ramp][dice.below(2) as usize];
        points.push(point(at, i64::from(60 + dice.below(900)), curve));
    }
    points
}

/// All devices are told once, and each comes to it in its own time.
#[test]
fn every_device_follows_tempos_that_change_while_it_plays() {
    let bars = meters(&[(0, 1, 32), (3, 3, 32), (5, 2, 16)]);
    let (mut told, mut changed) = (0, 0);
    for seed in 1..=60 {
        let mut dice = Dice(seed);
        let mut graph = random_graph(&mut dice);
        for node in &mut graph.nodes {
            node.nudge = Nudge::new(i32::try_from(dice.below(600)).unwrap() - 300);
        }
        let plan = compile(&graph).unwrap();
        let first = song(&mut dice, &[]);
        let map = |points: &[TempoPoint]| TempoMap::new(48_000, points.to_vec()).unwrap();
        let looping = Loop::new(q(3, 100), q(i64::from(12 + dice.below(20)), 100));
        let looping = looping.filter(|_| dice.below(3) > 0);
        let mut route = Route::new(map(&first), looping).unwrap();
        // Three times, a few frames after it is told, the song goes on differently.
        let mut turns = vec![];
        let mut now = first.clone();
        for n in 1..=3 {
            let from = Occurrence::new(1_000 * n + 400 + i64::from(dice.below(200)));
            let place = route.place(route.quarters_at(from).unwrap()).unwrap();
            let known = now.iter().take_while(|point| point.at <= place).count();
            let holds = now[known - 1].curve == Curve::Hold;
            let next = song(&mut dice, &now[..known]);
            let next = if holds { next } else { now.clone() };
            // What is asked for is what the route can do as well.
            if route.change_tempo(from, map(&next)).is_ok() {
                changed += u32::from(next != now);
                now = next;
            }
            turns.push((from, route.tempo().clone()));
        }
        let said = Arc::<Mutex<Vec<_>>>::default();
        let devices = || -> Devices {
            let device = |node| {
                let said = Arc::clone(&said);
                Box::new(Where { node, said }) as Box<dyn Processor>
            };
            (0..graph.nodes.len()).map(device).collect()
        };
        let pulse = |tempo| Pulse {
            tempo,
            meters: bars.clone(),
        };
        let begins = start(pulse(map(&first)), looping);
        for engine in every(&graph, devices, &begins, BUFFERS) {
            let mut engine = engine.unwrap();
            for (from, tempo) in &turns {
                engine.change_pulse(*from, &pulse(tempo.clone())).unwrap();
                for size in blocks(1_000, || 1 + dice.below(400)) {
                    engine.render(size).unwrap();
                }
            }
            for (node, frame, position, speed, meter) in said.lock().unwrap().drain(..) {
                let (planned, nudge) = (&plan.nodes[node], graph.nodes[node].nudge);
                let played = RenderFrame::new(frame).occurrence(planned.input_latency);
                let played = played.unwrap().in_song(nudge).unwrap();
                if played.get() < 0 {
                    // It waits for the start at the speed that that will have.
                    assert_eq!((position, speed), (None, first[0].speed));
                    continue;
                }
                let place = route.place(route.quarters_at(played).unwrap()).unwrap();
                assert_eq!(position, Some(place), "seed {seed}, node {node}, {frame}");
                assert_eq!(route.speed_at(played), Ok(speed));
                assert_eq!(bars.meter_at(place), Ok(meter));
                told += 1;
            }
        }
    }
    assert!(told > 1_000_000 && changed > 40, "{told}, {changed}");
}

#[test]
fn a_tempo_that_changes_what_has_been_played_is_refused() {
    let graph = Graph {
        nodes: vec![node(&[], &[100]), node(&[(0, 0, 0)], &[])],
    };
    let devices = || -> Devices { vec![Box::new(Lag::new(&[100])), Box::new(Lag::new(&[]))] };
    // The tempo changes at frame 240, and a ramp goes on from 480 to 720.
    let song = |last| {
        let points = vec![
            point(q(0, 1), 120, Curve::Hold),
            point(beat(120, 240), 240, Curve::Hold),
            point(beat(120, 720), 240, Curve::Ramp),
            point(beat(120, 1_200), last, Curve::Hold),
        ];
        Pulse::from(TempoMap::new(48_000, points).unwrap())
    };
    let at = Occurrence::new;
    for engine in every(&graph, devices, &start(song(240), None), BUFFERS) {
        let mut engine = engine.unwrap();
        engine.render(300).unwrap();
        let mut change = |from, pulse: &Pulse| engine.change_pulse(at(from), pulse);
        let late = Err(ScheduleError::TooLate);
        assert_eq!(change(299, &song(480)), late, "somebody has been there");
        assert_eq!(change(300, &steady(120)), late, "it goes at 240 by then");
        assert_eq!(change(500, &song(480)), late, "the ramp is on its way");
        assert_eq!(change(300, &song(480)), Ok(()));
        // Nothing that was refused has left anything behind.
        engine.render(900).unwrap();
    }
}

/// Keeps every piece that it is asked for.
#[derive(Debug, Default)]
struct Diary(Mutex<Vec<(usize, Piece)>>);

impl Remote for Diary {
    fn latency(&self) -> Latency {
        Latency::ZERO
    }

    fn ask(&self, piece: &Piece, heard: &[Frame], _: &[Told]) -> Option<u32> {
        let mut asked = self.0.lock().expect("nobody panics");
        asked.push((heard.len(), *piece));
        Some(0)
    }

    fn answer(&self, _: u32, _: &mut [Frame], _: Duration) -> bool {
        true
    }
}

/// Where the song of the next test is after some seconds, worked out by hand: the
/// beat, the time from its first beat, the speed, and what that gains in a second.
///
/// Four beats take 2 seconds, and ten more 4 of them while it goes from 120 to 180.
/// Another three take one second. Then it is back at beat 2, which was at 1 second.
fn by_hand(played: f64) -> [f64; 4] {
    let time = if played < 7.0 { played } else { played - 6.0 };
    let into = time - 2.0;
    if time < 2.0 {
        [2.0 * time, time, 120.0, 0.0]
    } else if time < 6.0 {
        let beat = (into * into).mul_add(0.125, 2.0_f64.mul_add(into, 4.0));
        [beat, time, 15.0_f64.mul_add(into, 120.0), 15.0]
    } else {
        [3.0_f64.mul_add(time - 6.0, 14.0), time, 180.0, 0.0]
    }
}

#[test]
fn a_remote_device_is_told_how_fast_it_goes_and_where_the_bars_are() {
    const RATE: u32 = 8_000;
    let graph = Graph {
        nodes: vec![
            node(&[], &[0]),
            node(&[(0, 0, 0)], &[0]),
            node(&[(1, 0, 0)], &[]),
        ],
    };
    let plan = AcceptedPlan::check(graph.clone(), compile(&graph).unwrap(), ROOMY).unwrap();
    let diary = Arc::<Diary>::default();
    let outside = Arc::new(Outside::new(diary.clone(), 4_096));
    let (ask, answer, turn) = outside.split(0);
    let devices: Devices = vec![Box::new(ask), Box::new(answer), Box::new(Lag::new(&[]))];
    let points = vec![
        point(q(0, 1), 120, Curve::Hold),
        point(q(4, 1), 120, Curve::Ramp),
        point(q(14, 1), 180, Curve::Hold),
    ];
    let pulse = Pulse {
        tempo: TempoMap::new(RATE, points).unwrap(),
        meters: meters(&[(0, 4, 4), (2, 7, 8)]),
    };
    let start = start(pulse, Loop::new(q(2, 1), q(17, 1)));
    let (mut controls, mut sound) = split(plan, devices, &start, BUFFERS, NodeId::new(2)).unwrap();
    turn.begin();
    sound.play(&mut vec![[0.0; 2]; 10 * RATE as usize]);
    let [common, sevens] = [(4, 4), (7, 8)].map(|(n, unit)| Meter::new(n, unit).unwrap());
    let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-6, "{a} for {b}");
    let (mut frame, mut cuts, mut before) = (0, vec![], common);
    for (frames, piece) in diary.0.lock().unwrap().iter() {
        let place = piece.place.unwrap();
        let [beat, time, speed, gains] = by_hand(f64::from(frame) / f64::from(RATE));
        near(place.beat, beat);
        near(place.seconds, time);
        near(piece.speed, speed);
        near(piece.speed_change * f64::from(RATE), gains);
        let (bars, bar, meter) = if beat < 8.0 {
            let bars = (beat / 4.0).floor();
            (bars, bars * 4.0, common)
        } else {
            let bars = ((beat - 8.0) / 3.5).floor();
            (bars + 2.0, bars.mul_add(3.5, 8.0), sevens)
        };
        assert_eq!(piece.meter, meter, "at beat {beat}");
        near(f64::from(place.bars), bars);
        near(place.bar, bar);
        // It is asked again right where the time signature changes.
        if std::mem::replace(&mut before, meter) != meter {
            assert!(!(8.0..14.0).contains(&beat) || beat < 8.001, "{beat}");
        }
        cuts.push(frame);
        frame += u32::try_from(*frames).unwrap();
    }
    for second in [2, 6, 7, 8] {
        assert!(cuts.contains(&(second * RATE)), "{second} in {cuts:?}");
    }

    // Once it has stopped, it goes on as fast as on its last frame, and is nowhere.
    controls.stop();
    sound.play(&mut [[0.0; 2]; 10]);
    let (_, last) = *diary.0.lock().unwrap().last().unwrap();
    // That was a frame less than 2 seconds into the ramp, for the second time.
    near(
        last.speed,
        15.0_f64.mul_add(2.0 - 1.0 / f64::from(RATE), 120.0),
    );
    assert_eq!((last.place, last.meter), (None, sevens));
    assert_eq!(last.speed_change.to_bits(), 0.0_f64.to_bits());
}
