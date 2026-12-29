//! Marks are where nothing arrived. There are 10 frames in each point, so every place here
//! can be worked out in one's head.

use super::super::gaps::Mark;
use super::*;
use model::{ClipGain, SoundWindow};
use project::Gap;

/// A tenth of a second. How loud it is makes no difference.
fn sound() -> Sound {
    Sound::new(48_000, vec![[0.5; 2]; 4_800])
}

fn file(gaps: &[(u64, Option<u64>)]) -> project::Sound {
    let shape = (48_000, 4_800, 2);
    let mut file = project::Sound::new(std::path::Path::new("Vocal.wav"), "0f".repeat(32), shape);
    let gaps = gaps.iter().map(|&(from, frames)| Gap::new(from, frames));
    file.lost = gaps.collect();
    file
}

fn window(first: i64, end: i64, reverse: bool) -> SoundWindow {
    SoundWindow {
        gain: ClipGain::UNITY,
        map_rate: None,
        original: None,
        first,
        end,
        reverse,
        fade_in: 0,
        fade_out: 0,
    }
}

fn marks(source: Source<'_>, [from, to]: [i64; 2]) -> Vec<Mark> {
    #[expect(clippy::cast_precision_loss, reason = "a few hundred frames")]
    let width = (to - from) as f32 / 10.0;
    let piece = Piece {
        // Where it is among the others makes no difference.
        x: [7.0, 7.0 + width],
        frames: [from, to],
        source,
        band: Band::Full,
    };
    piece.marks()
}

/// One that is too narrow to go around it, in the middle of five points.
const fn line(left: f32) -> Mark {
    Mark {
        x: [left, left + 5.0],
        edges: None,
    }
}

const fn whole(left: f32, right: f32) -> Mark {
    Mark {
        x: [left, right],
        edges: Some([true; 2]),
    }
}

#[test]
fn a_mark_goes_around_the_silence() {
    let (sound, file) = (sound(), file(&[(200, Some(200)), (700, Some(100))]));
    let on = |window| Source::new(&sound, window).with(Some(&file));
    let both = [whole(20.0, 40.0), whole(70.0, 80.0)];
    assert_eq!(marks(on(None), [0, 1_000]), both);
    assert_eq!(marks(on(Some(window(0, 1_000, false))), [0, 1_000]), both);
    // Backwards the last frame, 999, is heard first.
    let turned = [whole(20.0, 30.0), whole(60.0, 80.0)];
    assert_eq!(marks(on(Some(window(0, 1_000, true))), [0, 1_000]), turned);
    // The window begins 100 frames later, and is shown from the 50th on.
    let later = [whole(5.0, 25.0), whole(55.0, 65.0)];
    assert_eq!(marks(on(Some(window(100, 1_000, false))), [50, 900]), later);
    // A file that has everything has no marks.
    assert_eq!(marks(Source::new(&sound, None), [0, 1_000]), []);
}

#[test]
fn a_gap_that_goes_on_past_the_piece_has_no_edge_there() {
    let (sound, file) = (sound(), file(&[(200, Some(200)), (700, Some(300))]));
    let source = Source::new(&sound, None).with(Some(&file));
    let cut = [
        Mark {
            x: [0.0, 10.0],
            edges: Some([false, true]),
        },
        Mark {
            x: [40.0, 50.0],
            edges: Some([true, false]),
        },
    ];
    assert_eq!(marks(source, [300, 800]), cut);
}

/// The outgoing sound had been heard for 100 frames when the ramp of 500 began.
#[test]
fn both_sides_of_a_crossfade_have_their_own_marks() {
    let (sound, file) = (sound(), file(&[(200, Some(100)), (650, Some(100))]));
    let incoming = SoundWindow {
        fade_in: 500,
        ..window(0, 4_800, false)
    };
    let old = Source::outgoing(&sound, Some(window(0, 4_800, false)), 100, incoming).unwrap();
    assert_eq!(marks(old.with(Some(&file)), [0, 500]), [whole(10.0, 20.0)]);
    let new = Source::new(&sound, Some(incoming)).incoming();
    assert_eq!(marks(new.with(Some(&file)), [0, 500]), [whole(20.0, 30.0)]);
}

#[test]
fn a_short_gap_can_be_seen_and_many_do_not_fill_the_screen() {
    let sound = sound();
    let short = file(&[(500, Some(10))]);
    let source = Source::new(&sound, None).with(Some(&short));
    assert_eq!(marks(source, [0, 1_000]), [line(48.0)]);
    // One frame in every two is gone.
    let gaps: Vec<_> = (0..2_000).map(|at| (at * 2, Some(1))).collect();
    let many = file(&gaps);
    let shown = marks(Source::new(&sound, None).with(Some(&many)), [0, 4_000]);
    assert!((60..=80).contains(&shown.len()), "{}", shown.len());
    let apart = shown.windows(2);
    let mut apart = apart.map(|two| two[1].x[0] - two[0].x[0]);
    assert!(apart.all(|apart| apart >= 5.0));
    let mut two = shown.windows(2);
    assert!(two.all(|two| two[0].x[1] <= two[1].x[0]));
}

#[test]
fn marks_do_not_cover_each_other() {
    let sound = sound();
    let marks = |gaps: &[_], part| {
        let file = file(gaps);
        marks(Source::new(&sound, None).with(Some(&file)), part)
    };
    // The line in the middle of 10 would reach up to 12.5, and the next one begins at 11.
    let two = [(95, Some(10)), (110, Some(190))];
    assert_eq!(marks(&two, [0, 1_000]), [whole(7.5, 30.0)]);
    // Two narrow ones beside each other: 3 points in the middle of 11.5, then of 15.5.
    let two = [(100, Some(30)), (140, Some(30))];
    assert_eq!(marks(&two, [0, 1_000]), [line(9.0), line(14.0)]);
    // One point is left of a wide one, and that still has its end.
    let end = Mark {
        x: [0.0, 1.0],
        edges: Some([false, true]),
    };
    assert_eq!(marks(&[(200, Some(200))], [390, 1_000]), [end]);
}

/// Nobody knows where in the rest of the file something is missing. Backwards that rest is
/// heard first.
#[test]
fn what_nobody_knows_has_no_mark_and_hides_no_other() {
    let (sound, file) = (sound(), file(&[(200, Some(200)), (700, None)]));
    for (reverse, at) in [(false, whole(20.0, 40.0)), (true, whole(60.0, 80.0))] {
        let source = Source::new(&sound, Some(window(0, 1_000, reverse)));
        assert_eq!(marks(source.with(Some(&file)), [0, 1_000]), [at]);
    }
}

#[test]
fn a_gap_and_its_mirror_move_with_the_anchor_between_them() {
    let studio = studio(false);
    let (sound, file) = (sound(), file(&[(250, Some(250)), (900, Some(100))]));
    let q = |n| Quarters::new(n, 24_000).expect("age in frames");
    let point = |(age, frame)| timing::Anchor {
        beat: q(age),
        frame,
    };
    let points = [(0, 0), (400, 500), (1000, 1000)].map(point);
    let follow = model::Follow {
        phase: None,
        fade_offset: Quarters::ZERO,
        id: 1,
        map: timing::BeatMap::new(48_000, points.into()).unwrap(),
        from: q(0),
        to: q(1000),
    };
    for reverse in [false, true] {
        let beat = follow
            .playing(studio.tempo_map().unwrap(), q(0), reverse)
            .unwrap();
        let mut w = window(0, 1000, reverse);
        w.map_rate = Some(48_000);
        let on = Source::new(&sound, Some(w))
            .with(Some(&file))
            .following(Some(beat), 0);
        let expected = if reverse {
            [whole(0.0, 12.0), whole(60.0, 80.0)]
        } else {
            [whole(20.0, 40.0), whole(88.0, 100.0)]
        };
        assert_eq!(marks(on, [0, 1_000]), expected);
    }
}
