//! Writing and then letting go of a control on its original clock.

use model::{Performance, Song, Step, TurnError};
use timing::{Loop, Occurrence, Quarters, Tempo, TempoMap};

/// At 48 kHz and 120 beats per minute.
fn at(frame: i64) -> Quarters {
    Quarters::new(frame, 24_000).expect("a position")
}

fn lane(steps: Vec<Step>) -> Song {
    let tempo =
        TempoMap::steady(Tempo::new(48_000, 120, 1).expect("a tempo")).expect("a steady clock");
    Song::new(tempo, vec![], vec![])
        .expect("a score")
        .with_controls(vec![steps])
        .expect("valid steps")
}

fn sweep() -> Song {
    lane(vec![Step::line(at(0), 0.0), Step::new(at(48_000), 1.0)])
}

fn heard(player: &mut Performance, song: &Song, end: i64, size: i64) -> Vec<(i64, f64)> {
    let mut all = vec![];
    let mut cursor = player.control_played_to(0).get();
    while cursor < end {
        cursor = (cursor + size).min(end);
        let changes = player
            .play_control(song, 0, Occurrence::new(cursor))
            .expect("a playable block");
        all.extend(
            changes
                .into_iter()
                .map(|(frame, value)| (frame.get(), value)),
        );
    }
    all
}

fn rising(frame: i64) -> f64 {
    f64::from(i32::try_from(frame).expect("a short sweep")) / 48_000.0
}

fn touch(player: &mut Performance, song: &Song, first: i64, value: f64, end: i64) {
    player.turn(song, 0, value, at(first)).expect("a turn");
    player.release(song, 0, at(end)).expect("a release");
}

#[test]
fn two_touches_leave_the_sweep_between_them() {
    let song = sweep();
    let mut hand = Performance::new(&song);
    touch(&mut hand, &song, 12_000, 0.8, 18_000);
    touch(&mut hand, &song, 30_000, 0.2, 36_000);
    assert_eq!(hand.held_control(0), None);
    let captured = hand.capture(&song, at(45_000)).unwrap();
    let dots: Vec<_> = captured
        .control(0)
        .iter()
        .map(|s| (s.at, s.value, s.line))
        .collect();
    assert_eq!(
        dots,
        [
            (at(0), 0.0, true),
            (at(12_000), 0.25, false),
            (at(12_000), 0.8, false),
            (at(18_000), 0.375, true),
            (at(30_000), 0.625, false),
            (at(30_000), 0.2, false),
            (at(36_000), 0.75, true),
            (at(48_000), 1.0, false),
        ]
    );
    let mut expected: Vec<_> = (64..=48_000)
        .step_by(64)
        .filter(|f| !(12_000..18_000).contains(f) && !(30_000..36_000).contains(f))
        .map(|f| (f, rising(f)))
        .collect();
    expected.extend([
        (12_000, 0.8),
        (18_000, 0.375),
        (30_000, 0.2),
        (36_000, 0.75),
    ]);
    expected.sort_by_key(|&(frame, _)| frame);
    for size in [37, 64, 113, 256, 1024, 18_000, 48_001] {
        assert_eq!(
            heard(&mut hand.clone(), &song, 48_001, size),
            expected,
            "live in {size}"
        );
        assert_eq!(
            heard(&mut Performance::new(&captured), &captured, 48_001, size),
            expected,
            "captured in {size}"
        );
    }
}

#[test]
fn release_on_a_jump_is_already_on_its_outgoing_side() {
    let song = lane(vec![
        Step::new(at(0), 0.25),
        Step::new(at(300), 0.5),
        Step::new(at(300), 0.75),
        Step::new(at(350), 0.25),
        Step::new(at(400), 0.0),
        Step::new(at(400), 0.5),
    ]);
    let mut hand = Performance::new(&song);
    touch(&mut hand, &song, 220, 1.0, 300);
    touch(&mut hand, &song, 390, 0.125, 400);
    let captured = hand.capture(&song, at(1_000)).unwrap();
    let values: Vec<_> = captured.control(0).iter().map(|s| s.value).collect();
    assert_eq!(values, [0.25, 1.0, 0.5, 0.75, 0.25, 0.125, 0.0, 0.5]);
    let expected = [
        (0, 0.25),
        (220, 1.0),
        (300, 0.75),
        (350, 0.25),
        (390, 0.125),
        (400, 0.5),
    ];
    for size in [1, 17, 100, 256, 1000] {
        assert_eq!(heard(&mut hand.clone(), &song, 1000, size), expected);
        assert_eq!(
            heard(&mut Performance::new(&captured), &captured, 1000, size),
            expected
        );
    }
}

#[test]
fn return_before_a_first_point_only_sends_a_known_base() {
    for base in [None, Some(0.25)] {
        let song = lane(vec![Step::new(at(600), 0.75)]).with_bases(|_| base);
        let mut hand = Performance::new(&song);
        touch(&mut hand, &song, 100, 0.5, 250);
        let captured = hand.capture(&song, at(1_000)).unwrap();
        let expected = if base.is_some() {
            vec![(0, 0.25), (100, 0.5), (250, 0.25), (600, 0.75)]
        } else {
            vec![(100, 0.5), (600, 0.75)]
        };
        assert_eq!(heard(&mut hand, &song, 700, 125), expected);
        assert_eq!(
            heard(&mut Performance::new(&captured), &captured, 700, 101),
            expected
        );
    }
}

#[test]
fn lifting_on_and_after_a_loop_return_keeps_each_pass() {
    let song = sweep();
    let looping = Loop::new(at(6_000), at(18_000)).unwrap();
    for release in [18_000, 18_001, 20_768] {
        let mut player = Performance::new(&song).in_loop(looping).unwrap();
        touch(&mut player, &song, 15_999, 0.875, release);
        touch(&mut player, &song, 25_400, 0.9375, 30_000);
        let full = player.capture(&song, at(42_000)).unwrap();
        let passes = player.takes(&song, at(42_000)).unwrap();
        assert_eq!(passes.len(), 3);
        assert_eq!(passes[0].song.value_at(0, at(16_000)), Some(0.875));
        assert_eq!(passes[0].song.value_at(0, at(18_000)), Some(0.375));
        assert_eq!(
            passes[1].song.value_at(0, at(6_000)),
            Some(if release > 18_000 { 0.875 } else { 0.125 })
        );
        assert_eq!(
            passes[1].song.value_at(0, at(release - 12_000)),
            Some(rising(release - 12_000))
        );
        assert_eq!(passes[1].song.value_at(0, at(15_000)), Some(0.9375));
        assert_eq!(passes[2].song.control(0), song.control(0));
        let mut expected = vec![];
        for f in 1..42_000 {
            let local = if f < 18_000 {
                f
            } else {
                6_000 + (f - 6_000) % 12_000
            };
            match f {
                15_999 => expected.push((f, 0.875)),
                25_400 => expected.push((f, 0.9375)),
                _ if (15_999..release).contains(&f) || (25_400..30_000).contains(&f) => (),
                _ if f % 64 == 0 || f == release || f == 30_000 => {
                    expected.push((f, rising(local)));
                }
                _ => (),
            }
        }
        for size in [83, 256, 18_000, 42_000] {
            assert_eq!(heard(&mut player.clone(), &song, 42_000, size), expected);
            assert_eq!(
                heard(&mut Performance::new(&full), &full, 42_000, size),
                expected
            );
        }
    }
}

#[test]
fn a_cancelled_or_late_hand_cannot_erase_the_sweep() {
    let song = sweep();
    let mut player = Performance::new(&song);
    touch(&mut player, &song, 100, 0.75, 100);
    player.turn(&song, 0, 0.375, at(400)).unwrap();
    assert_eq!(player.held_control(0), Some(0.375));
    player.release(&song, 0, at(200)).unwrap();
    assert_eq!(player.held_control(0), None);
    assert_eq!(player.capture(&song, at(1_000)).unwrap(), song);
    player.turn(&song, 0, 0.5, at(500)).unwrap();
    heard(&mut player, &song, 750, 256);
    assert_eq!(player.release(&song, 0, at(749)), Err(TurnError::TooLate));
    assert_eq!(
        player.release(&song, 1, at(800)),
        Err(TurnError::NoSuchControl)
    );
    assert_eq!(player.held_control(0), Some(0.5));
    player.release(&song, 0, at(750)).unwrap();
    assert_eq!(heard(&mut player, &song, 768, 10), [(750, 0.015_625)]);
}

#[test]
fn a_release_just_before_the_block_lands_on_its_first_frame() {
    let song = sweep();
    let mut player = Performance::new(&song);
    player.turn(&song, 0, 0.75, at(100)).unwrap();
    for (up, frame, value) in [
        (at(256), 256, rising(256)),
        // A release is a point on the line. The point on the frame
        // wins even when a grid tick would have been sent there.
        (Quarters::new(511, 48_000).unwrap(), 256, 511.0 / 96_000.0),
        (Quarters::new(513, 48_000).unwrap(), 257, 513.0 / 96_000.0),
    ] {
        let mut gesture = player.clone();
        gesture.release(&song, 0, up).unwrap();
        let captured = gesture.capture(&song, at(400)).unwrap();
        assert_eq!(captured.value_at(0, up), Some(value));
        let expected = [
            (64, rising(64)),
            (100, 0.75),
            (frame, value),
            (320, rising(320)),
        ];
        for size in [1, 17, 256, 257, 400] {
            assert_eq!(heard(&mut gesture.clone(), &song, 384, size), expected);
            assert_eq!(
                heard(&mut Performance::new(&captured), &captured, 384, size),
                expected
            );
        }
    }
}

#[test]
fn release_in_a_loop_before_the_first_known_value_waits_for_the_device() {
    // Each return goes to 312, before the first point. The line lasts
    // exactly 1/32 of a quarter, the last value is a jump.
    let looping = Loop::new(at(312), at(1725)).unwrap();
    let actions = [
        (50, 110),
        (340, 412),
        (550, 650),
        (1023, 1309),
        (1503, 1777),
        (1975, 2021),
        (2400, 2723),
        (3000, 3138),
        (3152, 3200),
        (3400, 3899),
        (4510, 4591),
        (5051, 5600),
        (7249, 7475),
    ];
    for base in [None, Some(-3.0)] {
        let song = lane(vec![
            Step::new(at(450), -1.0),
            Step::line(at(560), 0.0),
            Step::new(at(1310), 1.0),
            Step::new(at(1310), 0.25),
            Step::new(at(1510), -2.0),
        ])
        .with_bases(|_| base);
        let mut hand = Performance::new(&song).in_loop(looping).unwrap();
        for (first, end) in actions {
            touch(&mut hand, &song, first, 2.0, end);
        }
        let captured = hand.capture(&song, at(8_000)).unwrap();
        let mut last = None;
        let mut expected = vec![];
        for frame in 0..8_000 {
            let t = if frame < 1725 {
                frame
            } else {
                312 + (frame - 312) % 1413
            };
            let held = actions.iter().any(|&(a, b)| (a..b).contains(&frame));
            let released = actions.iter().any(|&(_, b)| b == frame);
            let change = held
                || released
                || frame == 0
                || matches!(t, 450 | 560 | 1310 | 1510)
                || (frame >= 1725 && t == 312)
                || (frame % 64 == 0 && (560..1310).contains(&t));
            let value = if held {
                Some(2.0)
            } else {
                match t {
                    ..450 => base,
                    450..560 => Some(-1.0),
                    560..1310 => Some(f64::from(i32::try_from(t - 560).unwrap()) / 750.0),
                    1310..1510 => Some(0.25),
                    _ => Some(-2.0),
                }
            };
            if change
                && let Some(value) = value
                && last != Some(value)
            {
                expected.push((frame, value));
                last = Some(value);
            }
        }
        for size in [1, 27, 64, 125, 256, 3138, 8000] {
            assert_eq!(
                heard(&mut hand.clone(), &song, 8000, size),
                expected,
                "live in {size} with {base:?}"
            );
            assert_eq!(
                heard(&mut Performance::new(&captured), &captured, 8000, size),
                expected,
                "replay in {size} with {base:?}"
            );
        }
    }
}

#[test]
fn a_hand_lifts_in_the_new_tempo_and_leaves_the_next_pass_alone() {
    use timing::{Curve, TempoPoint};
    let beat = Quarters::whole;
    let change = |at, speed| TempoPoint {
        at: beat(at),
        speed: beat(speed),
        curve: Curve::Hold,
    };
    let tempo = TempoMap::new(48_000, vec![change(0, 120), change(1, 240)]).unwrap();
    let song = Song::new(tempo, vec![], vec![])
        .unwrap()
        .with_controls(vec![vec![
            Step::line(beat(0), 0.0),
            Step::new(beat(2), 1.0),
        ]])
        .unwrap();
    let mut player = Performance::new(&song)
        .in_loop(Loop::new(beat(0), beat(2)).unwrap())
        .unwrap();
    player.turn(&song, 0, 0.875, at(21_000)).unwrap();
    player.turn(&song, 0, 0.75, beat(1)).unwrap();
    player.release(&song, 0, at(30_000)).unwrap(); // beat 1¼, frame 27,000
    let captured = player.capture(&song, beat(4)).unwrap();
    let mut expected = vec![];
    for frame in 1..72_000_i32 {
        let f = frame % 36_000;
        let value = match frame {
            21_000 => 0.875,
            24_000 => 0.75,
            27_000 => 0.625,
            21_001..27_000 => continue,
            _ if f == 0 => 0.0,
            _ if frame % 64 != 0 => continue,
            _ if f < 24_000 => f64::from(f) / 48_000.0,
            _ => f64::from(f - 12_000) / 24_000.0,
        };
        expected.push((i64::from(frame), value));
    }
    for size in [63, 256, 1024, 36_000, 72_000] {
        assert_eq!(heard(&mut player.clone(), &song, 72_000, size), expected);
        assert_eq!(
            heard(&mut Performance::new(&captured), &captured, 72_000, size),
            expected
        );
    }
    for (frame, value) in [
        (22_000, 0.875),
        (25_000, 0.75),
        (30_000, 0.75),
        (48_000, 0.25),
    ] {
        let mut seek = player.picked_up(&[], &[Occurrence::new(frame)]);
        assert_eq!(heard(&mut seek, &song, frame + 1, 256), [(frame, value)]);
    }
}

#[test]
fn a_report_keeps_a_future_host_move_and_does_not_admit_a_late_request() {
    let song = sweep();
    let mut player = Performance::new(&song);
    player.turn(&song, 0, 0.625, at(3_000)).unwrap();
    let _prepared = heard(&mut player, &song, 2_400, 256);
    let at_input = Occurrence::new(273);
    assert_eq!(player.turn(&song, 0, 0.8, at(273)), Err(TurnError::TooLate));
    assert_eq!(
        player.observed(0, at_input, 0.7, None).unwrap(),
        Some(Occurrence::new(3_000))
    );
    assert_eq!(
        player.observed(0, at_input, 0.8, None).unwrap(),
        Some(Occurrence::new(3_000))
    );
    assert_eq!(player.held_control(0), Some(0.625));
    let take = player.capture(&song, at(4_000)).unwrap();
    assert_eq!(take.value_at(0, at(272)), Some(rising(272)));
    assert_eq!(take.value_at(0, at(273)), Some(0.8));
    assert_eq!(take.value_at(0, at(2_999)), Some(0.8));
    assert_eq!(take.value_at(0, at(3_000)), Some(0.625));
    let before = player.clone();
    assert_eq!(
        player.observed(0, at_input, f64::INFINITY, None),
        Err(TurnError::NotANumber)
    );
    assert_eq!(player, before);
}
