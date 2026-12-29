//! The beats that somebody would tap, against frames worked out on paper and a
//! playhead that is moved a frame at a time.

use timing::{
    Beat, Curve, Loop, Meter, MeterChange, MeterMap, Occurrence, Pulse, Quarters, Tempo, TempoMap,
    TempoPoint, TransportHistory,
};

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn at(frame: i64) -> Occurrence {
    Occurrence::new(frame)
}

fn meters(changes: &[(u32, u8, u8)]) -> MeterMap {
    let change = |&(bar, beats, unit): &_| MeterChange {
        bar,
        meter: Meter::new(beats, unit).expect("a real meter"),
    };
    MeterMap::new(changes.iter().map(change).collect()).expect("valid in these tests")
}

fn steady(rate: u32, speed: u32, changes: &[(u32, u8, u8)]) -> Pulse {
    let tempo = Tempo::new(rate, speed, 1).expect("a real tempo");
    Pulse {
        tempo: TempoMap::steady(tempo).expect("a playable tempo"),
        meters: meters(changes),
    }
}

fn bending(points: &[(Quarters, i64, Curve)], changes: &[(u32, u8, u8)]) -> Pulse {
    let point = |&(at, speed, curve): &_| TempoPoint {
        at,
        speed: q(speed, 1),
        curve,
    };
    let points = points.iter().map(point).collect();
    Pulse {
        tempo: TempoMap::new(48_000, points).expect("a playable tempo"),
        meters: meters(changes),
    }
}

fn history(
    pulse: Pulse,
    from: Quarters,
    looping: Option<(Quarters, Quarters)>,
) -> TransportHistory {
    let looping = looping.map(|(start, end)| Loop::new(start, end).expect("not empty"));
    TransportHistory::new(at(0), from, pulse, looping, 256).expect("valid in these tests")
}

/// All beats before a frame, each with whether it is the first of its bar.
fn beats(history: &mut TransportHistory, end: i64) -> Vec<(i64, bool)> {
    history.record_to(at(end)).expect("there is room");
    seen(history, 0, end)
}

fn seen(history: &TransportHistory, from: i64, end: i64) -> Vec<(i64, bool)> {
    let beats = history.beats(at(from), at(end));
    beats
        .map(|Beat { on, is_first }| (on.get(), is_first))
        .collect()
}

/// The same as an engine finds them, which looks at one block after the other and
/// forgets what is behind it.
fn by_block(mut history: TransportHistory, end: i64, length: usize) -> Vec<(i64, bool)> {
    let blocks = (0..end).step_by(length);
    let blocks = blocks.flat_map(|from| {
        let end = (from + i64::try_from(length).expect("a short block")).min(end);
        history.forget_before(at(from));
        history.record_to(at(end)).expect("there is room");
        seen(&history, from, end)
    });
    blocks.collect()
}

#[test]
fn a_steady_song_has_a_beat_on_the_first_frame_at_or_after_each() {
    let mut history_120 = history(steady(48_000, 120, &[(0, 4, 4)]), q(0, 1), None);
    let expected = [
        (0, true),
        (24_000, false),
        (48_000, false),
        (72_000, false),
        (96_000, true),
    ];
    assert_eq!(beats(&mut history_120, 96_001), expected);
    // 48,000 × 60 / 174 is 16,551.72 frames.
    let mut history_174 = history(steady(48_000, 174, &[(0, 4, 4)]), q(0, 1), None);
    let expected = [
        (0, true),
        (16_552, false),
        (33_104, false),
        (49_656, false),
        (66_207, true),
        (82_759, false),
    ];
    assert_eq!(beats(&mut history_174, 99_000), expected);
}

/// From 120 to 240 over four beats is 180 on average, which takes 64,000 frames. Beat `b`
/// is where `2 t + t² / 64,000` is `48,000 b`, or `64,000 × (√(1 + 3 b / 4) − 1)`:
/// 20,664.04, 37,192.89 and 51,377.64.
#[test]
fn beats_come_closer_in_a_ramp() {
    let points = [(q(0, 1), 120, Curve::Ramp), (q(4, 1), 240, Curve::Hold)];
    let mut ramp = history(bending(&points, &[(0, 4, 4)]), q(0, 1), None);
    let expected = [
        (0, true),
        (20_665, false),
        (37_193, false),
        (51_378, false),
        (64_000, true),
        (76_000, false),
    ];
    assert_eq!(beats(&mut ramp, 88_000), expected);
}

/// At 120, two bars of 4/4, one of 7/8, one of 3/4 and then half notes.
#[test]
fn beats_are_those_of_the_time_signature() {
    let changes = [(0, 4, 4), (1, 7, 8), (2, 3, 4), (3, 2, 2)];
    let mut song = history(steady(48_000, 120, &changes), q(0, 1), None);
    let mut expected = vec![(0, true), (24_000, false), (48_000, false), (72_000, false)];
    expected.extend((0..7).map(|beat| (96_000 + beat * 12_000, beat == 0)));
    expected.extend((0..3).map(|beat| (180_000 + beat * 24_000, beat == 0)));
    expected.extend((0..3).map(|beat| (252_000 + beat * 48_000, beat % 2 == 0)));
    assert_eq!(beats(&mut song, 396_000), expected);
}

/// Every small loop from every place, at a tempo where an eighth of a quarter note is one
/// frame. The playhead only knows how to go on by one and to come back.
#[test]
fn beats_match_a_playhead_that_counts_bars_a_frame_at_a_time() {
    let signatures: [&[(u32, u8, u8)]; 4] = [
        &[(0, 4, 8)],
        &[(0, 3, 16)],
        &[(0, 1, 4), (1, 3, 32), (3, 2, 8)],
        &[(0, 5, 32), (2, 1, 8)],
    ];
    for changes in signatures {
        // What each place in the song is: a beat, the first of a bar, or neither.
        let mut places = vec![];
        for bar in 0.. {
            let change = changes.iter().rev().find(|change| change.0 <= bar);
            let &(_, count, unit) = change.expect("the first is on bar 0");
            for beat in 0..count {
                places.push(Some(beat == 0));
                places.extend((1..32 / unit).map(|_| None));
            }
            if places.len() > 60 {
                break;
            }
        }
        for (start, end) in (0..20).flat_map(|s| (s + 1..24).map(move |e| (s, e))) {
            for from in [0, start / 2, start, end - 1, end, 25] {
                let place = |place: usize| q(i64::try_from(place).unwrap(), 8);
                let looping = Some((place(start), place(end)));
                let mut song = history(steady(8, 60, changes), place(from), looping);
                let fresh = song.clone();
                let (mut playhead, mut expected) = (from, vec![]);
                for frame in 0..30 {
                    expected.extend(places[playhead].map(|first| (frame, first)));
                    playhead += 1;
                    if playhead == end {
                        playhead = start;
                    }
                }
                let what = format!("{changes:?} {start}..{end} from {from}");
                assert_eq!(beats(&mut song, 30), expected, "{what}");
                // However it is cut up.
                for length in [1, 7, 11] {
                    let parts = by_block(fresh.clone(), 30, length);
                    assert_eq!(parts, expected, "{what} by {length}");
                }
            }
        }
    }
}

/// At 174 a quarter note is 480,000/29 frames, so most passes end between two frames.
#[test]
fn every_pass_counts_from_the_very_moment_of_its_start() {
    let up = |top: i64, bottom: i64| -(-top).div_euclid(bottom);
    // Three and a half beats, from the middle of one. In fourteenths of a frame's share
    // nothing is rounded: a moment is `quarters × 480,000 / 29`.
    let mut song = history(
        steady(48_000, 174, &[(0, 4, 4)]),
        q(0, 1),
        Some((q(1, 2), q(4, 1))),
    );
    let mut expected: Vec<_> = (0..4)
        .map(|beat| (up(beat * 480_000, 29), beat == 0))
        .collect();
    // Pass `n` begins at `4 + 7 (n − 1) / 2` quarters, and its first beat is half a one in.
    for pass in 1..200 {
        let begins = 8 + 7 * (pass - 1);
        expected.extend((0..3).map(|beat| (up((begins + 1 + 2 * beat) * 240_000, 29), false)));
    }
    let end = up((8 + 7 * 199) * 240_000, 29);
    assert_eq!(beats(&mut song, end), expected);
}

/// A beat has to be in what repeats, even if it is a fraction of a frame outside.
#[test]
fn a_beat_just_outside_the_loop_is_not_played() {
    let tiny = 1_000_000;
    // The loop begins a millionth of a quarter note after beat 1, which is 0.024 frames,
    // and ends as much after beat 3.
    let (start, end) = (q(1_000_001, tiny), q(3_000_001, tiny));
    let mut song = history(
        steady(48_000, 120, &[(0, 4, 4)]),
        q(0, 1),
        Some((start, end)),
    );
    // The return to it is on frame 72,001. Beat 3 is a frame before that.
    let expected = [
        (0, true),
        (24_000, false),
        (48_000, false),
        (72_000, false),
        (96_000, false),
        (120_000, false),
        (144_000, false),
    ];
    assert_eq!(beats(&mut song, 144_001), expected);
    // One that ends right after beat 3 has it on the frame where the song comes back, which
    // belongs to the next pass. That one begins on beat 1 and has only this.
    let speeds = steady(48_000, 174, &[(0, 4, 4)]);
    let mut song = history(speeds, q(0, 1), Some((q(1, 1), q(3_000_001, tiny))));
    // Beat 3 is at 49,655.17 and the end at 49,655.19. Both are on 49,656.
    let expected = [(0, true), (16_552, false), (33_104, false), (49_656, false)];
    assert_eq!(beats(&mut song, 49_700), expected);
}

/// A note there is played too, although the song is back at the start of the loop by the
/// first frame at or after it.
#[test]
fn a_beat_in_the_last_part_of_a_frame_is_played_as_the_song_comes_back() {
    let tiny = 1_000_000;
    let song = |end| {
        let speed = steady(48_000, 174, &[(0, 4, 4)]);
        history(speed, q(0, 1), Some((q(3, 2), end)))
    };
    // Beat 3 is at 49,655.17 and the end at 49,655.19. Beat 2 is half a beat after the
    // start, which is another 8,275.86.
    let three = [
        (0, true),
        (16_552, false),
        (33_104, false),
        (49_656, false),
        (57_932, false),
    ];
    // Beat 4 is at 66,206.90 and the end at 66,206.91.
    let four = [
        (0, true),
        (16_552, false),
        (33_104, false),
        (49_656, false),
        (66_207, true),
        (74_483, false),
    ];
    let cases = [
        (q(3_000_001, tiny), &three[..]),
        (q(4_000_001, tiny), &four[..]),
    ];
    for ((end, expected), length) in cases.into_iter().flat_map(|case| {
        // The return begins a block, is in the middle of one, or ends one.
        [32, 1_024, 49_655, 49_656, 66_207, 100_000].map(|length| (case, length))
    }) {
        let last = expected[expected.len() - 1].0 + 1;
        assert_eq!(by_block(song(end), last, length), expected, "{length}");
    }
}

#[test]
fn beats_follow_a_change_on_the_way_and_end_with_the_song() {
    let four = steady(48_000, 120, &[(0, 4, 4)]);
    let mut song = history(four.clone(), q(0, 1), None);
    // In the middle of the second bar the song is in 6/8 from that bar on, and loops it.
    let six = Pulse {
        meters: meters(&[(0, 4, 4), (1, 6, 8)]),
        ..four
    };
    song.record_to(at(110_000)).expect("there is room");
    let looping = Loop::new(q(4, 1), q(7, 1)).expect("not empty");
    let repeat = six.tempo.repeat(looping).expect("long enough");
    song.go_on(at(110_000), &six, Some(&repeat))
        .expect("nothing before that is another");
    song.record_to(at(200_000)).expect("there is room");
    song.stop(at(204_000)).expect("it isn't there yet");
    song.record_to(at(400_000)).expect("there is room");
    let mut expected = vec![
        (0, true),
        (24_000, false),
        (48_000, false),
        (72_000, false),
        (96_000, true),
    ];
    // An eighth is 12,000 frames. The one at 108,000 was over before anybody knew.
    expected.extend((2..6).map(|beat| (96_000 + beat * 12_000, false)));
    expected.extend((0..3).map(|beat| (168_000 + beat * 12_000, beat == 0)));
    assert_eq!(beats(&mut song, 400_000), expected);
}

#[test]
fn there_are_no_beats_before_the_song_or_where_nothing_is_recorded() {
    let pulse = steady(48_000, 120, &[(0, 4, 4)]);
    let mut late = TransportHistory::new(at(1_000), q(0, 1), pulse, None, 4).expect("valid");
    late.record_to(at(30_000)).expect("there is room");
    let expected = [(1_000, true), (25_000, false)];
    assert_eq!(seen(&late, -100_000, 60_000), expected);
    late.forget_before(at(20_000));
    assert_eq!(seen(&late, 0, 20_000), [], "nobody knows any more");
    assert_eq!(seen(&late, 0, 60_000), [(25_000, false)]);
}
