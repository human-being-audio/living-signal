//! What devices and plugins ask of a tempo besides beats and frames.

use timing::{Quarters, Tempo};

use crate::support::{Dice, at, hold, map, q, ramp, roughly};

#[test]
fn seconds_are_those_of_the_song_played_through_once() {
    // 120 for 4 beats, then up to 180 over 10 beats, then 60.
    let song = map(
        48_000,
        &[
            hold(q(0, 1), q(120, 1)),
            ramp(q(4, 1), q(120, 1)),
            hold(q(14, 1), q(180, 1)),
            hold(q(14, 1), q(60, 1)),
        ],
    );
    for (beat, seconds) in [
        (q(0, 1), 0.0),
        (q(3, 1), 1.5),
        (q(4, 1), 2.0),
        // Ten beats at 150 on average are 4 seconds, and half of those are 4.5 beats.
        (q(17, 2), 4.0),
        (q(14, 1), 6.0),
        (q(16, 1), 8.0),
    ] {
        let found = song.seconds_at(beat);
        assert!((found - seconds).abs() < 1e-9, "{beat:?}: {found}");
    }
    let mut checked = 0;
    for seed in 1..=500 {
        let mut dice = Dice(seed);
        let points = dice.points(8, 60);
        let song = map(44_100, &points);
        for _ in 0..20 {
            let beat = q(i64::from(dice.below(9_000)), 96);
            let (found, expected) = (song.seconds_at(beat), roughly(44_100, &points, beat));
            let away = (found - expected / 44_100.0).abs();
            assert!(away < 1e-6, "seed {seed}, {beat:?}: {away}");
            checked += 1;
        }
    }
    assert_eq!(checked, 10_000);
}

/// Plugins have always been told this, and nothing of it changes by a single bit.
#[test]
fn seconds_at_one_tempo_are_the_beats_at_that_speed() {
    let mut dice = Dice(11);
    for _ in 0..2_000 {
        let speed = dice.speed();
        let song = map(48_000, &[hold(Quarters::ZERO, speed)]);
        let beat = q(i64::from(dice.below(1 << 20)), 1 + dice.below(900));
        #[expect(clippy::cast_precision_loss, reason = "this is what it always was")]
        let number = |beat: Quarters| beat.ratio().0 as f64 / beat.ratio().1 as f64;
        let before = number(beat) * 60.0 / number(speed).max(1.0);
        assert_eq!(song.seconds_at(beat).to_bits(), before.to_bits());
    }
}

#[test]
fn a_length_in_beats_is_as_many_frames_as_it_has_at_the_speed_there() {
    let mut dice = Dice(7);
    for _ in 0..2_000 {
        let rate = [44_100, 48_000, 192_000][dice.below(3) as usize];
        let (from, to) = (dice.speed(), dice.speed());
        let music = q(i64::from(1 + dice.below(900)), 1 + dice.below(60));
        let song = map(rate, &[ramp(q(0, 1), from), hold(q(40, 1), to)]);
        let long = |speed| {
            let tempo = Tempo::at_speed(rate, speed).unwrap();
            tempo.frame_at(music).unwrap().get()
        };
        let end = song.frame_at(q(40, 1)).unwrap();
        let steady = song.stretch_at(end);
        assert!(steady.is_steady());
        for frame in [end.get(), end.get() + 77] {
            assert_eq!(steady.frames_for(music, at(frame)), Ok(long(to)));
        }
        let ramp = song.stretch_at(at(0));
        assert_eq!(ramp.is_steady(), from == to);
        for _ in 0..3 {
            let frame = at(dice.below_long(end.get()));
            let speed = song.speed_at(frame);
            assert_eq!(ramp.frames_for(music, frame), Ok(long(speed)));
        }
        assert_eq!(song.slowest(), from.min(to));
    }
}
