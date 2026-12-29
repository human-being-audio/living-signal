//! What it costs to ask a tempo map something, in nanoseconds.
//!
//! `cargo run --release -p timing --example lookups`

#![expect(clippy::print_stdout, reason = "printing is what this example is for")]

use std::{error::Error, hint::black_box, time::Instant};

use timing::{
    Curve, Lap, Loop, Meter, MeterChange, MeterMap, Occurrence, ProjectFrame, Quarters, Route,
    Tempo, TempoMap, TempoPoint,
};

const RATE: u32 = 48_000;
const ASKED: usize = 4_096;

/// Ask everything many times over, and say what the best round took for each.
fn time<T, A: Copy>(name: &str, asked: &[A], ask: impl Fn(A) -> T) {
    let mut best = f64::MAX;
    for _ in 0..60 {
        let began = Instant::now();
        for &one in asked {
            black_box(ask(black_box(one)));
        }
        best = best.min(began.elapsed().as_secs_f64());
    }
    let each = best * 1e9 / f64::from(u32::try_from(asked.len()).unwrap_or(u32::MAX));
    println!("{name:<56}{each:>8.1} ns");
}

/// Numbers that look random and are the same every time.
fn frames(end: i64) -> Vec<ProjectFrame> {
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let frame = (i128::from(state) * i128::from(end)) >> 64;
        ProjectFrame::new(i64::try_from(frame).unwrap_or(0))
    };
    (0..ASKED).map(|_| next()).collect()
}

fn beats(count: i64, over: u32) -> Option<Quarters> {
    Quarters::new(count, over)
}

/// Two bars a point, going up and down.
fn points(count: i64, curve: Curve) -> Option<Vec<TempoPoint>> {
    let point = |n: i64| {
        Some(TempoPoint {
            at: beats(n * 8, 1)?,
            speed: beats(90 + (n * 37) % 90, 1)?,
            curve,
        })
    };
    (0..count).map(point).collect()
}

/// The way that the song model asks, wherever the loop is by then.
fn around(name: &str, route: &Route, there: &[ProjectFrame]) {
    let played = there.iter().map(|at| Occurrence::new(at.get()));
    let played: Vec<_> = played.collect();
    time(
        &format!("route around {name}: the beat of a frame"),
        &played,
        |at| route.quarters_at(at),
    );
    let beats = played.iter().filter_map(|&at| route.quarters_at(at).ok());
    let beats: Vec<_> = beats.collect();
    time(
        &format!("route around {name}: the frame of a beat"),
        &beats,
        |at| route.frame_at(at),
    );
}

fn signatures(on: &[Quarters]) -> Result<(), Box<dyn Error>> {
    let change = |n: u32| {
        let meter = Meter::new([4, 7, 3][n as usize % 3], [4, 8][n as usize % 2])?;
        Some(MeterChange { bar: n * 4, meter })
    };
    let changes = (0..1_000).map(change).collect::<Option<_>>();
    let meters = MeterMap::new(changes.ok_or("real meters")?)?;
    time("1,000 time signatures: bar, beat and rest", on, |at| {
        meters.place_at(at)
    });
    time("1,000 time signatures: the next bar line", on, |at| {
        meters.bar_at_or_after(at)
    });
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let tempo = Tempo::new(RATE, 174, 1).ok_or("a real tempo")?;
    let there = frames(100_000_000);
    let grid = |map: &TempoMap| -> Vec<Quarters> {
        // Sixteenths, as notes have them.
        let sixteenth = |&frame: &ProjectFrame| {
            let steps = map.quarters_at(frame).whole_steps(beats(1, 4)?).ok()?;
            beats(steps, 4)
        };
        there.iter().filter_map(sixteenth).collect()
    };

    let map = TempoMap::steady(tempo)?;
    let on = grid(&map);
    time("Tempo: the beat of a frame", &there, |at| {
        tempo.quarters_at(at)
    });
    time("Tempo: the frame of a beat", &on, |at| tempo.frame_at(at));
    time("map, one tempo: the beat of a frame", &there, |at| {
        map.quarters_at(at)
    });
    time("map, one tempo: the frame of a beat", &on, |at| {
        map.frame_at(at)
    });
    let route = Route::new(map, None)?;
    time("route, one tempo: the beat of a frame", &there, |at| {
        route.quarters_at(Occurrence::new(at.get()))
    });
    time("route, one tempo: the frame of a beat", &on, |at| {
        route.frame_at(at)
    });

    for (name, curve) in [("steps", Curve::Hold), ("ramps", Curve::Ramp)] {
        let map = TempoMap::new(RATE, points(1_000, curve).ok_or("real points")?)?;
        let on = grid(&map);
        time(
            &format!("map, 1,000 {name}: the beat of a frame"),
            &there,
            |at| map.quarters_at(at),
        );
        time(
            &format!("map, 1,000 {name}: the frame of a beat"),
            &on,
            |at| map.frame_at(at),
        );
        time(
            &format!("map, 1,000 {name}: the stretch at a frame"),
            &there,
            |at| map.stretch_at(at),
        );
        time(
            &format!("map, 1,000 {name}: the speed at a frame"),
            &there,
            |at| map.speed_at(at),
        );
        let stretch = map.stretch_at(ProjectFrame::new(10_000_000));
        let first = stretch.first().get();
        let inside: Vec<_> = (first..first + 128).map(ProjectFrame::new).collect();
        time(
            &format!("one of the {name}, in a block: the beat of a frame"),
            &inside,
            |at| stretch.quarters_at(at),
        );

        let looping = Loop::new(beats(17, 1).ok_or("a beat")?, beats(97, 2).ok_or("a beat")?);
        let looping = looping.ok_or("a loop")?;
        let repeat = map.repeat(looping)?;
        let lap = Lap::start(&map, Occurrence::new(0), Quarters::ZERO)?;
        let laps: Vec<_> = (0..512)
            .map_while(|n| lap.ahead(&map, &repeat, n).ok())
            .collect();
        time(
            &format!("loop over {name}: getting ready"),
            &[looping; 64],
            |on| map.repeat(on),
        );
        time(&format!("loop over {name}: the next pass"), &laps, |lap| {
            lap.next(&map, &repeat)
        });
        time(
            &format!("loop over {name}: a pass far ahead"),
            &there,
            |at| lap.under_way(&map, &repeat, Occurrence::new(at.get())),
        );
        time(
            &format!("loop over {name}: the place of a frame"),
            &laps,
            |lap| lap.place_at(&map, Occurrence::new(lap.first().get() + 300_000)),
        );
        around(name, &Route::new(map.clone(), Some(looping))?, &there);
    }

    let ramps = points(1_000, Curve::Ramp).ok_or("real points")?;
    let made = |_: u8| TempoMap::new(RATE, ramps.clone());
    time("making a map of 1,000 ramps", &[0; 4], made);

    signatures(&on)
}
