//! Performances that are picked up part way, or go on with an edited song.

use model::{Action, CannotFollow, ClipId, NoteEvent, Performance, Scene, Song, Source, Step};
use timing::{Loop, Occurrence};

use crate::{
    BASS, Dice, KICK, LONG, change_loop,
    controls::{step, turned},
    launch, placed, play_all, played, q, random_song, song, sounding, steady,
};

#[test]
fn a_performance_picked_up_part_way_sounds_the_same_from_there() {
    const FRAMES: i64 = 1_000;
    for seed in 1..=200 {
        let mut dice = Dice(seed);
        let steps = (0..dice.below(8)).map(|_| {
            let at = dice.eighths(200);
            step(at, f64::from(u8::try_from(dice.below(3)).unwrap()))
        });
        let steps: Vec<_> = steps.collect();
        let song = random_song(&mut dice).with_controls(vec![steps]).unwrap();
        let mut performance = Performance::new(&song);
        if seed % 2 == 0 {
            let start = dice.eighths(20);
            let end = start.plus(q(2 + i64::from(dice.below(40)), 8)).unwrap();
            performance = performance.in_loop(Loop::new(start, end).unwrap()).unwrap();
        }
        for _ in 0..dice.below(4) {
            let from = i64::from(dice.below(900));
            change_loop(&mut performance, &mut vec![], &mut dice, from);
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
            let value = f64::from(u8::try_from(dice.below(3)).unwrap());
            performance
                .turn(&song, 0, value, dice.eighths(200))
                .unwrap();
        }
        // Part of it has been played already, which must not matter.
        let whole = performance.clone();
        play_all(&mut performance, &song, i64::from(dice.below(900)));
        let starts: Vec<_> = (0..3).map(|_| i64::from(dice.below(900))).collect();
        let turned_from = i64::from(dice.below(900));
        let starts_at: Vec<_> = starts.iter().map(|&start| Occurrence::new(start)).collect();
        let mut late = performance.picked_up(&starts_at, &[Occurrence::new(turned_from)]);
        assert_eq!(late.played_to(1), starts_at[1]);

        let mut whole = whole;
        let all = play_all(&mut whole, &song, FRAMES);
        let rest = play_all(&mut late, &song, FRAMES);
        for (track, &start) in starts.iter().enumerate() {
            let [all, rest] = [&all, &rest].map(|events| sounding(&events[track], FRAMES));
            let from = usize::try_from(start).unwrap();
            assert_eq!(all[from..], rest[from..], "seed {seed}, track {track}");
            assert!(rest[..from].iter().all(Vec::is_empty));
        }
        let held = |changes: Vec<(i64, f64)>| -> Vec<f64> {
            let at = |frame| {
                let last = changes.iter().rev().find(|&&(at, _)| at <= frame);
                last.map_or(0.0, |&(_, value)| value)
            };
            (turned_from..FRAMES).map(at).collect()
        };
        let [all, rest] = [whole, late].map(|mut part| held(turned(&mut part, &song, FRAMES)));
        assert_eq!(all, rest, "seed {seed}");
    }
}

#[test]
fn what_a_listener_hears_lags_behind_what_has_been_played() {
    let song = song(vec![vec![placed(KICK, 0, 8)]]);
    let mut performance = Performance::new(&song);
    let at = |frame| Occurrence::new(frame);
    performance
        .commit(&song, &Scene(vec![launch(BASS)]), q(4, 1))
        .unwrap();
    play_all(&mut performance, &song, 260);
    performance
        .commit(&song, &Scene(vec![Action::Stop]), q(8, 1))
        .unwrap();
    // The bass has been handed over, but it is heard from frame 200 on.
    assert_eq!(
        performance.source_at(0, at(199)),
        (Source::Arrangement, None)
    );
    let bass = performance.coming_after(0, at(199)).unwrap();
    assert_eq!((bass.at, bass.frame), (q(4, 1), at(200)));
    assert_eq!(
        performance.source_at(0, at(200)),
        (Source::Launcher(ClipId::new(BASS)), Some(q(4, 1)))
    );
    assert_eq!(
        performance.coming_after(0, at(200)).unwrap().to,
        Source::Stopped
    );
    assert_eq!(performance.source_at(0, at(400)).0, Source::Stopped);
    assert_eq!(performance.coming_after(0, at(400)), None);
}

#[test]
fn an_edit_lets_go_of_notes_that_are_no_longer_there() {
    let before = song(vec![vec![placed(LONG, 0, 8)], vec![placed(LONG, 0, 8)]]);
    // The first track loses its clip. The second has it start a beat earlier,
    // which moves the note but still holds it.
    let mut earlier = placed(LONG, 0, 7);
    earlier.offset = q(1, 2);
    let after = song(vec![vec![], vec![earlier]]);
    let mut performance = Performance::new(&before);
    assert_eq!(
        played(&mut performance, &before, 0, 100),
        [(50, true, 50)],
        "held until frame 350"
    );
    performance
        .follow(&before, &after, Occurrence::new(0))
        .unwrap();
    // Nothing is lost if nothing is asked for yet.
    assert_eq!(played(&mut performance, &after, 0, 100), []);
    let events = play_all(&mut performance, &after, 400);
    let off = |frame| (Occurrence::new(frame), NoteEvent::off(50));
    assert_eq!(events, [vec![off(100)], vec![off(325)]]);
}

#[test]
fn an_edit_sets_controls_to_where_they_now_belong() {
    let with = |steps: &[Step]| {
        song(vec![vec![]])
            .with_controls(vec![steps.to_vec()])
            .unwrap()
    };
    let (before, after) = (with(&[step(q(0, 1), 1.0)]), with(&[step(q(1, 1), 2.0)]));
    let mut performance = Performance::new(&before);
    assert_eq!(turned(&mut performance, &before, 100), [(0, 1.0)]);
    performance
        .follow(&before, &after, Occurrence::new(0))
        .unwrap();
    assert_eq!(turned(&mut performance, &after, 200), [(100, 2.0)]);
    // Where nothing was edited, nothing is sent again.
    performance
        .follow(&after, &after, Occurrence::new(0))
        .unwrap();
    assert_eq!(turned(&mut performance, &after, 300), []);
}

#[test]
fn only_a_song_that_goes_the_same_way_can_be_followed() {
    let before = song(vec![vec![]]);
    let mut performance = Performance::new(&before);
    let bass = Scene(vec![launch(BASS)]);
    performance.commit(&before, &bass, q(4, 1)).unwrap();
    let untouched = performance.clone();
    let slower = Song::new(steady(100, 119), before.clips().to_vec(), vec![vec![]]);
    let followed = performance.follow(&before, &slower.unwrap(), Occurrence::new(0));
    assert_eq!(followed, Err(CannotFollow));
    assert_eq!(performance, untouched);
}

/// Whatever is edited and whenever, no note is left hanging, and once the notes
/// from before have ended it plays what it would have played all along.
#[test]
fn any_edit_leaves_no_note_hanging() {
    const FRAMES: i64 = 1_000;
    for seed in 1..=300 {
        let mut dice = Dice(seed);
        let (before, after) = (random_song(&mut dice), random_song(&mut dice));
        let after = Song::new(
            before.tempo(),
            before.clips().to_vec(),
            (0..3).map(|track| after.track(track).to_vec()).collect(),
        );
        let after = after.unwrap();
        let mut performance = Performance::new(&before);
        for _ in 0..3 {
            let mut action = || match dice.below(4) {
                0 => Action::Stop,
                1 => Action::BackToArrangement,
                2 => Action::Leave,
                _ => launch(dice.below(4)),
            };
            let scene = Scene(vec![action(), action(), action()]);
            performance
                .commit(&before, &scene, dice.eighths(200))
                .unwrap();
        }
        let mut always = performance.clone();
        let edited = i64::from(dice.below(900));
        let mut events = play_all(&mut performance, &before, edited);
        performance
            .follow(&before, &after, Occurrence::new(0))
            .unwrap();
        for (events, rest) in events
            .iter_mut()
            .zip(play_all(&mut performance, &after, FRAMES))
        {
            events.extend(rest);
        }
        let always = play_all(&mut always, &after, FRAMES);
        for (track, (events, always)) in events.iter().zip(&always).enumerate() {
            let [heard, always] = [events, always].map(|events| sounding(events, FRAMES));
            let from = usize::try_from(edited).unwrap();
            for frame in from..usize::try_from(FRAMES).unwrap() {
                // A note that the edit would have started earlier stays out.
                let hanging = heard[frame].iter().any(|key| !always[frame].contains(key));
                assert!(!hanging, "seed {seed}, track {track}, frame {frame}");
            }
            let same = (from..usize::try_from(FRAMES).unwrap())
                .find(|&frame| always[frame].is_empty())
                .is_none_or(|quiet| heard[quiet..] == always[quiet..]);
            assert!(same, "seed {seed}, track {track}");
        }
    }
}
