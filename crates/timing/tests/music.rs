use timing::{
    Grid, Latency, Loop, OutOfRange, ProjectFrame, Quarters, Reach, RenderFrame, Route, Tempo,
    TempoMap, commit_launch,
};

fn tempo(beats_per_minute: u32) -> Tempo {
    Tempo::new(48_000, beats_per_minute, 1).expect("valid in these tests")
}

fn quarters(count: i64) -> Quarters {
    Quarters::new(count, 1).expect("valid in these tests")
}

#[test]
fn thirteen_frames_into_the_bar_reads_the_exact_phase() {
    let phase = tempo(174).quarters_at(ProjectFrame::new(13)).phase();
    assert_eq!(phase, Quarters::new(377, 480_000).unwrap());
}

#[test]
fn phase_wraps_on_each_quarter_and_stays_positive_in_pre_roll() {
    let tempo = tempo(120);
    let phase = |frame| tempo.quarters_at(ProjectFrame::new(frame)).phase();
    assert_eq!(phase(24_000), quarters(0));
    assert_eq!(phase(30_000), Quarters::new(1, 4).unwrap());
    assert_eq!(phase(-6_000), Quarters::new(3, 4).unwrap());
}

#[test]
fn a_beat_between_frames_lands_on_the_next_one() {
    // One quarter at 174 BPM is 16,551.72 frames.
    assert_eq!(
        tempo(174).frame_at(quarters(1)),
        Ok(ProjectFrame::new(16_552))
    );
    assert_eq!(
        tempo(174).frame_at(quarters(-1)),
        Ok(ProjectFrame::new(-16_551))
    );
    assert_eq!(
        tempo(120).frame_at(quarters(1)),
        Ok(ProjectFrame::new(24_000))
    );
}

#[test]
fn no_beat_is_early_or_a_whole_frame_late() {
    let tempo = Tempo::new(44_100, 17_433, 100).unwrap();
    for beat in (-500..500).map(quarters) {
        let frame = tempo.frame_at(beat).unwrap();
        assert!(tempo.quarters_at(frame) >= beat);
        assert!(tempo.quarters_at(ProjectFrame::new(frame.get() - 1)) < beat);
    }
}

#[test]
fn beats_do_not_drift_over_a_thousand_minutes() {
    let frame = tempo(174).frame_at(quarters(174_000));
    assert_eq!(frame, Ok(ProjectFrame::new(2_880_000_000)));
}

#[test]
fn a_position_too_far_away_is_an_error() {
    assert_eq!(tempo(1).frame_at(quarters(i64::MAX)), Err(OutOfRange));
}

#[test]
fn a_tempo_needs_a_rate_and_a_speed() {
    assert_eq!(Tempo::new(0, 120, 1), None);
    assert_eq!(Tempo::new(48_000, 0, 1), None);
    assert_eq!(Tempo::new(48_000, 120, 0), None);
    assert_eq!(Quarters::new(1, 0), None);
}

fn reach(first_editable: i64, lead: u32) -> Reach {
    Reach {
        first_editable: RenderFrame::new(first_editable),
        lead: Latency::new(lead),
    }
}

fn route(beats_per_minute: u32, looping: Option<Loop>) -> Route {
    let map = TempoMap::steady(tempo(beats_per_minute)).expect("valid in these tests");
    Route::new(map, looping).expect("valid in these tests")
}

fn bars(route: &Route) -> Grid<'_> {
    Grid::new(RenderFrame::new(0), route, 4).expect("valid in these tests")
}

#[test]
fn a_scene_that_misses_the_bar_moves_to_the_next_one_together() {
    let paths = [reach(95_800, 0), reach(95_800, 257)];
    let launch = commit_launch(&paths, RenderFrame::new(96_000), bars(&route(120, None))).unwrap();
    assert_eq!(launch.earliest, Some(RenderFrame::new(96_057)));
    assert_eq!(launch.frame, RenderFrame::new(192_000));
    assert_eq!(launch.held_by, Some(1));
}

#[test]
fn the_deadline_is_exact_to_the_frame() {
    let launch = |editable| {
        let launch = commit_launch(
            &[reach(editable, 257)],
            RenderFrame::new(96_000),
            bars(&route(120, None)),
        );
        let launch = launch.unwrap();
        (launch.frame.get(), launch.held_by)
    };
    assert_eq!(launch(95_743), (96_000, None));
    assert_eq!(launch(95_744), (192_000, Some(0)));
}

#[test]
fn a_launch_never_lands_before_the_bar_that_was_asked_for() {
    let launch = commit_launch(
        &[reach(0, 0)],
        RenderFrame::new(96_001),
        bars(&route(120, None)),
    )
    .unwrap();
    assert_eq!(
        (launch.frame, launch.held_by),
        (RenderFrame::new(192_000), None)
    );
    let nothing = commit_launch(&[], RenderFrame::new(96_000), bars(&route(120, None))).unwrap();
    assert_eq!(
        (nothing.frame, nothing.earliest),
        (RenderFrame::new(96_000), None)
    );
}

#[test]
fn bars_that_fall_between_frames_do_not_drift() {
    // A bar at 174 BPM is 66,206.90 frames, so bar 29 is exactly 1,920,000.
    let commit = |frame| {
        commit_launch(&[], RenderFrame::new(frame), bars(&route(174, None)))
            .unwrap()
            .frame
            .get()
    };
    assert_eq!(commit(1), 66_207);
    assert_eq!(commit(66_207), 66_207);
    assert_eq!(commit(66_208), 132_414);
    assert_eq!(commit(1_920_000), 1_920_000);
}

#[test]
fn a_launch_past_the_end_of_time_is_an_error() {
    let launch = commit_launch(
        &[reach(i64::MAX, 1)],
        RenderFrame::new(0),
        bars(&route(120, None)),
    );
    assert_eq!(launch, Err(OutOfRange));
}

#[test]
fn when_two_paths_are_equally_late_the_first_is_named() {
    let paths = [reach(0, 0), reach(95_800, 257), reach(95_800, 257)];
    let launch = commit_launch(&paths, RenderFrame::new(96_000), bars(&route(120, None))).unwrap();
    assert_eq!(launch.held_by, Some(1));
}

#[test]
fn positions_compare_as_the_fractions_they_are() {
    let all = || (-13..=13).flat_map(|top| (1..=9).map(move |bottom| (top, bottom)));
    for ((a, b), (c, d)) in all().flat_map(|x| all().map(move |y| (x, y))) {
        let order = Quarters::new(a, b)
            .unwrap()
            .cmp(&Quarters::new(c, d).unwrap());
        let crossed = (a * i64::from(d)).cmp(&(c * i64::from(b)));
        assert_eq!(order, crossed, "{a}/{b} against {c}/{d}");
    }
}

#[test]
fn positions_too_large_to_cross_multiply_still_compare() {
    let far = |frame| {
        Tempo::new(u32::MAX, u32::MAX - 1, u32::MAX)
            .unwrap()
            .quarters_at(ProjectFrame::new(frame))
    };
    assert!(far(i64::MAX - 1) < far(i64::MAX));
    assert!(far(i64::MIN) < far(i64::MIN + 1));
}

#[test]
fn beat_arithmetic_is_exact() {
    let q = |top, bottom| Quarters::new(top, bottom).unwrap();
    assert_eq!(q(1, 3).plus(q(1, 6)), Ok(q(1, 2)));
    assert_eq!(q(1, 3).minus(q(1, 2)), Ok(q(-1, 6)));
    assert_eq!(q(-2, 3).times(3), Ok(q(-2, 1)));
    assert_eq!(q(7, 2).whole_steps(q(1, 1)), Ok(3));
    assert_eq!(q(-1, 4).whole_steps(q(1, 2)), Ok(-1));
    assert_eq!(q(4, 1).whole_steps(q(4, 1)), Ok(1));
}

#[test]
fn beat_arithmetic_that_does_not_fit_is_an_error() {
    let huge = Quarters::new(i64::MAX, 1).unwrap().times(i64::MAX).unwrap();
    assert_eq!(huge.times(4), Err(OutOfRange));
    assert_eq!(huge.plus(huge).and_then(|q| q.plus(huge)), Err(OutOfRange));
    assert_eq!(huge.whole_steps(quarters(1)), Err(OutOfRange));
    assert_eq!(quarters(1).whole_steps(quarters(0)), Err(OutOfRange));
    assert_eq!(quarters(1).whole_steps(quarters(-1)), Err(OutOfRange));
}

#[test]
fn a_launch_knows_its_exact_beat_even_between_frames() {
    let route = route(174, None);
    let grid = Grid::new(RenderFrame::new(6_175), &route, 4).unwrap();
    let launch = commit_launch(&[], RenderFrame::new(6_176), grid).unwrap();
    assert_eq!(
        (launch.frame, launch.position),
        (RenderFrame::new(6_175 + 66_207), quarters(4))
    );
    let first = commit_launch(&[], RenderFrame::new(6_175), grid).unwrap();
    assert_eq!(first.position, quarters(0));
}

#[test]
fn a_change_that_should_not_wait_lands_on_the_first_frame_it_can() {
    let origin = RenderFrame::new(6_175);
    let route = route(174, None);
    let grid = Grid::every_frame(origin, &route);
    let launch = commit_launch(&[reach(1_000, 6_175)], RenderFrame::new(6_900), grid).unwrap();
    assert_eq!((launch.frame.get(), launch.held_by), (7_175, Some(0)));
    assert_eq!(
        launch.position,
        tempo(174).quarters_at(ProjectFrame::new(1_000))
    );
    assert_eq!(
        tempo(174).frame_at(launch.position),
        Ok(ProjectFrame::new(1_000))
    );
}

#[test]
fn a_tempo_remembers_its_sample_rate() {
    assert_eq!(tempo(174).sample_rate(), 48_000);
}

#[test]
fn launch_points_follow_the_bars_of_a_looping_song() {
    // Beats 4 to 11 repeat: bars at 4 and 8, and the loop itself at 11.
    let looping = Loop::new(quarters(4), quarters(11)).unwrap();
    let route = route(120, Some(looping));
    let grid = bars(&route);
    let next = |beat: i64| {
        let from = RenderFrame::new(beat * 24_000 + 1);
        commit_launch(&[], from, grid).unwrap().position
    };
    let played = [0, 3, 4, 7, 8, 10, 11, 15, 18].map(next);
    assert_eq!(played, [4, 4, 8, 8, 11, 11, 15, 18, 22].map(quarters));
}

#[test]
fn a_launch_point_between_frames_in_a_loop_belongs_to_the_next_frame() {
    let looping = Loop::new(quarters(0), quarters(4)).unwrap();
    let route = route(174, Some(looping));
    let grid = bars(&route);
    for bar in 1..200 {
        let position = quarters(4 * bar);
        let frame = RenderFrame::new(tempo(174).frame_at(position).unwrap().get());
        let launch = commit_launch(&[], frame, grid).unwrap();
        assert_eq!((launch.frame, launch.position), (frame, position));
        let after = RenderFrame::new(frame.get() + 1);
        assert_eq!(
            commit_launch(&[], after, grid).unwrap().position,
            quarters(4 * bar + 4)
        );
    }
}

#[test]
fn a_change_that_should_not_wait_ignores_the_loop() {
    let looping = Loop::new(quarters(0), quarters(4)).unwrap();
    let route = route(174, Some(looping));
    let grid = Grid::every_frame(RenderFrame::new(0), &route);
    let launch = commit_launch(&[], RenderFrame::new(70_001), grid).unwrap();
    assert_eq!(launch.frame, RenderFrame::new(70_001));
    assert_eq!(
        launch.position,
        tempo(174).quarters_at(ProjectFrame::new(70_001))
    );
}

#[test]
fn a_position_can_be_taken_apart_and_put_back_together() {
    for (top, bottom) in [
        (0, 1),
        (7, 4),
        (-29, 480_000),
        (i128::from(i64::MAX) * 3, 5),
    ] {
        let position = Quarters::from_ratio(top, bottom).unwrap();
        assert_eq!(position.ratio(), (top, bottom));
    }
    assert_eq!(Quarters::from_ratio(6, 8), Quarters::new(3, 4));
    assert_eq!(Quarters::from_ratio(1, 0), None);
    assert_eq!(Quarters::from_ratio(1, -2), None);
    assert_eq!(
        Quarters::from_ratio(i128::MIN, 1),
        None,
        "its negative would not fit"
    );
}

#[test]
fn a_tempo_has_the_same_speed_at_any_sample_rate() {
    let speed = Quarters::new(17_433, 100).unwrap();
    for rate in [8_000, 44_100, 48_000, 96_000] {
        let tempo = Tempo::at_speed(rate, speed).unwrap();
        assert_eq!((tempo.speed(), tempo.sample_rate()), (speed, rate));
    }
    assert_eq!(Tempo::at_speed(48_000, quarters(174)), Some(tempo(174)));
    assert_eq!(Tempo::at_speed(0, speed), None);
    assert_eq!(Tempo::at_speed(48_000, quarters(0)), None);
    assert_eq!(Tempo::at_speed(48_000, quarters(-1)), None);
}

/// The same by the plainest possible way, on numbers of every size.
#[test]
fn small_numbers_and_large_ones_count_the_same() {
    fn divisor(a: i128, b: i128) -> i128 {
        if b == 0 { a.abs() } else { divisor(b, a % b) }
    }
    let lowest = |top: i128, bottom: i128| {
        let by = divisor(top, bottom);
        (top / by, bottom / by)
    };
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut dice = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    // From a few to more than 64 bits, where the quick way ends.
    let mut number = |most: u32| {
        let wide = u128::from(dice()) << 64 | u128::from(dice());
        let bits = 1 + u32::try_from(dice() % u64::from(most)).unwrap();
        i128::try_from(wide >> (128 - bits)).unwrap()
    };
    for round in 0..200_000 {
        // Their products must fit, or there is nothing to compare.
        let most = [20, 40, 62][round % 3];
        let [top, other_top] = [(); 2].map(|()| {
            let number = number(most);
            if number % 3 == 0 { -number } else { number }
        });
        let [bottom, other_bottom] = [(); 2].map(|()| number(most).max(1));
        let a = Quarters::from_ratio(top, bottom).unwrap();
        let b = Quarters::from_ratio(other_top, other_bottom).unwrap();
        assert_eq!(a.ratio(), lowest(top, bottom));
        let (left, right) = (top * other_bottom, other_top * bottom);
        let whole = bottom * other_bottom;
        assert_eq!(a.plus(b).unwrap().ratio(), lowest(left + right, whole));
        assert_eq!(a.minus(b).unwrap().ratio(), lowest(left - right, whole));
        assert_eq!(a.cmp(&b), left.cmp(&right), "{a:?} {b:?}");
        assert_eq!(a.phase().ratio(), lowest(top.rem_euclid(bottom), bottom));
        if other_top > 0 {
            let steps = i64::try_from(left.div_euclid(right));
            assert_eq!(a.whole_steps(b).ok(), steps.ok());
        }
    }
    // Where 64 bits end, exactly.
    for edge in [i128::from(i64::MAX), i128::from(u64::MAX), 1 << 64] {
        for top in [edge - 1, edge, edge + 1, 1 - edge, -edge, -1 - edge] {
            for bottom in [1, 2, 3, edge - 1, edge, edge + 1] {
                let position = Quarters::from_ratio(top, bottom).unwrap();
                assert_eq!(position.ratio(), lowest(top, bottom));
            }
        }
    }
}
