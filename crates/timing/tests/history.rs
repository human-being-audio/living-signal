use timing::{
    HistoryError, Loop, Moment, Occurrence, OutOfRange, ProjectFrame, Quarters, Route, Tempo,
    TempoMap, Transport, TransportHistory,
};

fn steady(tempo: Tempo) -> TempoMap {
    TempoMap::steady(tempo).expect("a playable tempo")
}

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

/// A quarter note on every frame, so that beats and frames read the same.
fn plain() -> Tempo {
    Tempo::new(1, 60, 1).expect("a real tempo")
}

fn cycle(start: i64, end: i64) -> Loop {
    Loop::new(q(start, 1), q(end, 1)).expect("valid in these tests")
}

fn recorded(
    from: i64,
    looping: impl Into<Option<Loop>>,
    capacity: usize,
    to: i64,
) -> TransportHistory {
    let start = Occurrence::new(0);
    let mut history =
        TransportHistory::new(start, q(from, 1), steady(plain()), looping.into(), capacity)
            .expect("valid in these tests");
    history
        .record_to(Occurrence::new(to))
        .expect("valid in these tests");
    history
}

fn rolling(position: i64, pass: u64) -> Transport {
    Transport::Rolling(Moment {
        position: q(position, 1),
        pass,
    })
}

#[test]
fn a_late_input_still_hears_the_previous_pass() {
    let history = recorded(0, cycle(0, 48_000), 4, 48_300);
    assert_eq!(
        history.at(Occurrence::new(48_010 - 257)),
        Ok(rolling(47_753, 0))
    );
    assert_eq!(history.at(Occurrence::new(48_257 - 257)), Ok(rolling(0, 1)));
}

#[test]
fn every_loop_matches_a_playhead_stepped_one_frame_at_a_time() {
    for (start, end) in (0..5).flat_map(|s| (s + 1..7).map(move |e| (s, e))) {
        for from in 0..8 {
            let history = recorded(from, cycle(start, end), 64, 40);
            let (mut playhead, mut pass) = (from, 0);
            for q in 0..40 {
                assert_eq!(history.at(Occurrence::new(q)), Ok(rolling(playhead, pass)));
                playhead += 1;
                if playhead == end {
                    (playhead, pass) = (start, pass + 1);
                }
            }
        }
    }
}

#[test]
fn recording_in_small_steps_changes_nothing() {
    let whole = recorded(2, cycle(1, 4), 32, 30);
    let mut stepped = recorded(2, cycle(1, 4), 32, 0);
    for q in 1..=30 {
        stepped.record_to(Occurrence::new(q)).unwrap();
    }
    assert_eq!(stepped, whole);
}

#[test]
fn a_range_is_cut_exactly_where_the_song_position_jumps() {
    let history = recorded(0, cycle(0, 48_000), 4, 48_300);
    let pieces: Vec<_> = history
        .pieces(Occurrence::new(47_999), 128)
        .map(|piece| piece.map(|p| (p.offset, p.len, p.transport)))
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        pieces,
        [(0, 1, rolling(47_999, 0)), (1, 127, rolling(0, 1))]
    );
}

#[test]
fn a_range_longer_than_the_loop_is_cut_at_every_pass() {
    let history = recorded(0, cycle(0, 3), 8, 10);
    let lengths: Vec<u32> = history
        .pieces(Occurrence::new(1), 8)
        .map(|piece| piece.unwrap().len)
        .collect();
    assert_eq!(lengths, [2, 3, 3]);
}

#[test]
fn the_transport_is_stopped_before_it_starts() {
    let history = recorded(0, None, 1, 10);
    assert_eq!(history.at(Occurrence::new(-1)), Ok(Transport::Stopped));
    let pieces: Vec<_> = history
        .pieces(Occurrence::new(-2), 5)
        .map(|piece| piece.map(|p| (p.offset, p.len, p.transport)))
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(pieces, [(0, 2, Transport::Stopped), (2, 3, rolling(0, 0))]);
}

#[test]
fn asking_past_the_recording_is_an_error() {
    let history = recorded(0, None, 1, 10);
    assert_eq!(history.at(Occurrence::new(9)), Ok(rolling(9, 0)));
    assert_eq!(
        history.at(Occurrence::new(10)),
        Err(HistoryError::NotRecorded)
    );
    let last = history.pieces(Occurrence::new(8), 4).last();
    assert_eq!(last, Some(Err(HistoryError::NotRecorded)));
}

#[test]
fn forgotten_time_is_an_error_not_silence() {
    let mut history = recorded(0, cycle(0, 4), 8, 12);
    history.forget_before(Occurrence::new(8));
    assert_eq!(history.at(Occurrence::new(7)), Err(HistoryError::Forgotten));
    assert_eq!(
        history.at(Occurrence::new(-1)),
        Err(HistoryError::Forgotten)
    );
    assert_eq!(history.at(Occurrence::new(8)), Ok(rolling(0, 2)));
}

#[test]
fn forgetting_keeps_whatever_is_still_in_use() {
    let mut history = recorded(0, cycle(0, 4), 8, 12);
    history.forget_before(Occurrence::new(6));
    assert_eq!(history.at(Occurrence::new(6)), Ok(rolling(2, 1)));
}

#[test]
fn a_full_history_refuses_to_grow_until_something_is_forgotten() {
    let mut history = recorded(0, cycle(0, 4), 2, 8);
    assert_eq!(
        history.record_to(Occurrence::new(9)),
        Err(HistoryError::Full)
    );
    history.forget_before(Occurrence::new(4));
    assert_eq!(history.record_to(Occurrence::new(9)), Ok(()));
}

#[test]
fn a_loop_has_to_contain_something() {
    assert_eq!(Loop::new(q(5, 1), q(5, 1)), None);
    assert_eq!(Loop::new(q(5, 1), q(4, 1)), None);
    let blink = Loop::new(q(0, 1), q(1, 2));
    let refused = TransportHistory::new(
        Occurrence::new(0),
        Quarters::ZERO,
        steady(plain()),
        blink,
        8,
    );
    assert_eq!(refused, Err(OutOfRange), "shorter than a frame");
}

#[test]
fn a_loop_knows_its_shortest_pass() {
    let tempo = Tempo::new(48_000, 174, 1).unwrap();
    let bars = |bars: i64| {
        Loop::new(Quarters::ZERO, q(4 * bars, 1))
            .unwrap()
            .shortest_pass(tempo)
    };
    assert_eq!([1, 2, 29].map(bars), [66_206, 132_413, 1_920_000]);
}

#[test]
fn a_loop_that_ends_between_frames_never_drifts_from_the_tempo() {
    let tempo = Tempo::new(48_000, 174, 1).unwrap();
    let looping = Loop::new(q(8, 1), q(12, 1));
    let start = Occurrence::new(0);
    let mut history = TransportHistory::new(start, q(8, 1), steady(tempo), looping, 2).unwrap();
    for pass in 1..=3_000_u64 {
        // The first frame at or after the exact beat, however many bars in.
        let bars = q(4 * i64::try_from(pass).unwrap(), 1);
        let first = tempo.frame_at(bars).unwrap().get();
        history.record_to(Occurrence::new(first + 1)).unwrap();
        let Ok(Transport::Rolling(last)) = history.at(Occurrence::new(first - 1)) else {
            panic!("pass {pass} has no last frame");
        };
        let Ok(Transport::Rolling(moment)) = history.at(Occurrence::new(first)) else {
            panic!("pass {pass} has no first frame");
        };
        assert_eq!((last.pass, moment.pass), (pass - 1, pass));
        let into = moment.position.minus(q(8, 1)).unwrap();
        assert!(into >= Quarters::ZERO && into < tempo.quarters_at(ProjectFrame::new(1)));
        history.forget_before(Occurrence::new(first));
    }
}

#[test]
fn every_position_in_any_loop_is_the_exact_beat() {
    // 3.7 frames to a quarter, so that almost nothing lands on a frame.
    let tempo = Tempo::new(37, 600, 1).unwrap();
    for (start, len, from) in
        (0..6).flat_map(|s| (3..12).flat_map(move |l| (0..9).map(move |f| (s, l, f))))
    {
        let (from, start, len) = (q(from, 3), q(start, 4), q(len, 5));
        let end = start.plus(len).unwrap();
        let looping = Loop::new(start, end);
        let begun = Occurrence::new(5);
        let mut history = TransportHistory::new(begun, from, steady(tempo), looping, 200).unwrap();
        history.record_to(Occurrence::new(80)).unwrap();
        for occurrence in 5..80 {
            let since = tempo.quarters_at(ProjectFrame::new(occurrence - 5));
            let (mut position, mut pass) = (from.plus(since).unwrap(), 0);
            while from < end && position >= end {
                (position, pass) = (position.minus(len).unwrap(), pass + 1);
            }
            let expected = Transport::Rolling(Moment { position, pass });
            assert_eq!(history.at(Occurrence::new(occurrence)), Ok(expected));
        }
    }
}

#[test]
fn a_history_can_start_far_into_a_loop() {
    for capacity in [1, 2, 3] {
        let start = Occurrence::new(0);
        let looping = Some(cycle(0, 4));
        let mut history =
            TransportHistory::new(start, Quarters::ZERO, steady(plain()), looping, capacity)
                .unwrap();
        history.forget_before(Occurrence::new(4_001));
        history.record_to(Occurrence::new(4_004)).unwrap();
        assert_eq!(history.at(Occurrence::new(4_001)), Ok(rolling(1, 1_000)));
        assert_eq!(
            history.at(Occurrence::new(4_000)),
            Err(HistoryError::Forgotten)
        );
        // What is still kept is never given up for more.
        let more = history.record_to(Occurrence::new(4_005));
        assert_eq!(
            more,
            if capacity == 1 {
                Err(HistoryError::Full)
            } else {
                Ok(())
            }
        );
        assert_eq!(history.at(Occurrence::new(4_003)), Ok(rolling(3, 1_000)));
    }
}

/// Numbers that look random and are the same every time.
struct Dice(u64);

impl Dice {
    fn below(&mut self, end: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        u32::try_from(self.0 % u64::from(end)).expect("below a small number")
    }

    fn looping(&mut self) -> Option<Loop> {
        let start = q(self.below(24).into(), 4);
        let length = q(i64::from(4 + self.below(20)), 5);
        let end = start.plus(length).expect("it is small");
        Loop::new(start, end).filter(|_| self.below(4) > 0)
    }
}

/// Whatever is changed and whenever, both agree with a playhead that is moved a
/// frame at a time and only looks at where it is.
#[test]
fn a_loop_can_change_while_it_plays() {
    const FRAMES: i64 = 120;
    // 3.7 frames to a quarter, so that almost nothing lands on a frame.
    let tempo = Tempo::new(37, 600, 1).unwrap();
    let beat = |frame| tempo.quarters_at(ProjectFrame::new(frame));
    let mut wraps = 0;
    for seed in 1..=2_000 {
        let mut dice = Dice(seed);
        let first = dice.looping();
        let mut changes: Vec<_> = (0..dice.below(5))
            .map(|_| (i64::from(dice.below(100)), dice.looping()))
            .collect();
        changes.sort_by_key(|&(frame, _)| frame);
        let mut route = Route::new(steady(tempo), first).unwrap();
        for &(frame, looping) in &changes {
            route.change(Occurrence::new(frame), looping).unwrap();
        }
        let last = changes.last().map_or(first, |&(_, looping)| looping);
        assert_eq!((route.first(), route.looping()), (first, last));

        let begun = Occurrence::new(5);
        let mut history =
            TransportHistory::new(begun, Quarters::ZERO, steady(tempo), first, 200).unwrap();
        let mut left = changes.iter().peekable();
        let mut returns = vec![];
        let (mut looping, mut repeated, mut pass) = (first, Quarters::ZERO, 0);
        for frame in 0..FRAMES {
            let place = |repeated| beat(frame).minus(repeated).unwrap();
            while let Some(on) = looping.filter(|on| place(repeated) >= on.end()) {
                returns.push(on);
                repeated = repeated.plus(on.length().unwrap()).unwrap();
                pass += 1;
            }
            let played = Occurrence::new(frame + 5);
            while let Some(&(_, next)) = left.next_if(|(at, _)| *at == frame) {
                looping = next.filter(|next| place(repeated) < next.end());
                history.change(played, next).unwrap();
            }
            history.record_to(Occurrence::new(frame + 6)).unwrap();
            let position = place(repeated);
            let moment = Transport::Rolling(Moment { position, pass });
            assert_eq!(history.at(played), Ok(moment), "seed {seed}, {frame}");
            let number = route.pass_at(beat(frame)).unwrap();
            assert_eq!(u64::try_from(number), Ok(pass), "seed {seed}, {frame}");
            assert_eq!(route.place(beat(frame)), Ok(position));
            let earlier = returns
                .iter()
                .filter(|r| r.start() <= position && position < r.end())
                .count();
            assert_eq!(
                route.visits(beat(frame)),
                Ok(i64::try_from(earlier).unwrap()),
                "seed {seed}, frame {frame}"
            );
            let around = route.pass(number).unwrap();
            assert!(around.from.is_none_or(|from| from <= beat(frame)));
            assert!(around.to.is_none_or(|to| to > beat(frame)));
        }
        wraps += pass;
        // Each pass ends exactly where the next begins, and only the last is
        // open.
        for number in 0..i64::try_from(pass).unwrap() {
            let [one, next] = [number, number + 1].map(|number| route.pass(number).unwrap());
            assert!(one.to.is_some());
            assert_eq!(one.to, next.from, "seed {seed}, pass {number}");
        }
    }
    assert!(wraps > 4_000, "only {wraps}");
}

#[test]
fn a_change_that_comes_too_late_is_refused() {
    let mut history = recorded(0, cycle(0, 4), 8, 10);
    let late = history.change(Occurrence::new(9), None);
    assert_eq!(late, Err(HistoryError::Late));
    assert_eq!(history.change(Occurrence::new(10), None), Ok(()));
    history.record_to(Occurrence::new(40)).unwrap();
    assert_eq!(history.at(Occurrence::new(39)), Ok(rolling(31, 2)));
    let blink = Loop::new(q(50, 1), q(101, 2));
    let short = history.change(Occurrence::new(40), blink);
    assert_eq!(short, Err(HistoryError::OutOfRange));
}

#[test]
fn a_later_change_replaces_one_that_is_still_to_come() {
    let mut route = Route::new(steady(plain()), None).unwrap();
    assert!(route.is_straight());
    route
        .change(Occurrence::new(20), Some(cycle(0, 30)))
        .unwrap();
    route
        .change(Occurrence::new(10), Some(cycle(4, 12)))
        .unwrap();
    assert!(!route.is_straight());
    let changes: Vec<_> = route.changes().collect();
    assert_eq!(changes, [(Occurrence::new(10), Some(cycle(4, 12)))]);
    assert_eq!(route.place(q(31, 1)), Ok(q(7, 1)));
    // One that is behind the song is never reached.
    let mut route = Route::new(steady(plain()), None).unwrap();
    route
        .change(Occurrence::new(20), Some(cycle(4, 12)))
        .unwrap();
    assert!(route.is_straight());
    assert_eq!(route.looping(), Some(cycle(4, 12)));
}

#[test]
fn a_loop_that_ends_right_where_it_is_set_is_behind_the_song() {
    let at = Occurrence::new(12);
    let mut route = Route::new(steady(plain()), None).unwrap();
    route.change(at, Some(cycle(4, 12))).unwrap();
    assert_eq!(route.place(q(12, 1)), Ok(q(12, 1)));
    // The last change for a frame is the only one.
    route.change(at, Some(cycle(4, 13))).unwrap();
    assert_eq!(route.changes().count(), 1);
    assert_eq!(route.place(q(13, 1)), Ok(q(4, 1)));

    let mut history = recorded(0, None, 4, 12);
    history.change(at, Some(cycle(4, 12))).unwrap();
    history.record_to(Occurrence::new(20)).unwrap();
    assert_eq!(history.at(Occurrence::new(19)), Ok(rolling(19, 0)));
}

#[test]
fn a_history_of_one_pass_can_start_on_its_first_frame() {
    let mut history = recorded(0, cycle(0, 4), 1, 0);
    history.forget_before(Occurrence::new(400));
    history.record_to(Occurrence::new(404)).unwrap();
    assert_eq!(history.at(Occurrence::new(400)), Ok(rolling(0, 100)));
}

/// Up to the frame on which it stops, a playhead that is moved a frame at a time
/// says where it is. From there on it is nowhere.
#[test]
fn a_transport_that_stops_is_stopped_from_that_very_frame() {
    for (start, end) in [(0, 1), (0, 3), (2, 5), (4, 6)] {
        for stops in 0..20 {
            let mut history = recorded(1, cycle(start, end), 64, 0);
            history.stop(Occurrence::new(stops)).unwrap();
            let (mut playhead, mut pass, mut expected) = (1, 0, vec![]);
            for frame in 0..30 {
                history.record_to(Occurrence::new(frame + 1)).unwrap();
                let at = if frame < stops {
                    rolling(playhead, pass)
                } else {
                    Transport::Stopped
                };
                expected.push(at);
                playhead += 1;
                if playhead == end {
                    (playhead, pass) = (start, pass + 1);
                }
            }
            let at = (0..30).map(|frame| history.at(Occurrence::new(frame)).unwrap());
            assert_eq!(at.collect::<Vec<_>>(), expected, "stops at {stops}");
            // The same in pieces, and the last of them goes on for ever.
            let pieces = history.pieces(Occurrence::new(0), 30);
            let pieces: Vec<_> = pieces.map(Result::unwrap).collect();
            let mut next = 0;
            for piece in &pieces {
                assert_eq!(piece.offset, next);
                assert_eq!(piece.transport, expected[next as usize]);
                next += piece.len;
            }
            assert_eq!(next, 30);
            let last = pieces[pieces.len() - 1];
            assert_eq!(i64::from(last.offset), stops);
        }
    }
}

#[test]
fn a_transport_can_only_stop_where_nobody_has_been() {
    let mut history = recorded(0, cycle(0, 4), 2, 6);
    let late = history.stop(Occurrence::new(5));
    assert_eq!(late, Err(HistoryError::Late));
    history.stop(Occurrence::new(6)).unwrap();
    // It has room for two passes, and no more of them begin.
    history.record_to(Occurrence::new(1_000)).unwrap();
    assert_eq!(history.at(Occurrence::new(5)), Ok(rolling(1, 1)));
    let last = Occurrence::new(999);
    assert_eq!(history.at(last), Ok(Transport::Stopped));
    // It never rolls again, whatever else is asked of it.
    let end = Occurrence::new(1_000);
    history.stop(end).unwrap();
    history.change(end, Some(cycle(0, 2_000))).unwrap();
    history.record_to(Occurrence::new(1_010)).unwrap();
    assert_eq!(history.at(Occurrence::new(1_005)), Ok(Transport::Stopped));
    assert_eq!(history.at(last), Ok(Transport::Stopped));
}

#[test]
fn a_transport_that_stops_before_it_starts_never_rolls() {
    let mut history = recorded(0, cycle(0, 4), 1, 0);
    history.stop(Occurrence::new(i64::MIN)).unwrap();
    history.record_to(Occurrence::new(100)).unwrap();
    for frame in [-5, 0, 3, 4, 99] {
        let at = history.at(Occurrence::new(frame));
        assert_eq!(at, Ok(Transport::Stopped), "{frame}");
    }
}

#[test]
fn leaving_a_loop_does_not_reroll_the_rest_of_the_song() {
    let mut route = Route::new(steady(plain()), Some(cycle(4, 8))).unwrap();
    route.change(Occurrence::new(13), None).unwrap();
    for (beat, visits) in [(4, 0), (8, 1), (12, 2), (15, 2), (16, 0), (17, 0)] {
        assert_eq!(route.visits(q(beat, 1)), Ok(visits));
    }
    route
        .change(Occurrence::new(15), Some(cycle(6, 10)))
        .unwrap();
    for (beat, visits) in [(18, 3), (19, 3), (20, 1), (21, 1), (22, 4), (24, 2)] {
        assert_eq!(route.visits(q(beat, 1)), Ok(visits));
    }
    assert_eq!(route.visits(q(4_000_000_018, 1)), Ok(1_000_000_003));
}
