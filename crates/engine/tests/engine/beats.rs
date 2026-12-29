//! When each beat of the song is heard at the speakers, however late they hear it.

use engine::{Buffers, Controls, Schedule, Sound, Start, compile, split};
use timing::{
    AcceptedPlan, Graph, Loop, Meter, MeterChange, MeterMap, NodeId, Occurrence, Pulse, Quarters,
    RenderFrame,
};

use crate::{
    allocation::TOUCHED,
    compiling::ROOMY,
    support::{Devices, Lag, node, steady},
    tempos::q,
};

const LENGTHS: [usize; 8] = [32, 64, 128, 256, 512, 1_024, 37, 1_500];

const BUFFERS: Buffers = Buffers {
    block: 1_024,
    events: 64,
    passes: 256,
};

/// A source, something that takes `latency` frames, and the speakers.
fn engine(latency: u32, start: &Start) -> (Controls, Sound) {
    let graph = Graph {
        nodes: vec![
            node(&[], &[0]),
            node(&[(0, 0, 0)], &[latency]),
            node(&[(1, 0, 0)], &[]),
        ],
    };
    let plan = compile(&graph).expect("a plan");
    let plan = AcceptedPlan::check(graph, plan, ROOMY).expect("a sound plan");
    let devices: Devices = vec![
        Box::new(Lag::new(&[0])),
        Box::new(Lag::new(&[latency])),
        Box::new(Lag::new(&[])),
    ];
    split(plan, devices, start, BUFFERS, NodeId::new(2)).expect("an engine")
}

fn start(
    from: Quarters,
    pre_roll: u32,
    looping: Option<(i64, i64)>,
    changes: &[(u32, u8, u8)],
) -> Start {
    let change = |&(bar, beats, unit): &_| MeterChange {
        bar,
        meter: Meter::new(beats, unit).expect("a real meter"),
    };
    let meters = MeterMap::new(changes.iter().map(change).collect());
    Start {
        first: RenderFrame::new(0),
        pre_roll,
        from,
        looping: looping.and_then(|(start, end)| Loop::new(q(start, 1), q(end, 1))),
        pulse: Pulse {
            meters: meters.expect("valid in these tests"),
            ..steady(120)
        },
    }
}

/// Plays on, and adds the beats that it finds. They count from the first frame played.
fn play(sound: &mut Sound, played: &mut i64, frames: usize, beats: &mut Vec<(i64, bool)>) {
    let mut out = vec![[0.0; 2]; frames];
    let before = TOUCHED.get();
    sound.play(&mut out);
    sound.beats().for_each(drop);
    // The devices of these tests make room for themselves when they first play.
    assert!(TOUCHED.get() == before || *played == 0);
    let from = *played;
    let found = sound.beats();
    beats.extend(
        found.map(|(at, beat)| (from + i64::try_from(at).expect("a frame"), beat.is_first)),
    );
    *played += i64::try_from(frames).expect("a few frames");
}

fn heard(sound: &mut Sound, length: usize, end: usize) -> Vec<(i64, bool)> {
    let (mut played, mut beats) = (0, vec![]);
    for _ in 0..end.div_ceil(length) {
        play(sound, &mut played, length, &mut beats);
    }
    beats.retain(|&(at, _)| at < i64::try_from(end).expect("a frame"));
    beats
}

/// At 120 and 48,000 a beat lasts 24,000 frames.
#[test]
fn a_beat_is_heard_as_late_as_the_speakers_hear_the_song() {
    for length in LENGTHS {
        let start = start(q(0, 1), 100, None, &[(0, 3, 4)]);
        let (_controls, mut sound) = engine(1_700, &start);
        let expected = [
            (1_800, true),
            (25_800, false),
            (49_800, false),
            (73_800, true),
        ];
        assert_eq!(heard(&mut sound, length, 90_000), expected, "{length}");
    }
    // They count from the song's own first beat, however long it takes to get there.
    let (_controls, mut sound) = engine(1_700, &start(q(0, 1), 100, None, &[(0, 3, 4)]));
    sound.play(&mut vec![[0.0; 2]; 60_000]);
    let on = sound.beats().map(|(_, beat)| beat.on.get());
    assert_eq!(on.collect::<Vec<_>>(), [0, 24_000, 48_000]);
}

#[test]
fn a_start_on_the_way_counts_from_the_bars_of_the_song() {
    for length in LENGTHS {
        // Half a beat before beat 4 of the first bar.
        let start = start(q(5, 2), 0, None, &[(0, 4, 4), (1, 6, 8)]);
        let (_controls, mut sound) = engine(5, &start);
        let expected = [
            (12_005, false),
            (36_005, true),
            (48_005, false),
            (60_005, false),
        ];
        assert_eq!(heard(&mut sound, length, 70_000), expected, "{length}");
    }
}

/// The loop, the tempo and the bars change while it plays. The new ones hold from a moment
/// of the song, which comes to the speakers as late as everything else.
#[test]
fn beats_follow_what_the_devices_are_told() {
    for length in LENGTHS {
        let start = start(q(0, 1), 0, Some((0, 2)), &[(0, 4, 4)]);
        let (mut controls, mut sound) = engine(1_000, &start);
        let (mut played, mut beats) = (0, vec![]);
        while played < 40_000 {
            play(&mut sound, &mut played, length, &mut beats);
        }
        // It comes back on 48,000. In the second pass it is let go, and beat 3 is in a bar
        // that has one beat, as every bar has from now on.
        let single = Pulse {
            meters: Meter::new(1, 4).unwrap().into(),
            ..start.pulse.clone()
        };
        controls.change_loop(Occurrence::new(60_000), None).unwrap();
        controls
            .change_pulse(Occurrence::new(60_000), &single)
            .unwrap();
        while played < 125_000 {
            play(&mut sound, &mut played, length, &mut beats);
        }
        beats.retain(|&(at, _)| at < 125_000);
        let expected = [
            (1_000, true),
            (25_000, false),
            (49_000, true),
            (73_000, true),
            (97_000, true),
            (121_000, true),
        ];
        assert_eq!(beats, expected, "{length}");
    }
}

/// The speakers hear the song for as long as it took to get there.
#[test]
fn beats_end_where_the_end_of_the_song_is_heard() {
    for length in LENGTHS {
        let start = start(q(0, 1), 0, None, &[(0, 4, 4)]);
        let (mut controls, mut sound) = engine(500, &start);
        let (mut played, mut beats) = (0, vec![]);
        while played <= 24_000 {
            play(&mut sound, &mut played, length, &mut beats);
        }
        // The song goes on until it has come to this frame, which is after its beat 2.
        controls.stop();
        while played < 100_000 {
            play(&mut sound, &mut played, length, &mut beats);
        }
        assert_eq!(beats, [(500, true), (24_500, false)], "{length}");
    }
    // One that never played has none.
    let start = start(q(0, 1), 0, None, &[(0, 4, 4)]);
    let (mut controls, mut sound) = engine(500, &start);
    controls.stop();
    assert_eq!(heard(&mut sound, 512, 50_000), []);
}

/// There is no beat in the blocks before it, so nobody plays one twice.
#[test]
fn only_the_beats_of_what_was_played_last_are_there() {
    let start = start(q(0, 1), 0, None, &[(0, 4, 4)]);
    let (_controls, mut sound) = engine(0, &start);
    assert_eq!(sound.beats().count(), 0);
    sound.play(&mut [[0.0; 2]; 100]);
    assert_eq!(sound.beats().count(), 1);
    sound.play(&mut [[0.0; 2]; 100]);
    assert_eq!(sound.beats().count(), 0);
    // As many as there are in a longer one than the engine renders at once.
    sound.play(&mut vec![[0.0; 2]; 71_800]);
    let beats = sound.beats().map(|(at, _)| at);
    assert_eq!(beats.collect::<Vec<_>>(), [23_800, 47_800]);
}
