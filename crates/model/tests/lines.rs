//! Lanes whose steps go in a line to the next, and lanes that only a device
//! knows the start of.

use model::{Performance, Song, Step};
use timing::{Loop, Occurrence, Quarters, Tempo, TempoMap};

/// A beat is 480 frames.
const BEAT: i64 = 480;

/// A line is followed this often, in frames of the song.
const GRID: i64 = 64;

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn song(steps: Vec<Step>) -> Song {
    let tempo = Tempo::new(4_800, 600, 1).expect("a tempo");
    let tempo = TempoMap::steady(tempo).expect("a playable one");
    let song = Song::new(tempo, vec![], vec![]).expect("nothing can be wrong");
    song.with_controls(vec![steps]).expect("valid steps")
}

/// Everything that is sent up to a frame, in blocks of some lengths.
fn sent(performance: &mut Performance, song: &Song, end: i64, block: i64) -> Vec<(i64, f64)> {
    let (mut changes, mut to) = (vec![], performance.control_played_to(0).get());
    while to < end {
        to = (to + block).min(end);
        let more = performance.play_control(song, 0, Occurrence::new(to));
        changes.extend(more.expect("it fits"));
    }
    changes
        .iter()
        .map(|&(at, value)| (at.get(), value))
        .collect()
}

fn near(one: f64, other: f64) -> bool {
    (one - other).abs() < 1e-12
}

#[track_caller]
fn assert_near(is: &[(i64, f64)], expected: &[(i64, f64)]) {
    let same = |(a, b): (&(i64, f64), &(i64, f64))| a.0 == b.0 && near(a.1, b.1);
    let same = is.len() == expected.len() && is.iter().zip(expected).all(same);
    assert!(same, "{is:?} is not {expected:?}");
}

#[test]
fn a_line_is_followed_on_the_same_frames_whatever_the_blocks_are() {
    // From 0.5 to 1.5 in two beats, and back at once.
    let song = song(vec![
        Step::line(q(0, 1), 0.5),
        Step::new(q(2, 1), 1.5),
        Step::new(q(3, 1), 0.25),
    ]);
    let along = |frame: i64| {
        (
            frame,
            0.5 + f64::from(i32::try_from(frame).unwrap()) / 960.0,
        )
    };
    let mut expected: Vec<_> = (0..960).step_by(64).map(along).collect();
    assert_eq!(expected.len(), 15);
    expected.extend([(960, 1.5), (1_440, 0.25)]);
    for block in [1, 63, 64, 65, 480, 5_000] {
        let mut performance = Performance::new(&song);
        assert_near(&sent(&mut performance, &song, 2_000, block), &expected);
    }
    for (at, value) in [
        (q(1, 1), 1.0),
        (q(1, 2), 0.75),
        (q(5, 2), 1.5),
        (q(9, 1), 0.25),
    ] {
        assert!(near(song.value_at(0, at).unwrap(), value), "{at:?}");
    }
}

#[test]
fn the_first_of_two_steps_on_a_beat_ends_a_line_and_the_last_holds() {
    let song = song(vec![
        Step::line(q(0, 1), 0.0),
        Step::new(q(1, 1), 1.0),
        Step::new(q(1, 1), 0.5),
    ]);
    let changes = sent(&mut Performance::new(&song), &song, 1_000, 100);
    let last_before = changes.iter().rfind(|(at, _)| *at < BEAT).unwrap();
    assert!(near(last_before.1, 448.0 / 480.0), "it goes to 1");
    assert_eq!(changes.last(), Some(&(480, 0.5)));
}

#[test]
fn a_line_that_goes_nowhere_sends_nothing() {
    let song = song(vec![Step::line(q(0, 1), 0.5), Step::line(q(4, 1), 0.5)]);
    let changes = sent(&mut Performance::new(&song), &song, 9_000, 480);
    assert_eq!(changes, [(0, 0.5)], "and a last one has nowhere to go");
}

#[test]
fn a_song_picked_up_in_the_middle_of_a_line_starts_there() {
    let song = song(vec![Step::line(q(0, 1), 0.0), Step::new(q(4, 1), 1.0)]);
    let picked_up = |from: i64| {
        let performance = Performance::new(&song);
        let mut performance = performance.picked_up(&[], &[Occurrence::new(from)]);
        sent(&mut performance, &song, 2_000, 100)
    };
    let changes = picked_up(100);
    assert!(near(changes[0].1, 100.0 / 1_920.0), "{changes:?}");
    assert_eq!((changes[0].0, changes[1].0), (100, 128), "then on its grid");
    // From there on it is as if it had been there from the start.
    let whole = sent(&mut Performance::new(&song), &song, 2_000, 100);
    let rest: Vec<_> = whole.into_iter().filter(|(at, _)| *at > 100).collect();
    assert_near(&changes[1..], &rest);
}

#[test]
fn a_line_begins_again_with_each_pass_of_a_loop() {
    // The loop leaves the line at 3/4 of it, and comes in at 1/4.
    let song = song(vec![Step::line(q(0, 1), 0.0), Step::new(q(4, 1), 1.0)]);
    let looping = Loop::new(q(1, 1), q(3, 1)).unwrap();
    let mut performance = Performance::new(&song).in_loop(looping).unwrap();
    let changes = sent(&mut performance, &song, 5 * BEAT, 97);
    // It is at 0 to begin with, and that needs no words.
    let at = |frame: i64| {
        let last = changes.iter().rfind(|(at, _)| *at <= frame);
        last.map_or(0.0, |last| last.1)
    };
    let share = |frame: i64| f64::from(i32::try_from(frame).unwrap()) / 1_920.0;
    for frame in 0..5 * BEAT {
        let place = if frame < 3 * BEAT {
            frame
        } else {
            frame - 2 * BEAT
        };
        // The value is where the line was on the last frame of the grid.
        let since = if frame >= 3 * BEAT {
            (frame % GRID).min(frame - 3 * BEAT)
        } else {
            frame % GRID
        };
        assert!(near(at(frame), share(place - since)), "frame {frame}");
    }
}

/// A surviving part of the original straight line from 0 to 1.
fn piece(at: u32, value: f64, length: u32) -> Step {
    let at = Quarters::whole(at);
    let original = model::SourceLine {
        offset: at,
        length: Quarters::whole(length),
        from: 0.0,
        to: 1.0,
    };
    Step {
        source_line: Some(original.into()),
        ..Step::line(at, value)
    }
}

#[test]
fn a_hand_takes_over_in_the_middle_of_a_line_and_a_take_has_both() {
    let song = song(vec![
        Step::line(q(0, 1), 0.0),
        Step::line(q(4, 1), 1.0),
        Step::new(q(8, 1), 0.0),
    ]);
    let mut performance = Performance::new(&song);
    performance.turn(&song, 0, 0.9, q(1, 1)).unwrap();
    let played = sent(&mut performance, &song, 8 * BEAT, 100);
    assert_eq!(
        played.last(),
        Some(&(480, 0.9)),
        "it holds what the hand said"
    );
    // Captured up to beat 2. After that the lane goes on where it is by then.
    let take = performance.capture(&song, q(2, 1)).unwrap();
    let expected = [
        piece(0, 0.0, 4),
        Step::new(q(1, 1), 0.25),
        Step::new(q(1, 1), 0.9),
        piece(2, 0.5, 4),
        Step::line(q(4, 1), 1.0),
        Step::new(q(8, 1), 0.0),
    ];
    assert_eq!(take.control(0), expected);
    let again = sent(&mut Performance::new(&take), &take, 2 * BEAT, 77);
    let before: Vec<_> = played
        .into_iter()
        .filter(|(at, _)| *at < 2 * BEAT)
        .collect();
    assert_near(&again, &before);
}

#[test]
fn each_take_of_a_loop_has_the_lines_that_were_played() {
    let song = song(vec![Step::line(q(0, 1), 0.0), Step::new(q(8, 1), 1.0)]);
    let looping = Loop::new(q(2, 1), q(6, 1)).unwrap();
    let mut performance = Performance::new(&song).in_loop(looping).unwrap();
    // In the middle of the second pass, which is beat 4 of the song.
    performance.turn(&song, 0, 0.1, q(8, 1)).unwrap();
    let takes = performance.takes(&song, q(14, 1)).unwrap();
    let lanes: Vec<_> = takes
        .iter()
        .map(|take| take.song.control(0).to_vec())
        .collect();
    assert_eq!(lanes[0], song.control(0));
    let second = [
        piece(0, 0.0, 8),
        Step::new(q(4, 1), 0.5),
        Step::new(q(4, 1), 0.1),
        piece(6, 0.75, 8),
        Step::new(q(8, 1), 1.0),
    ];
    assert_eq!(lanes[1], second);
    let third = [
        piece(0, 0.0, 8),
        Step::new(q(2, 1), 0.25),
        Step::new(q(2, 1), 0.1),
        piece(6, 0.75, 8),
        Step::new(q(8, 1), 1.0),
    ];
    assert_eq!(lanes[2], third);
}

/// Nobody but a plugin knows where its settings are before anyone turns them.
#[test]
fn what_nobody_knows_the_start_of_is_left_alone_until_its_first_step() {
    let unknown = |steps| song(steps).without_starts(|control| control == 0);
    let empty = unknown(vec![]);
    let mut performance = Performance::new(&empty);
    assert_eq!(performance.sent(0), None);
    assert_eq!(sent(&mut performance, &empty, 9_000, 480), []);
    assert_eq!(empty.value_at(0, q(3, 1)), None);

    // 0 is a value like any other.
    let late = unknown(vec![Step::new(q(2, 1), 0.0), Step::new(q(3, 1), 0.0)]);
    let mut performance = Performance::new(&late);
    assert_eq!(sent(&mut performance, &late, 9_000, 480), [(960, 0.0)]);
    assert_eq!(performance.sent(0), Some(0.0));
    // One of our own is at 0 already.
    let known = song(vec![Step::new(q(2, 1), 0.0)]);
    assert_eq!(sent(&mut Performance::new(&known), &known, 9_000, 480), []);

    // Coming back to before the first step says nothing either.
    let late = unknown(vec![Step::new(q(2, 1), 0.5)]);
    let looping = Loop::new(q(1, 1), q(3, 1)).unwrap();
    let mut performance = Performance::new(&late).in_loop(looping).unwrap();
    assert_eq!(sent(&mut performance, &late, 9_000, 480), [(960, 0.5)]);
    // And what is captured is as unknown as what it came from.
    let take = Performance::new(&late).capture(&late, q(4, 1)).unwrap();
    assert_eq!(take.value_at(0, q(0, 1)), None);
    assert_eq!(
        late.at_rest(&[None], late.pulse().clone())
            .value_at(0, q(0, 1)),
        None
    );
    assert_eq!(
        late.at_rest(&[Some(0.0)], late.pulse().clone())
            .value_at(0, q(0, 1)),
        Some(0.0)
    );
}

/// At 480 frames per quarter, a 1-quarter loop ends between two ticks.
/// The first half of each pass has no instructions for the plugin.
fn late_line() -> (Song, Performance) {
    let lane = vec![
        Step::line(q(1, 2), 0.0),
        Step::new(q(1, 1), 1.0),
        Step::new(q(1, 1), -1.0),
    ];
    let song = song(lane).without_starts(|_| true);
    let region = Loop::new(q(0, 1), q(1, 1)).expect("one quarter");
    let live = Performance::new(&song)
        .in_loop(region)
        .expect("a playable loop");
    (song, live)
}

#[test]
fn the_late_line_holds_only_its_last_played_value_between_passes() {
    let (song, live) = late_line();
    let written = live.capture(&song, q(5, 2)).unwrap();
    let expected = [
        (240, 0.0),
        (256, 16.0 / 240.0),
        (320, 80.0 / 240.0),
        (384, 144.0 / 240.0),
        (448, 208.0 / 240.0),
        (720, 0.0),
        (768, 48.0 / 240.0),
        (832, 112.0 / 240.0),
        (896, 176.0 / 240.0),
    ];
    for block in [1, 32, 64, 97, 256, 480, 1024, 1200] {
        assert_eq!(sent(&mut live.clone(), &song, 1200, block), expected);
        let mut replay = Performance::new(&written);
        assert_eq!(sent(&mut replay, &written, 1200, block), expected);
    }
    assert_eq!(written.value_at(0, q(0, 1)), None);
    assert_eq!(written.value_at(0, q(1, 1)), Some(208.0 / 240.0));
    assert_eq!(written.value_at(0, q(2, 1)), Some(176.0 / 240.0));
}

#[test]
fn picking_up_before_the_first_point_of_a_pass_leaves_the_plugin_alone() {
    let (song, live) = late_line();
    for start in [480, 481, 600, 719] {
        let mut seek = live.picked_up(&[], &[Occurrence::new(start)]);
        assert_eq!(sent(&mut seek, &song, 720, 64), []);
        assert_eq!(seek.sent(0), None);
        assert_eq!(sent(&mut seek, &song, 721, 64), [(720, 0.0)]);
    }
    // Starting after the last grid tick sends the value at that frame.
    // The loop boundary must not replace it by the value on the grid.
    let mut seek = live.picked_up(&[], &[Occurrence::new(465)]);
    assert_eq!(sent(&mut seek, &song, 720, 64), [(465, 225.0 / 240.0)]);
}

#[test]
fn a_turn_at_or_after_the_end_of_a_late_line_wins_only_from_its_frame() {
    let (song, live) = late_line();
    for (at, frame) in [(q(1, 1), 480), (q(9, 8), 540)] {
        let mut played = live.clone();
        played.turn(&song, 0, 0.625, at).unwrap();
        let written = played.capture(&song, q(2, 1)).unwrap();
        let expected = [
            (240, 0.0),
            (256, 16.0 / 240.0),
            (320, 80.0 / 240.0),
            (384, 144.0 / 240.0),
            (448, 208.0 / 240.0),
            (frame, 0.625),
        ];
        for block in [32, 256, 1024] {
            assert_eq!(sent(&mut played.clone(), &song, 960, block), expected);
            let mut replay = Performance::new(&written);
            assert_eq!(sent(&mut replay, &written, 960, block), expected);
        }
    }
}

#[test]
fn nothing_from_a_late_line_that_only_reaches_the_next_pass_is_sent() {
    // The last two points in the pass both round up to frame 480.
    let almost = q(959, 960);
    let edge = q(1, 1);
    let region = Loop::new(q(0, 1), edge).unwrap();
    for first in [None, Some(Step::new(q(1, 2), 0.75))] {
        let mut steps = Vec::from_iter(first.clone());
        steps.extend([
            Step::new(almost, 0.5),
            Step::line(almost, 0.25),
            Step::new(edge, 1.0),
            Step::new(edge, 0.0),
        ]);
        let song = song(steps).without_starts(|_| true);
        let live = Performance::new(&song).in_loop(region).unwrap();
        let written = live.capture(&song, q(5, 2)).unwrap();
        let expected = if first.is_some() {
            vec![(240, 0.75)]
        } else {
            vec![]
        };
        for block in [32, 480, 1024] {
            assert_eq!(sent(&mut live.clone(), &song, 1200, block), expected);
            assert_eq!(
                sent(&mut Performance::new(&written), &written, 1200, block),
                expected
            );
        }
    }
}

/// A control is known by its id and not by its place. So others can come and go
/// around it, and it plays on as if nothing had happened.
#[test]
fn controls_come_and_go_while_the_song_is_performed() {
    let with = |lanes: &[(u64, &[Step])]| {
        let steps = lanes.iter().map(|(_, steps)| steps.to_vec()).collect();
        let ids = lanes.iter().map(|&(id, _)| id).collect();
        let song = song(vec![]).with_controls(steps).unwrap();
        song.with_control_ids(ids).without_starts(|_| true)
    };
    let slow = [Step::line(q(0, 1), 0.0), Step::new(q(16, 1), 1.0)];
    let quick = [Step::line(q(0, 1), 5.0), Step::new(q(8, 1), 9.0)];
    let one = with(&[(70, &slow)]);
    let two = with(&[(20, &quick), (70, &slow)]);
    let other = with(&[(20, &quick)]);
    let all = |performance: &mut Performance, song: &Song, control: usize, end: i64| {
        let more = performance.play_control(song, control, Occurrence::new(end));
        let more = more.unwrap().into_iter();
        more.map(|(at, value)| (at.get(), value))
            .collect::<Vec<_>>()
    };
    let alone = |song: &Song, control| all(&mut Performance::new(song), song, control, 4_000);

    let mut performance = Performance::new(&one);
    let mut heard = all(&mut performance, &one, 0, 1_000);
    performance.follow(&one, &two, Occurrence::new(0)).unwrap();
    assert_eq!(performance.sent(1), heard.last().map(|last| last.1));
    // It comes in where it is by then, and goes on with its own frames.
    let begins = all(&mut performance, &two, 0, 2_000);
    assert_eq!(begins[0].0, 1_000);
    assert!(near(begins[0].1, 5.0 + 4.0 * 1_000.0 / (8.0 * 480.0)));
    let whole = alone(&two, 0);
    let rest = whole.iter().filter(|(at, _)| (1_001..2_000).contains(at));
    assert_eq!(begins[1..], rest.copied().collect::<Vec<_>>());
    heard.extend(all(&mut performance, &two, 1, 2_000));
    // A hand on one of them stays with it, wherever it goes.
    performance.turn(&two, 0, 7.5, q(5, 1)).unwrap();
    performance
        .follow(&two, &other, Occurrence::new(0))
        .unwrap();
    let turned = all(&mut performance, &other, 0, 4_000);
    assert_eq!(turned.last(), Some(&(2_400, 7.5)));
    // Nothing is left out or said twice for the one that was there all along.
    let expected = alone(&one, 0).into_iter().filter(|(at, _)| *at < 2_000);
    assert_eq!(heard, expected.collect::<Vec<_>>());

    // A take has every lane by its id too.
    let take = performance.capture(&other, q(8, 1)).unwrap();
    assert_eq!(take.control_called(20), Some(0));
    assert_eq!(take.control_called(70), None);
    assert_eq!(take.control(0).last().map(|step| step.value), Some(9.0));
}

/// Whoever wrote the song, a device only ever hears of real numbers.
#[test]
fn a_line_between_the_furthest_numbers_there_are_stays_between_them() {
    let song = song(vec![
        Step::line(q(0, 1), f64::MAX),
        Step::line(q(4, 1), f64::MIN),
        Step::new(q(8, 1), f64::MAX),
    ]);
    let changes = sent(&mut Performance::new(&song), &song, 9_000, 480);
    assert!(changes.len() > 50);
    assert!(changes.iter().all(|(_, value)| value.is_finite()));
    let middle = song.value_at(0, q(2, 1)).unwrap();
    assert!(middle.abs() < 1e300, "{middle}");
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        u32::try_from(self.0 % u64::from(sides)).expect("less than a u32")
    }
}

/// Against the plainest definition: at a frame of the grid, or where anything
/// begins, the lane is worked out by itself. Between those it stays.
#[test]
fn random_lanes_follow_their_definition() {
    for seed in 1..=400 {
        let mut dice = Dice(seed);
        let steps = (0..dice.below(7)).map(|_| Step {
            at: q(dice.below(64).into(), 8),
            value: f64::from(dice.below(5)),
            line: dice.below(2) == 0,
            source_line: None,
        });
        let mut steps: Vec<_> = steps.collect();
        let song = song(steps.clone());
        steps.sort_by_key(|step| step.at);
        // An eighth of a beat is 60 frames.
        let frame = |at: Quarters| {
            let (top, bottom) = at.ratio();
            i64::try_from(top * i128::from(BEAT) / bottom).expect("it is short")
        };
        let from = i64::from(dice.below(40)) * 60;
        let to = from + 480 + i64::from(dice.below(40)) * 60;
        let looping = Loop::new(q(from / 60, 8), q(to / 60, 8)).unwrap();
        let loops = dice.below(2) == 0;
        let mut performance = Performance::new(&song);
        if loops {
            performance = performance.in_loop(looping).unwrap();
        }
        let end = 9_000;
        let changes = sent(&mut performance, &song, end, 1 + i64::from(dice.below(700)));
        let place = |played: i64| {
            if loops && played >= to {
                from + (played - from) % (to - from)
            } else {
                played
            }
        };
        let value = |place: i64| {
            let last = steps.iter().rposition(|step| frame(step.at) <= place);
            let Some(last) = last else { return 0.0 };
            let step = &steps[last];
            match steps.get(last + 1).filter(|_| step.line) {
                Some(next) => {
                    let (a, b) = (frame(step.at), frame(next.at));
                    let share = |frames: i64| f64::from(i32::try_from(frames).unwrap());
                    step.value + (next.value - step.value) * share(place - a) / share(b - a)
                }
                None => step.value,
            }
        };
        let (mut now, mut at) = (0.0, changes.iter().peekable());
        let mut expected = 0.0;
        for played in 0..end {
            while let Some(&(_, new)) = at.next_if(|&&(at, _)| at == played) {
                now = new;
            }
            let here = place(played);
            let begins = steps.iter().any(|step| frame(step.at) == here);
            let comes_back = loops && here == from && played >= to;
            if played % GRID == 0 || begins || comes_back || played == 0 {
                expected = value(here);
            }
            assert!(
                near(now, expected),
                "seed {seed}, frame {played}: {now} {expected}"
            );
        }
    }
}

#[test]
fn a_late_point_can_be_heard_on_one_return_and_round_out_of_the_next() {
    // Each quarter takes 160,000/7 frames. A line begins 1/32,768 of
    // a quarter (about 0.698 frames) before beat 3, then jumps there.
    // Its start rounds up to 68,571, one frame before the first return.
    // At beats 5 and 7 both ends round to the return itself.
    let tempo = TempoMap::steady(Tempo::new(48_000, 126, 1).unwrap()).unwrap();
    let lane = vec![
        Step::line(q(98_303, 32_768), 0.125),
        Step::new(q(3, 1), 0.875),
        Step::new(q(3, 1), 0.0),
    ];
    let song = Song::new(tempo, vec![], vec![])
        .unwrap()
        .with_controls(vec![lane])
        .unwrap()
        .without_starts(|_| true);
    let live = Performance::new(&song)
        .in_loop(Loop::new(q(1, 1), q(3, 1)).unwrap())
        .unwrap();
    let written = live.capture(&song, q(8, 1)).unwrap();
    for block in [32, 256, 180_000] {
        let expected = [(68_571, 0.125)];
        assert_eq!(sent(&mut live.clone(), &song, 178_000, block), expected);
        assert_eq!(
            sent(&mut Performance::new(&written), &written, 178_000, block),
            expected
        );
        for start in [68_572, 114_285, 114_286, 159_999, 160_000] {
            let mut seek = live.picked_up(&[], &[Occurrence::new(start)]);
            assert_eq!(sent(&mut seek, &song, 178_000, block), []);
        }
    }
}

#[test]
fn at_stop_only_the_first_value_may_need_saying_twice() {
    let song = song(vec![Step::new(q(0, 1), 0.25)]).without_starts(|_| true);
    for start in [0.25, 0.75] {
        let mut live = Performance::new(&song);
        assert_eq!(sent(&mut live, &song, 256, 256), [(0, 0.25)]);
        let silent = song.at_rest(&[Some(start)], song.pulse().clone());
        let mut rest = live.at_rest(&silent);
        rest.turn(&silent, 0, start, q(1, 1)).unwrap();
        rest.turn(&silent, 0, 0.5, q(2, 1)).unwrap();
        // The first setting could still be in flight. Once we have sent
        // its replacement, the equal value at frame 480 is redundant.
        assert_eq!(
            sent(&mut rest, &silent, 1200, 256),
            [(256, start), (960, 0.5)]
        );
    }
}

#[test]
fn a_written_base_precedes_the_first_point_and_returns_on_a_loop() {
    let tempo = TempoMap::steady(Tempo::new(48_000, 120, 1).unwrap()).unwrap();
    let lane = vec![Step::new(q(2, 1), 350.0)];
    let song = Song::new(tempo, vec![], vec![])
        .unwrap()
        .with_controls(vec![lane])
        .unwrap();
    let looping = Loop::new(q(1, 1), q(3, 1)).unwrap();
    for base in [Some(700.0), Some(0.0), None] {
        let song = song.clone().with_bases(|_| base);
        let mut original = Performance::new(&song).in_loop(looping).unwrap();
        let take = original.capture(&song, q(5, 1)).unwrap();
        let expected = match base {
            Some(value) => vec![
                (0, value),
                (48_000, 350.0),
                (72_000, value),
                (96_000, 350.0),
            ],
            None => vec![(48_000, 350.0)],
        };
        assert_eq!(sent(&mut original, &song, 120_000, 257), expected);
        let mut replayed = Performance::new(&take);
        assert_eq!(sent(&mut replayed, &take, 120_000, 1_024), expected);
        assert_eq!(take.value_at(0, q(1, 1)), base);
    }
}

#[test]
fn a_known_base_and_a_point_on_one_frame_send_only_the_point() {
    for value in [0.0, 0.125, 0.75] {
        let song = song(vec![Step::new(q(0, 1), value)]).with_bases(|_| Some(0.125));
        let mut playing = Performance::new(&song);
        assert_eq!(sent(&mut playing, &song, 2_000, 129), [(0, value)]);
    }
}

#[test]
fn a_second_cut_reuses_the_original_line_on_both_sides_of_the_hand() {
    let start = Step::line(q(0, 1), 0.0);
    let end = Step::new(q(8, 1), 1.0);
    let original = song(vec![start, end]);
    let mut take = original.clone();
    for (from, to) in [(1470, 1763), (2117, 2394)] {
        let mut musician = Performance::new(&take);
        musician.turn(&take, 0, 0.875, q(from, 480)).unwrap();
        take = musician.capture(&take, q(to, 480)).unwrap();
    }

    let mut player = Performance::new(&take);
    let heard = sent(&mut player, &take, 3840, 103);
    for frame in (64..3840).step_by(64) {
        if (1470..1763).contains(&frame) || (2117..2394).contains(&frame) {
            continue;
        }
        let value = heard.iter().find(|&&(at, _)| at == frame).unwrap().1;
        // Evaluate the original 8-beat sweep directly, without a cut.
        let time = f64::from(i32::try_from(frame).unwrap()) / 480.0;
        assert_eq!(value.to_bits(), (time / 8.0).to_bits(), "at {frame}");
    }
    for frame in [1470, 2117] {
        assert!(heard.contains(&(frame, 0.875)));
    }
}

#[test]
fn picking_up_after_both_cuts_uses_the_original_position() {
    let whole = song(vec![Step::line(q(0, 1), 0.0), Step::new(q(8, 1), 1.0)]);
    let mut player = Performance::new(&whole);
    player.turn(&whole, 0, 0.9, q(1470, 480)).unwrap();
    let take = player.capture(&whole, q(1763, 480)).unwrap();
    // At zero it is already at its base. Compare every pickup
    // inside the surviving pieces, including off the 64-frame grid.
    let mut first = Performance::new(&take).picked_up(&[], &[Occurrence::new(0)]);
    assert_eq!(sent(&mut first, &take, 1, 256), []);
    for frame in (1..1470).chain(1763..3840) {
        let mut again = Performance::new(&take).picked_up(&[], &[Occurrence::new(frame)]);
        let heard = sent(&mut again, &take, frame + 1, 256);
        let original = f64::from(i32::try_from(frame).unwrap()) / 480.0 / 8.0;
        assert_eq!(heard, [(frame, original)]);
    }
}
