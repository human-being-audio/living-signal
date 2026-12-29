//! Controls that are turned, and what a take has of that.

use model::{Performance, Song, SongError, Step, TurnError};
use timing::{Loop, Occurrence, ProjectFrame, Quarters};

use crate::{Dice, change_loop, loops::even_song, passes, q, song, steady};

pub(crate) fn step(at: Quarters, value: f64) -> Step {
    Step::new(at, value)
}

/// A song with one control and nothing else.
fn controlled(steps: Vec<Step>) -> Song {
    song(vec![])
        .with_controls(vec![steps])
        .expect("valid steps")
}

pub(crate) fn turned(performance: &mut Performance, song: &Song, end: i64) -> Vec<(i64, f64)> {
    let changes = performance
        .play_control(song, 0, Occurrence::new(end))
        .expect("it fits");
    changes
        .iter()
        .map(|&(frame, value)| (frame.get(), value))
        .collect()
}

#[test]
fn a_control_follows_its_lane_until_it_is_turned_by_hand() {
    let song = controlled(vec![
        step(q(0, 1), 0.5),
        step(q(2, 1), 1.0),
        step(q(4, 1), 0.25),
    ]);
    let mut performance = Performance::new(&song);
    performance.turn(&song, 0, 0.75, q(3, 1)).unwrap();
    // The lane would have moved to 0.25 at beat 4, but the hand still holds it.
    let changes = [(0, 0.5), (100, 1.0), (150, 0.75)];
    assert_eq!(turned(&mut performance, &song, 400), changes);
}

#[test]
fn a_control_that_does_not_change_sends_nothing() {
    let song = controlled(vec![
        step(q(0, 1), 0.0),
        step(q(1, 1), 1.0),
        step(q(2, 1), 1.0),
    ]);
    let mut performance = Performance::new(&song);
    performance.turn(&song, 0, 1.0, q(3, 1)).unwrap();
    assert_eq!(
        turned(&mut performance, &song, 400),
        [(50, 1.0)],
        "it starts at 0"
    );
}

#[test]
fn a_control_cannot_be_turned_in_the_past_or_to_nonsense() {
    let song = controlled(vec![]);
    let mut performance = Performance::new(&song);
    turned(&mut performance, &song, 51);
    assert_eq!(
        performance.turn(&song, 0, 1.0, q(1, 1)),
        Err(TurnError::TooLate)
    );
    assert_eq!(
        performance.turn(&song, 1, 1.0, q(2, 1)),
        Err(TurnError::NoSuchControl)
    );
    assert_eq!(
        performance.turn(&song, 0, f64::NAN, q(2, 1)),
        Err(TurnError::NotANumber)
    );
    assert_eq!(turned(&mut performance, &song, 400), []);
    let lane = song
        .clone()
        .with_controls(vec![vec![step(q(0, 1), f64::INFINITY)]]);
    assert_eq!(
        lane,
        Err(SongError::BadStep {
            control: 0,
            step: 0
        })
    );
}

#[test]
fn random_controls_follow_their_definition_and_survive_capture() {
    const FRAMES: i64 = 1_000;
    for seed in 1..=300 {
        let mut dice = Dice(seed);
        let steps: Vec<_> = (0..dice.below(8))
            .map(|_| {
                step(
                    dice.eighths(200),
                    f64::from(u8::try_from(dice.below(3)).unwrap()),
                )
            })
            .collect();
        let tempo = steady(100, 174);
        let song = Song::new(&tempo, vec![], vec![])
            .unwrap()
            .with_controls(vec![steps.clone()]);
        let song = song.unwrap();
        let looping = (seed % 2 == 0).then(|| {
            let start = dice.eighths(20);
            Loop::new(
                start,
                start.plus(q(2 + i64::from(dice.below(40)), 8)).unwrap(),
            )
            .unwrap()
        });
        let mut performance = Performance::new(&song);
        if let Some(looping) = looping {
            performance = performance.in_loop(looping).unwrap();
        }
        let (mut changes, mut turns, mut frame) = (vec![], vec![], 0);
        let mut loops = vec![];
        while frame < FRAMES {
            frame = (frame + 1 + i64::from(dice.below(90))).min(FRAMES);
            changes.extend(turned(&mut performance, &song, frame));
            if seed % 3 > 0 && dice.below(5) == 0 {
                let from = frame + i64::from(dice.below(90));
                change_loop(&mut performance, &mut loops, &mut dice, from);
            }
            if dice.below(6) == 0 {
                let now = tempo
                    .quarters_at(ProjectFrame::new(frame))
                    .whole_steps(q(1, 8))
                    .unwrap();
                let at = q(now + 1 + i64::from(dice.below(9)), 8);
                let value = f64::from(u8::try_from(dice.below(3)).unwrap());
                performance.turn(&song, 0, value, at).unwrap();
                let from = tempo.frame_at(at).unwrap().get();
                turns.retain(|&(turned, _)| turned < from);
                turns.push((from, value));
            }
        }
        // The last turn holds. Before any, the last step at or before the beat.
        let at = |position| tempo.frame_at(position).unwrap().get();
        let passes = passes(&tempo, looping, &loops, FRAMES);
        let expected = (0..FRAMES).zip(passes).map(|(frame, (_, repeated))| {
            if let Some(&(_, value)) = turns.iter().rev().find(|&&(from, _)| from <= frame) {
                return value;
            }
            let begun = steps
                .iter()
                .filter(|step| at(step.at.plus(repeated).unwrap()) <= frame);
            let last = begun
                .enumerate()
                .max_by(|(i, a), (j, b)| (a.at, i).cmp(&(b.at, j)));
            last.map_or(0.0, |(_, step)| step.value)
        });
        let held = |changes: &[(i64, f64)]| -> Vec<f64> {
            let mut value = 0.0;
            let mut changes = changes.iter().peekable();
            let after = |frame| {
                while let Some(&(_, new)) = changes.next_if(|&&(at, _)| at == frame) {
                    assert!(
                        new.to_bits() != f64::to_bits(value),
                        "seed {seed}: no change"
                    );
                    value = new;
                }
                value
            };
            (0..FRAMES).map(after).collect()
        };
        assert_eq!(held(&changes), expected.collect::<Vec<_>>(), "seed {seed}");
        let end = tempo.quarters_at(ProjectFrame::new(FRAMES));
        let captured = performance.capture(&song, end).unwrap();
        let replay = turned(&mut Performance::new(&captured), &captured, FRAMES);
        assert_eq!(replay, changes, "seed {seed}: replay");
    }
}

#[test]
fn a_captured_control_holds_what_was_turned_and_then_goes_back_to_its_lane() {
    let lane = vec![step(q(0, 1), 0.5), step(q(4, 1), 1.0), step(q(8, 1), 0.25)];
    let song = controlled(lane.clone());
    let mut performance = Performance::new(&song);
    performance.turn(&song, 0, 0.6, q(2, 1)).unwrap();
    performance.turn(&song, 0, 0.75, q(2, 1)).unwrap();
    let captured = |until| {
        performance
            .capture(&song, until)
            .unwrap()
            .control(0)
            .to_vec()
    };
    let written = [
        step(q(0, 1), 0.5),
        step(q(2, 1), 0.75),
        step(q(6, 1), 1.0),
        step(q(8, 1), 0.25),
    ];
    assert_eq!(captured(q(6, 1)), written);
    assert_eq!(
        captured(q(8, 1)),
        [written[0].clone(), written[1].clone(), written[3].clone()],
        "one step at beat 8"
    );
    assert_eq!(captured(q(2, 1)), lane, "nothing was turned before beat 2");
}

#[test]
fn a_control_can_be_turned_on_the_very_next_frame() {
    let song = controlled(vec![]);
    let mut performance = Performance::new(&song);
    turned(&mut performance, &song, 50);
    assert_eq!(performance.control_played_to(0), Occurrence::new(50));
    performance.turn(&song, 0, 1.0, q(1, 1)).unwrap();
    assert_eq!(turned(&mut performance, &song, 100), [(50, 1.0)]);
}

#[test]
fn each_take_has_the_control_as_it_was_on_that_pass() {
    let lane = vec![step(q(5, 1), 1.0), step(q(7, 1), 0.0), step(q(9, 1), 0.5)];
    let song = controlled(lane.clone());
    let looping = Loop::new(q(4, 1), q(8, 1)).unwrap();
    let mut performance = Performance::new(&song).in_loop(looping).unwrap();
    // Beat 10 as played is beat 6 of the song, the second time round.
    performance.turn(&song, 0, 2.0, q(10, 1)).unwrap();
    let takes = performance.takes(&song, q(16, 1)).unwrap();
    let lanes: Vec<_> = takes
        .iter()
        .map(|take| take.song.control(0).to_vec())
        .collect();
    let after = [step(q(8, 1), 0.0), step(q(9, 1), 0.5)];
    let second = [&[step(q(5, 1), 1.0), step(q(6, 1), 2.0)], &after[..]].concat();
    let third = [&[step(q(4, 1), 2.0)], &after[..]].concat();
    assert_eq!(lanes, [lane, second, third]);
}

#[test]
fn random_control_takes_follow_the_pass_they_came_from() {
    for seed in 1..=200 {
        let mut dice = Dice(seed);
        let value = |dice: &mut Dice| f64::from(u8::try_from(dice.below(4)).unwrap());
        let steps = (0..dice.below(8)).map(|_| {
            let at = dice.eighths(100);
            step(at, value(&mut dice))
        });
        let steps: Vec<_> = steps.collect();
        let song = even_song(vec![]).with_controls(vec![steps]).unwrap();
        let start = dice.eighths(20);
        let end = start.plus(q(4 + i64::from(dice.below(40)), 8)).unwrap();
        let mut performance = Performance::new(&song)
            .in_loop(Loop::new(start, end).unwrap())
            .unwrap();
        for _ in 0..dice.below(4) {
            let (at, value) = (dice.eighths(160), value(&mut dice));
            performance.turn(&song, 0, value, at).unwrap();
        }
        let held = |changes: Vec<(i64, f64)>, frame: i64| {
            changes
                .iter()
                .rev()
                .find(|&&(at, _)| at <= frame)
                .map_or(0.0, |&(_, value)| value)
        };
        let passes = performance.takes(&song, q(20, 1)).unwrap();
        let live = turned(&mut performance, &song, 20 * 48);
        let frame = |position| song.tempo().frame_at(position).unwrap().get();
        for take in passes {
            let shift = take.pass * (frame(end) - frame(start));
            let replay = turned(&mut Performance::new(&take.song), &take.song, 40 * 48);
            let from = if take.pass == 0 { 0 } else { frame(start) };
            for at in from..frame(end).min(20 * 48 - shift) {
                let (written, played) = (held(replay.clone(), at), held(live.clone(), at + shift));
                assert_eq!(
                    written, played,
                    "seed {seed}, pass {}, frame {at}",
                    take.pass
                );
            }
            // Outside the pass, it is the lane it always was.
            let original = turned(&mut Performance::new(&song), &song, 40 * 48);
            for at in (0..from).chain(frame(end)..40 * 48) {
                assert_eq!(
                    held(replay.clone(), at),
                    held(original.clone(), at),
                    "seed {seed}"
                );
            }
        }
    }
}
