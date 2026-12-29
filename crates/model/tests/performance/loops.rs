//! Performances that loop, and the takes of their passes.

use model::{Action, NoteEvent, Performance, Placement, Scene, SceneError, Song};
use timing::{Latency, Loop, Occurrence};

use crate::{
    BASS, Dice, KICK, change_loop,
    hands::{held, play_by_hand},
    launch, passes, placed, play_all, played, q, random_song, song, steady,
};

/// 120 BPM at 96 frames a second, so that every sixteenth falls on a frame.
pub(crate) fn even_song(tracks: Vec<Vec<Placement>>) -> Song {
    let song = song(tracks);
    let tempo = steady(96, 120);
    let tracks = (0..song.track_count())
        .map(|track| song.track(track).to_vec())
        .collect();
    Song::new(tempo, song.clips().to_vec(), tracks).expect("valid")
}

#[test]
fn a_launched_clip_keeps_its_own_time_while_the_song_loops() {
    // The song repeats beats 0 to 3. The clip is two beats long.
    let song = even_song(vec![vec![placed(KICK, 0, 3)]]);
    let looping = Loop::new(q(0, 1), q(3, 1)).unwrap();
    let mut performance = Performance::new(&song).in_loop(looping).unwrap();
    performance
        .commit(&song, &Scene(vec![launch(BASS)]), q(4, 1))
        .unwrap();
    let played = played(&mut performance, &song, 0, 12 * 48);
    let beats = |key| -> Vec<_> {
        let on = played.iter().filter(|&&(_, on, k)| on && k == key);
        on.map(|&(frame, ..)| frame / 48).collect()
    };
    assert_eq!(beats(36), [0, 1, 2, 3]);
    assert_eq!(beats(40), [4, 6, 8, 10], "not 4, 6, 7, 9");
}

#[test]
fn each_pass_of_the_loop_becomes_its_own_take() {
    let song = even_song(vec![vec![placed(KICK, 0, 8)], vec![placed(KICK, 0, 8)]]);
    let looping = Loop::new(q(4, 1), q(8, 1)).unwrap();
    let mut performance = Performance::new(&song).in_loop(looping).unwrap();
    // Beat 10 as played is beat 6 of the song, the second time round.
    performance
        .commit(&song, &Scene(vec![launch(BASS), Action::Leave]), q(10, 1))
        .unwrap();
    performance
        .commit(&song, &Scene(vec![Action::Stop, Action::Leave]), q(15, 1))
        .unwrap();
    let takes = performance.takes(&song, q(18, 1)).unwrap();
    assert_eq!(
        takes.iter().map(|take| take.pass).collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    let first = |take: usize| takes[take].song.track(0).to_vec();
    assert_eq!(first(0), song.track(0), "nothing was launched yet");
    let bass = |at, length, offset| Placement {
        offset: q(offset, 1),
        ..placed(BASS, at, length)
    };
    assert_eq!(first(1), [placed(KICK, 0, 6), bass(6, 2, 0)]);
    assert_eq!(first(2), [placed(KICK, 0, 4), bass(4, 3, 0)]);
    assert_eq!(
        first(3),
        [placed(KICK, 0, 4), placed(KICK, 6, 2)],
        "it ended at beat 6"
    );
    assert!(takes.iter().all(|take| take.song.track(1) == song.track(1)));
}

#[test]
fn random_takes_sound_like_the_pass_they_came_from() {
    let mut all = 0;
    for seed in 1..=200 {
        let mut dice = Dice(seed);
        let random = random_song(&mut dice);
        let tracks = (0..3).map(|track| random.track(track).to_vec()).collect();
        let tempo = steady(96, 120);
        let song = Song::new(&tempo, random.clips().to_vec(), tracks).unwrap();
        let start = dice.eighths(20);
        let end = start.plus(q(8 + i64::from(dice.below(40)), 8)).unwrap();
        let looping = Loop::new(start, end).unwrap();
        let mut performance = Performance::new(&song).in_loop(looping).unwrap();
        let mut changes = vec![];
        for _ in 0..if seed % 2 == 0 { dice.below(4) } else { 0 } {
            let from = i64::from(dice.below(900));
            change_loop(&mut performance, &mut changes, &mut dice, from);
        }
        for _ in 0..6 {
            let mut action = || match dice.below(5) {
                0 => Action::Stop,
                1 => Action::BackToArrangement,
                2 => Action::Leave,
                _ => launch(dice.below(4)),
            };
            let scene = Scene(vec![action(), action(), action()]);
            performance
                .commit(&song, &scene, dice.eighths(200))
                .unwrap();
        }
        let until = q(25, 1);
        let mut live = play_all(&mut performance, &song, 25 * 48);
        for (track, live) in live.iter_mut().enumerate() {
            live.extend(play_by_hand(&mut performance, &mut dice, track, 25 * 48));
        }
        let takes = performance.takes(&song, until).unwrap();
        let live: Vec<_> = live.iter().map(|events| held(events, 25 * 48)).collect();
        let heard: Vec<Vec<_>> = takes
            .iter()
            .map(|take| {
                let heard = play_all(&mut Performance::new(&take.song), &take.song, 60 * 48);
                heard.iter().map(|events| held(events, 60 * 48)).collect()
            })
            .collect();
        // Everything falls on a frame, so places in the song are frames too.
        let route = passes(&tempo, Some(looping), &changes, 25 * 48);
        for (frame, (pass, repeated)) in route.into_iter().enumerate() {
            let back = tempo.frame_at(repeated).unwrap().get();
            let place = frame - usize::try_from(back).unwrap();
            for track in 0..3 {
                let here = (&heard[pass][track][place], &live[track][frame]);
                assert_eq!(here.0, here.1, "seed {seed}, pass {pass}, frame {frame}");
            }
        }
        all += takes.len();
    }
    assert!(all > 600, "only {all}");
}

#[test]
fn a_beat_that_was_played_has_a_place_in_a_song_that_loops() {
    let song = even_song(vec![vec![]]);
    let looping = Performance::new(&song)
        .in_loop(Loop::new(q(4, 1), q(10, 1)).unwrap())
        .unwrap();
    let beats = [0, 7, 19, 20, 27, 32, 200].map(|beat| q(beat, 2));
    let places = beats.map(|beat| looping.place(beat).unwrap());
    assert_eq!(places, [0, 7, 19, 8, 15, 8, 8].map(|beat| q(beat, 2)));
    let straight = Performance::new(&song);
    assert_eq!(beats.map(|beat| straight.place(beat).unwrap()), beats);
}

#[test]
fn a_loop_cannot_change_where_it_has_been_played() {
    let song = even_song(vec![vec![placed(KICK, 0, 8)], vec![]]);
    let mut performance = Performance::new(&song);
    performance.play(&song, 1, Occurrence::new(100)).unwrap();
    let looping = Loop::new(q(0, 1), q(4, 1));
    let late = performance.change_loop(Occurrence::new(99), looping);
    assert_eq!(late, Err(SceneError::TooLate));
    assert!(performance.route().is_straight());
    let furthest = performance.furthest();
    assert_eq!(furthest, Occurrence::new(100));
    performance.change_loop(furthest, looping).unwrap();
    assert_eq!(performance.route().looping(), looping);
}

/// The passes are at 0 to 8, 8 to 16, 16 to 24 and 24 to 32.
#[test]
fn what_is_captured_from_a_loop_is_its_last_whole_pass_that_was_changed() {
    let song = even_song(vec![vec![placed(KICK, 0, 8)]]);
    let looping = Loop::new(q(0, 1), q(8, 1)).unwrap();
    let mut performance = Performance::new(&song).in_loop(looping).unwrap();
    let whole = |performance: &Performance, pass: usize| {
        let takes = performance.takes(&song, q(32, 1)).unwrap();
        takes[pass].song.clone()
    };
    assert_eq!(performance.take(&song, q(26, 1)).unwrap(), song);

    let change = |performance: &mut Performance, action, at| {
        performance
            .commit(&song, &Scene(vec![action]), q(at, 1))
            .unwrap();
    };
    change(&mut performance, launch(BASS), 10);
    let part = performance.take(&song, q(12, 1)).unwrap();
    assert_eq!(
        part.track(0)[1],
        placed(BASS, 2, 2),
        "there is nothing else"
    );
    assert_eq!(part.track(0)[2].at, q(4, 1), "the Arrangement carries on");
    let taken = |performance: &Performance, until| performance.take(&song, q(until, 1)).unwrap();
    assert_eq!(taken(&performance, 16), whole(&performance, 1));
    assert_eq!(
        taken(&performance, 26),
        whole(&performance, 2),
        "it played on"
    );
    change(&mut performance, Action::BackToArrangement, 14);
    for until in [16, 23, 26, 32] {
        assert_eq!(taken(&performance, until), whole(&performance, 1));
    }
}

#[test]
fn a_take_only_has_the_clips_that_were_played_in_it() {
    let song = even_song(vec![vec![]]);
    let looping = Loop::new(q(0, 1), q(8, 1)).unwrap();
    let mut performance = Performance::new(&song).in_loop(looping).unwrap();
    let key = |performance: &mut Performance, beat: i64, key| {
        let at = song.tempo().frame_at(q(beat, 1)).unwrap().get();
        for (frame, event) in [(at, NoteEvent::on(key)), (at + 6, NoteEvent::off(key))] {
            performance.press(0, Occurrence::new(frame), Latency::ZERO, event);
        }
    };
    key(&mut performance, 1, 50);
    key(&mut performance, 13, 60);
    let known = song.clips().len();
    for (pass, (at, played)) in [(0, 50), (4, 60)].into_iter().enumerate() {
        let take = &performance.takes(&song, q(16, 1)).unwrap()[pass].song;
        assert_eq!(take.clips().len(), known + 1);
        assert_eq!(take.track(0).len(), 1);
        assert_eq!(take.track(0)[0].at, q(at, 1));
        assert_eq!(
            take.clip(take.track(0)[0].clip).unwrap().notes()[0].key,
            played
        );
    }
}

#[test]
fn a_song_that_does_not_loop_gives_one_take() {
    let song = song(vec![vec![placed(KICK, 0, 8)]]);
    let mut performance = Performance::new(&song);
    performance
        .commit(&song, &Scene(vec![launch(BASS)]), q(2, 1))
        .unwrap();
    let takes = performance.takes(&song, q(6, 1)).unwrap();
    assert_eq!(takes.len(), 1);
    assert_eq!(takes[0].song, performance.capture(&song, q(6, 1)).unwrap());
    let kept = [placed(KICK, 0, 2), placed(BASS, 2, 4), placed(KICK, 6, 2)];
    assert_eq!(takes[0].song.track(0), kept);
}
