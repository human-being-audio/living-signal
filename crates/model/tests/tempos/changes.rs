//! Tempos that change while a song is performed, and what is written down of that.

use model::{
    Action, CannotFollow, NoteEvent, Performance, Placement, Scene, Song, SongError, Step,
};
use timing::{Latency, Loop, Meter, MeterMap, Pulse, TempoPoint};

use crate::{at, clip, hold, launch, map, meters, placed, play_all, q, ramp};

fn quiet(pulse: Pulse) -> Song {
    let clips = vec![clip(q(1, 1), &[(q(0, 1), q(1, 4), 36)])];
    Song::new(pulse, clips, vec![vec![placed(0, 0, 32)]]).expect("valid")
}

/// At 100 frames a second a beat is 50 frames at 120, and 25 at 240.
#[test]
fn what_waits_for_a_beat_still_waits_for_it_when_the_tempo_changes() {
    let song = quiet(map(100, &[hold(q(0, 1), 120)]).into());
    let mut performance = Performance::new(&song);
    play_all(&mut performance, &song, 90);
    let scene = Scene(vec![launch(0)]);
    performance.commit(&song, &scene, q(8, 1)).unwrap();
    assert_eq!(performance.queued(0).unwrap().frame, at(400));

    let tempo = map(100, &[hold(q(0, 1), 120), hold(q(6, 1), 240)]);
    performance.change_tempo(at(100), &tempo).unwrap();
    let queued = performance.queued(0).unwrap();
    assert_eq!((queued.at, queued.frame), (q(8, 1), at(350)));
    let after = quiet(tempo.into());
    performance.follow(&song, &after, at(0)).unwrap();
    let frames = play_all(&mut performance, &after, 425)[0].clone();
    let starts = frames.iter().filter_map(|&(frame, event)| {
        let is_start = matches!(event, NoteEvent::On { .. });
        is_start.then_some(frame.get())
    });
    let beats = [100, 150, 200, 250, 300, 325, 350, 375, 400];
    assert_eq!(starts.collect::<Vec<_>>(), beats);
}

#[test]
fn a_tempo_that_has_been_played_cannot_change() {
    let before = quiet(map(100, &[hold(q(0, 1), 120), ramp(q(8, 1), 120)]).into());
    let with = |points: &[TempoPoint]| map(100, points);
    let mut performance = Performance::new(&before);
    play_all(&mut performance, &before, 200);
    let untouched = performance.clone();
    let mut change = |from, points: &[TempoPoint]| {
        let changed = performance.change_tempo(at(from), &with(points));
        (changed, performance == untouched)
    };
    let refused = (Err(CannotFollow), true);
    let faster = [hold(q(0, 1), 121), ramp(q(8, 1), 120)];
    assert_eq!(change(200, &faster), refused, "that is what it goes at");
    let sudden = [hold(q(0, 1), 120), hold(q(3, 1), 90), ramp(q(8, 1), 120)];
    assert_eq!(change(200, &sudden), refused, "beat 3 was at 150");
    let later = [hold(q(0, 1), 120), hold(q(5, 1), 90)];
    assert_eq!(change(199, &later), refused, "a frame was played already");
    assert_eq!(change(200, &later), (Ok(()), false));
    // Another song at another tempo still can't be followed.
    let mut performance = untouched.clone();
    let after = quiet(with(&later).into());
    assert_eq!(
        performance.follow(&before, &after, at(0)),
        Err(CannotFollow)
    );
    assert_eq!(performance, untouched);
}

#[test]
fn a_loop_in_a_ramp_can_be_taken_but_not_written_out() {
    let song = quiet(map(100, &[ramp(q(0, 1), 120), hold(q(16, 1), 240)]).into());
    let performance = |start, end| {
        let looping = Loop::new(q(start, 1), q(end, 1)).unwrap();
        let mut performance = Performance::new(&song).in_loop(looping).unwrap();
        performance
            .commit(&song, &Scene(vec![Action::Stop]), q(end + 1, 1))
            .unwrap();
        performance
    };
    for (start, end) in [(4, 16), (0, 12), (4, 12)] {
        let performance = performance(start, end);
        let until = q(end + 2, 1);
        let written = performance.capture(&song, until);
        assert_eq!(written, Err(SongError::LoopInRamp), "{start} to {end}");
        let take = performance.take(&song, until).unwrap();
        assert_eq!(take.pulse(), song.pulse());
        assert_ne!(take.track(0), song.track(0));
    }
    // All of the ramp is as good as none.
    let written = performance(0, 16).capture(&song, q(40, 1)).unwrap();
    let up = |beat| [ramp(q(beat, 1), 120), hold(q(beat + 16, 1), 240)];
    let points = [up(0), up(16), up(32)].concat();
    assert_eq!(written.tempo().points(), points);
}

/// Bars of 4/4 up to beat 8, and then of 7/8: beats 8, 11.5, 15 and so on.
#[test]
fn what_is_played_by_hand_is_kept_in_the_bars_of_the_song() {
    let pulse = |changes| Pulse {
        tempo: map(100, &[hold(q(0, 1), 120)]),
        meters: meters(changes),
    };
    let sevens = &[(0, 4, 4), (2, 7, 8)];
    let empty = |pulse| {
        let song = quiet(pulse);
        Song::new(song.pulse().clone(), song.clips().to_vec(), vec![vec![]]).unwrap()
    };
    // A beat is 50 frames, so this is from beat 12 to 12.4, and from 5 to 5.4.
    let song = empty(pulse(sevens));
    let mut performance = Performance::new(&song);
    for (frame, event) in [
        (250, NoteEvent::on(60)),
        (270, NoteEvent::off(60)),
        (600, NoteEvent::on(62)),
        (620, NoteEvent::off(62)),
    ] {
        performance.press(0, at(frame), Latency::ZERO, event);
    }
    let captured = performance.capture(&song, q(20, 1)).unwrap();
    let found = |song: &Song| -> Vec<_> {
        let placed = song.track(0).iter();
        let clip = |placed: &Placement| song.clip(placed.clip).unwrap().length();
        placed
            .map(|placed| (placed.at, placed.length, clip(placed)))
            .collect()
    };
    let bars = [(q(4, 1), q(4, 1), q(4, 1)), (q(23, 2), q(7, 2), q(7, 2))];
    assert_eq!(found(&captured), bars);
    assert_eq!(captured.meters(), song.meters());

    // Round and round from beat 8 to 15: the bar of beat 19.2 begins at 18.5.
    let looping = Loop::new(q(8, 1), q(15, 1)).unwrap();
    let mut performance = Performance::new(&song).in_loop(looping).unwrap();
    for (frame, event) in [(960, NoteEvent::on(60)), (970, NoteEvent::off(60))] {
        performance.press(0, at(frame), Latency::ZERO, event);
    }
    let captured = performance.capture(&song, q(30, 1)).unwrap();
    assert_eq!(found(&captured), [(q(37, 2), q(7, 2), q(7, 2))]);
    let take = performance.take(&song, q(23, 1)).unwrap();
    assert_eq!(found(&take), [(q(23, 2), q(7, 2), q(7, 2))]);
}

#[test]
fn the_bars_of_a_loop_are_written_out_with_it() {
    let pulse = Pulse {
        tempo: map(100, &[hold(q(0, 1), 120)]),
        // Bars at 0, 4, 8, 11.5, 15, 18, 21 and so on.
        meters: meters(&[(0, 4, 4), (2, 7, 8), (4, 3, 4)]),
    };
    let song = quiet(pulse);
    let written = |start, end, until: i64| {
        let looping = Loop::new(start, end).unwrap();
        let performance = Performance::new(&song).in_loop(looping).unwrap();
        performance
            .capture(&song, q(until, 1))
            .unwrap()
            .meters()
            .clone()
    };
    // Bars 1 to 4 again and again, which are 4/4, 7/8, 7/8 and 3/4.
    let round = [
        (0, 4, 4),
        (2, 7, 8),
        (4, 3, 4),
        (5, 4, 4),
        (6, 7, 8),
        (8, 3, 4),
        (9, 4, 4),
        (10, 7, 8),
        (12, 3, 4),
    ];
    assert_eq!(written(q(4, 1), q(18, 1), 40), meters(&round));
    // Inside a bar there is no line to come back to.
    assert_eq!(&written(q(5, 1), q(18, 1), 40), song.meters());
}

#[test]
fn a_control_steps_and_is_turned_on_its_beat_at_any_tempo() {
    let tempo = map(
        100,
        &[hold(q(0, 1), 120), ramp(q(4, 1), 60), hold(q(8, 1), 180)],
    );
    let step = |beat, value| Step::new(q(beat, 1), value);
    let song = Song::new(&tempo, vec![], vec![]).unwrap();
    let song = song.with_controls(vec![vec![step(4, 0.25), step(6, 0.5), step(8, 1.0)]]);
    let song = song.unwrap();
    let mut performance = Performance::new(&song);
    performance.turn(&song, 0, 0.75, q(9, 1)).unwrap();
    let played = performance.play_control(&song, 0, at(1_000)).unwrap();
    // The ramp takes 200 frames, for 4 beats at 120 on average. It has done two of them
    // when t + t² / 2 = 2 for t seconds, which is after √5 − 1, or 123.6 frames.
    let frames = [(200, 0.25), (324, 0.5), (400, 1.0), (434, 0.75)];
    assert_eq!(played, frames.map(|(frame, value)| (at(frame), value)));
}

/// A line is straight over the beats. So where the tempo changes it bends in time,
/// and still ends on the beat of the next step.
#[test]
fn a_line_goes_along_with_the_beats_while_the_tempo_changes() {
    let tempo = map(
        100,
        &[hold(q(0, 1), 120), ramp(q(4, 1), 60), hold(q(8, 1), 180)],
    );
    let lane = vec![Step::line(q(4, 1), 1.0), Step::new(q(8, 1), 5.0)];
    let song = Song::new(&tempo, vec![], vec![]).unwrap();
    let song = song.with_controls(vec![lane]).unwrap();
    let play = |performance: Performance| {
        let mut performance = performance;
        let played = performance.play_control(&song, 0, at(700)).unwrap();
        let played = played.into_iter();
        played.map(|(frame, value)| (frame.get(), value)).collect()
    };
    // The ramp begins on frame 200 and does t + t² / 2 beats in t seconds.
    let along = |frame: i64| {
        let seconds = f64::from(i32::try_from(frame - 200).unwrap()) / 100.0;
        1.0 + seconds + seconds * seconds / 2.0
    };
    let same = |played: &[(i64, f64)], frames: &[i64]| {
        let expected = frames.iter().map(|&frame| (frame, along(frame)));
        let near = |(one, other): (&(i64, f64), (i64, f64))| {
            one.0 == other.0 && (one.1 - other.1).abs() < 1e-9
        };
        assert!(
            played.len() == frames.len() && played.iter().zip(expected).all(near),
            "{played:?}"
        );
    };
    let played: Vec<_> = play(Performance::new(&song));
    same(&played, &[200, 256, 320, 384, 400]);
    // Round and round from beat 6, which comes 123.6 frames after beat 4.
    let looping = Loop::new(q(6, 1), q(8, 1)).unwrap();
    let played: Vec<_> = play(Performance::new(&song).in_loop(looping).unwrap());
    same(&played[..4], &[200, 256, 320, 384]);
    // The next pass begins on frame 400, a little after the beat.
    assert_eq!(played[4].0, 400);
    assert!((played[4].1 - 3.0).abs() < 0.03, "{played:?}");
    assert_eq!(played[5].0, 448);
    assert!((played[5].1 - along(324 + 48)).abs() < 0.03, "{played:?}");
}

#[test]
fn a_song_at_rest_stays_at_the_tempo_of_its_place() {
    let pulse = Pulse {
        tempo: map(100, &[ramp(q(0, 1), 60), hold(q(8, 1), 180)]),
        meters: meters(&[(0, 4, 4), (2, 7, 8)]),
    };
    let song = quiet(pulse);
    let rest = |beat| song.at_rest(&[], song.pulse().resting_at(q(beat, 1)).unwrap());
    let speed = rest(3).tempo().points()[0].speed;
    let rest = rest(9);
    let frames = [0, 5_000].map(|frame| rest.tempo().speed_at(timing::ProjectFrame::new(frame)));
    assert_eq!(frames, [q(180, 1); 2]);
    assert_eq!(rest.meters(), &MeterMap::from(Meter::new(7, 8).unwrap()));
    // Halfway up in time it goes at 120, which is after 3 beats of the 8.
    assert_eq!(speed, q(120, 1));
}

/// The first and last maps are the same. Only the middle pass changes,
/// twice, before going back to one steady speed at the seam.
#[test]
fn each_pass_keeps_all_the_tempo_changes_that_were_heard_on_it() {
    let start = hold(q(0, 1), 120);
    let faster = hold(q(2, 1), 240);
    let slower = hold(q(3, 1), 60);
    let song = quiet(map(48_000, &[start]).into());
    let looping = Loop::new(q(1, 1), q(4, 1)).unwrap();
    let mut live = Performance::new(&song).in_loop(looping).unwrap();
    live.change_tempo(at(100_000), &map(48_000, &[start, faster]))
        .unwrap();
    live.change_tempo(at(124_000), &map(48_000, &[start, faster, slower]))
        .unwrap();
    live.change_tempo(at(180_000), song.tempo()).unwrap();
    // First pass 4 × 24,000. Second 24,000 + 12,000 + 48,000.
    // Third 3 × 24,000. The ten-quarter performance ends at 252,000.
    let written = live.capture(&song, q(10, 1)).unwrap();
    let mut replay = Performance::new(&written);
    let notes = replay.play(&written, 0, at(252_000)).unwrap().notes;
    let starts = notes
        .into_iter()
        .filter_map(|(frame, event)| matches!(event, NoteEvent::On { .. }).then_some(frame.get()));
    assert_eq!(
        starts.collect::<Vec<_>>(),
        [
            0, 24_000, 48_000, 72_000, 96_000, 120_000, 132_000, 180_000, 204_000, 228_000
        ]
    );
    assert_eq!(written.tempo().frame_at(q(10, 1)).unwrap().get(), 252_000);
}

/// A ramp still reaches the first of the two points at the old loop end,
/// even if the second pass no longer has that ramp.
#[test]
fn an_earlier_pass_keeps_the_target_of_its_ramp() {
    let start = hold(q(0, 1), 120);
    let points = [
        start,
        ramp(q(2, 1), 120),
        hold(q(4, 1), 240),
        hold(q(4, 1), 60),
    ];
    let before = quiet(map(48_000, &points).into());
    let after = quiet(map(48_000, &[start]).into());
    let looping = Loop::new(q(0, 1), q(4, 1)).unwrap();
    let mut live = Performance::new(&before).in_loop(looping).unwrap();
    live.change_tempo(at(87_000), after.tempo()).unwrap();
    live.follow(&before, &after, at(0)).unwrap();
    let written = live.capture(&after, q(8, 1)).unwrap();
    // Two beats at 120 BPM and two at a mean of 180, then four at 120.
    let frame = |beat| written.tempo().frame_at(q(beat, 1)).unwrap().get();
    assert_eq!(
        [frame(2), frame(4), frame(5), frame(8)],
        [48_000, 80_000, 104_000, 176_000]
    );
}

#[test]
fn a_flat_ramp_cannot_start_aiming_at_the_next_pass() {
    let points = [hold(q(0, 1), 120), ramp(q(2, 1), 240), hold(q(6, 1), 240)];
    let song = quiet(map(48_000, &points).into());
    let looping = Loop::new(q(0, 1), q(4, 1)).unwrap();
    let live = Performance::new(&song).in_loop(looping).unwrap();
    let written = live.capture(&song, q(8, 1)).unwrap();
    // Each pass is two beats at 120, then two at 240.
    let frame = |beat| written.tempo().frame_at(q(beat, 1)).unwrap().get();
    assert_eq!([frame(4), frame(8)], [72_000, 144_000]);
}

#[test]
fn a_later_edit_cannot_hide_a_loop_that_cut_an_earlier_ramp() {
    let start = hold(q(0, 1), 120);
    let points = [start, ramp(q(2, 1), 120), hold(q(6, 1), 240)];
    let before = quiet(map(48_000, &points).into());
    let after = quiet(map(48_000, &[start]).into());
    let looping = Loop::new(q(0, 1), q(4, 1)).unwrap();
    let mut live = Performance::new(&before).in_loop(looping).unwrap();
    live.change_tempo(at(100_000), after.tempo()).unwrap();
    live.follow(&before, &after, at(0)).unwrap();
    assert_eq!(
        live.capture(&after, q(8, 1)).unwrap_err(),
        SongError::LoopInRamp
    );
}

/// Beat 2 is frame 100. Its neighbors are 50 frames per beat before it,
/// and 25 after. The new input begins on tape frame 105 in both cases.
#[test]
fn a_nudged_input_switch_uses_the_speed_on_each_side_of_the_change() {
    let tempo = map(100, &[hold(q(0, 1), 120), hold(q(2, 1), 240)]);
    let song = Song::new(tempo, vec![], vec![vec![]]).unwrap();
    for (frames, switched) in [(10, q(19, 10)), (-10, q(13, 5))] {
        let mut live = Performance::new(&song);
        let offset = timing::Nudge::new(frames);
        live.record_nudged(0, 71, at(0), offset);
        live.record_nudged(0, 72, at(105), offset);
        let take = live.take(&song, q(3, 1)).unwrap();
        let placed = &take.track(0)[0];
        let [first, second] = take.clip(placed.clip).unwrap().cuts() else {
            panic!("both inputs belong to the bar");
        };
        assert_eq!((first.sound, second.sound, second.from), (71, 72, 105));
        assert_eq!(placed.at.plus(second.at).unwrap(), switched);
    }
}
