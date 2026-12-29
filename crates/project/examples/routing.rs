//! How long it takes to work out who is heard, in a large song with groups in groups.
//!
//! `cargo run --release -p project --example routing`

#![expect(clippy::print_stdout, reason = "it is a report")]

use std::{hint::black_box, time::Instant};

use project::{Project, Send, Track};

/// So many tracks in a chain of groups as deep as this, with everybody sending to every
/// return. The groups and the returns count as tracks too.
fn song(tracks: usize, depth: usize, returns: usize) -> Project {
    let number = |at: usize| u32::try_from(at).unwrap_or(0);
    // First the returns, then the groups, each in the one before, then the rest.
    let first = returns + depth;
    let sends = || {
        let send = |to| Send {
            to: number(to),
            ..Send::default()
        };
        (0..returns).map(send).collect()
    };
    let track = |at: usize| Track {
        into: (at > returns).then(|| {
            let group = if at < first {
                at - 1
            } else {
                returns + at % depth
            };
            number(group)
        }),
        sends: if at >= first { sends() } else { Vec::new() },
        ..Track::default()
    };
    Project {
        tracks: (0..tracks).map(track).collect(),
        ..Project::default()
    }
}

/// How long something takes, in microseconds, from the middle of many times.
fn time(mut what: impl FnMut()) -> f64 {
    let mut times: Vec<_> = (0..31)
        .map(|_| {
            let began = Instant::now();
            what();
            began.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    times.sort_by(f64::total_cmp);
    times[times.len() / 2]
}

fn main() {
    println!(
        "tracks depth returns |  no solo | solo deep | solo wide | returns | all sends, in us"
    );
    for (tracks, depth, returns) in [(64, 4, 4), (200, 8, 8), (500, 16, 8), (1_000, 32, 8)] {
        let song = song(tracks, depth, returns);
        song.song(48_000).expect("it can be played");
        let plain = time(|| drop(black_box(song.mixed())));
        let mut deep = song.clone();
        // The outermost group: everything in it is heard with it.
        deep.tracks[returns].mix.soloed = true;
        let deep = time(|| drop(black_box(deep.mixed())));
        let mut wide = song.clone();
        wide.tracks
            .iter_mut()
            .for_each(|track| track.mix.soloed = true);
        let wide = time(|| drop(black_box(wide.mixed())));
        let found = time(|| drop(black_box(song.returns())));
        // What the window asks for each fader of a send.
        let sends = time(|| {
            for to in song.returns() {
                black_box(song.reached_from(to));
            }
        });
        println!(
            "{tracks:6} {depth:5} {returns:7} | {plain:8.0} | {deep:9.0} | {wide:9.0} | {found:7.0} | {sends:8.0}"
        );
    }
}
