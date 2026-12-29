//! Positions calculated from the score in docs/timing.md. The oracle
//! uses rational numbers and never asks the song or map for a beat.

use timing::{Anchor, BeatMap, Curve, Loop, Occurrence, Quarters, Route, TempoMap, TempoPoint};

const UNIT: i128 = 1 << 59;

fn q(n: u32) -> Quarters {
    Quarters::whole(n)
}

fn point(beat: u32, frame: u64) -> Anchor {
    Anchor {
        beat: q(beat),
        frame,
    }
}

fn map(centre: u64) -> BeatMap {
    BeatMap::new(
        48_000,
        vec![point(0, 0), point(2, centre), point(4, 96_000)],
    )
    .expect("ordered")
}

fn route(first: u32, beat: u32, last: u32, curve: Curve) -> Route {
    let points = vec![
        TempoPoint {
            at: q(0),
            speed: q(first),
            curve,
        },
        TempoPoint {
            at: q(beat),
            speed: q(last),
            curve: Curve::Hold,
        },
    ];
    Route::straight(TempoMap::new(48_000, points).expect("legal speeds"))
}

fn hear(map: &BeatMap, route: &Route, frame: i64, reverse: bool) -> (i128, i128) {
    let zero = if reverse { q(4) } else { q(0) };
    let at = Occurrence::new(frame);
    let path = map.path(route, at, zero, reverse).expect("in reach");
    assert!(path.first <= at && at < path.end);
    let k = u16::try_from(frame - path.first.get()).expect("bounded piece");
    path.motion.expect("within eight").at(k.into())
}

fn near(actual: i128, top: i128, bottom: i128) {
    let error = (actual * bottom - top * UNIT).abs();
    assert!(error < (UNIT >> 24) * bottom, "{actual} vs {top}/{bottom}");
}

#[test]
fn moving_a_shared_anchor_and_mirroring_its_beats() {
    let m = map(50_000);
    let steady = route(120, 4, 120, Curve::Hold);
    near(hear(&m, &steady, 47_999, false).0, 49_999 * 24 - 1, 24);
    assert_eq!(hear(&m, &steady, 48_000, false).0, 50_000 * UNIT);
    near(hear(&m, &steady, 48_000, false).1, 23, 24);
    assert_eq!(hear(&m, &steady, 0, true).0, 95_999 * UNIT);
    near(hear(&m, &steady, 24_000, true).0, 72_999, 1);
    let (place, speed) = hear(&m, &steady, 48_000, true);
    assert_eq!(place, 49_999 * UNIT);
    near(speed, -25, 24);
    let changed = route(120, 2, 60, Curve::Hold);
    assert_eq!(
        hear(&map(48_000), &changed, 72_000, false),
        (60_000 * UNIT, UNIT / 2)
    );
}

#[test]
fn a_ramp_is_a_square_even_across_a_reset() {
    let m = map(48_000);
    let short = route(60, 1, 180, Curve::Ramp);
    near(hear(&m, &short, 12_000, false).0, 9_000, 1);
    // Sixteen beats over eight seconds. Initial slope 1/2,
    // gain 1/384000 per frame. The interior anchor breaks the curve
    // once but has no effect on the calculation.
    let long = route(60, 16, 180, Curve::Ramp);
    for frame in (0..384_000)
        .step_by(71)
        .chain([65_535, 65_536, 65_537, 383_999])
    {
        let k = i128::from(frame);
        let (place, speed) = hear(&m, &long, frame, false);
        near(place, k * (384_000 + k), 768_000);
        near(speed, 192_000 + k, 384_000);
    }
    let prefix = m.path(&long, Occurrence::new(0), q(0), false).unwrap();
    assert_eq!(prefix.end.get(), 65_536);
    assert_eq!(
        m.path(&long, Occurrence::new(65_535), q(0), false).unwrap(),
        prefix
    );
}

#[test]
fn inverse_and_extrapolation_agree_on_either_side_of_the_anchors() {
    let m = BeatMap::new(44_100, vec![point(1, 200), point(2, 900), point(4, 1200)]).unwrap();
    for (beat, frame) in [
        (0, -500),
        (1, 200),
        (2, 900),
        (3, 1050),
        (4, 1200),
        (5, 1350),
    ] {
        let frame = Quarters::new(frame, 1).unwrap();
        assert_eq!(m.frame_at(q(beat)), Some(frame));
        assert_eq!(m.beat_at(frame), Some(q(beat)));
    }
    assert_eq!(m.beat_at(q(1_001)), Quarters::new(401, 150));
    assert_eq!(m.frame_at(Quarters::new(401, 150).unwrap()), Some(q(1_001)));
    for points in [
        vec![],
        vec![point(1, 0)],
        vec![point(0, 0), point(0, 1)],
        vec![point(0, 1), point(1, 1)],
        vec![point(0, 1), point(1, 0)],
        vec![point(2, 1), point(1, 2)],
        vec![point(0, 0), point(1, 1 << 33)],
    ] {
        assert!(BeatMap::new(44_100, points).is_none());
    }
}

#[test]
fn passes_and_later_tempo_changes_keep_the_unrolled_beat() {
    let clock = route(120, 2, 60, Curve::Hold)
        .in_loop(Loop::new(q(1), q(3)).unwrap())
        .unwrap();
    let m = map(48_000);
    for (at, expected) in [
        (95_999, 143_999),
        (96_000, 144_000),
        (96_128, 144_256),
        (168_000, 240_000),
    ] {
        near(hear(&m, &clock, at, false).0, expected, 2);
    }
}

#[test]
fn eight_is_included_and_a_faster_piece_keeps_its_time() {
    let clock = route(120, 2, 60, Curve::Hold);
    let m = BeatMap::new(
        96_000,
        vec![point(0, 0), point(1, 192_000), point(2, 384_001)],
    )
    .unwrap();
    let path = |at| m.path(&clock, Occurrence::new(at), q(0), false).unwrap();
    assert_eq!(path(0).motion.unwrap().at(0).1, 8 * UNIT);
    let fast = path(24_000);
    assert_eq!(fast.motion, None);
    assert_eq!(fast.end.get(), 48_000);
    assert!(path(48_000).motion.is_some());
}

#[test]
fn a_recording_at_eighty_five_follows_one_seventy_four_even_after_a_seek() {
    // Seventeen beats of the recording in twelve seconds. This
    // requires a filter beyond the ordinary double-speed control.
    let recording = BeatMap::new(48_000, vec![point(0, 0), point(17, 576_000)]).unwrap();
    let song = route(174, 24, 174, Curve::Hold);
    for backwards in [false, true] {
        let zero = if backwards { q(17) } else { q(0) };
        for frame in [0, 1, 84, 85, 65_535, 65_536, 65_537, 212_345, 281_379] {
            let path = recording
                .path(&song, Occurrence::new(frame), zero, backwards)
                .unwrap();
            assert_eq!(path.first.get(), frame / 65_536 * 65_536);
            let elapsed = u32::try_from(frame % 65_536).unwrap();
            let (place, speed) = path.motion.unwrap().at(elapsed);
            let along = i128::from(frame) * 174;
            let expected = if backwards {
                575_999 * 85 - along
            } else {
                along
            };
            near(place, expected, 85);
            near(speed, if backwards { -174 } else { 174 }, 85);
        }
    }
}

#[test]
fn a_falling_ramp_on_a_fractional_cut_crosses_three_lines_both_ways() {
    let recording = BeatMap::new(
        48_000,
        vec![
            point(0, 0),
            Anchor {
                beat: Quarters::new(7, 3).unwrap(),
                frame: 35_000,
            },
            Anchor {
                beat: Quarters::new(19, 3).unwrap(),
                frame: 169_000,
            },
            Anchor {
                beat: Quarters::new(34, 3).unwrap(),
                frame: 269_000,
            },
        ],
    )
    .unwrap();
    let song = route(180, 16, 60, Curve::Ramp);
    // The cut begins a seventh into the recording, or a seventh
    // before its end. Integrate the falling speed over 384,000 frames.
    let per = 2 * 24_000 * 384_000_i128;
    let den = per * 21;
    for backwards in [false, true] {
        let zero = if backwards {
            Quarters::new(235, 21)
        } else {
            Quarters::new(-1, 7)
        }
        .unwrap();
        for frame in (0..210_000)
            .step_by(67)
            .chain([65_535, 65_536, 131_071, 131_072])
        {
            let path = recording
                .path(&song, Occurrence::new(frame), zero, backwards)
                .unwrap();
            let index = u16::try_from(frame - path.first.get()).unwrap();
            let (place, speed) = path.motion.unwrap().at(index.into());
            let k = i128::from(frame);
            let played = 21 * k * (3 * 384_000 - k);
            let beat = if backwards {
                235 * per - played
            } else {
                3 * per + played
            };
            let (start, boundary, slope) = if beat < 49 * per {
                (0, 0, 15_000)
            } else if beat < 133 * per {
                (35_000, 49 * per, 33_500)
            } else {
                (169_000, 133 * per, 20_000)
            };
            let expected = (start - i128::from(backwards)) * den + (beat - boundary) * slope;
            near(place, expected, den);
            let step = slope * (3 * 384_000 - 2 * k);
            near(speed, if backwards { -step } else { step }, per);
        }
    }
}

#[test]
fn the_fraction_of_a_frame_after_a_tempo_point_uses_the_new_rate() {
    let mut clock = route(120, 1, 120, Curve::Hold);
    let changed = TempoMap::new(
        48_000,
        vec![
            TempoPoint {
                at: q(0),
                speed: q(120),
                curve: Curve::Hold,
            },
            TempoPoint {
                at: Quarters::new(1, 7).unwrap(),
                speed: q(80),
                curve: Curve::Hold,
            },
        ],
    )
    .unwrap();
    clock.change_tempo(Occurrence::new(410), changed).unwrap();
    let recording = map(48_000);
    // Frame 3,428 + 4/7. The remaining 3/7 at two thirds speed
    // make the next position 3,428 + 6/7.
    for n in [0, 409, 410, 3428] {
        near(hear(&recording, &clock, n, false).0, n.into(), 1);
    }
    for n in [3429, 4000, 68_965, 140_000] {
        let (place, speed) = hear(&recording, &clock, n, false);
        near(place, 24_000 + 14 * i128::from(n), 21);
        near(speed, 2, 3);
    }
}
