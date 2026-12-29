//! Notes that are played by hand.

use model::{Action, ClipId, NoteEvent, Performance, Placement, Scene};
use timing::{Latency, Loop, Occurrence, ProjectFrame};

use crate::{
    BASS, Dice, Events, KICK, LONG,
    controls::{step, turned},
    launch, placed, play_all, played, q, random_song, song,
};

const NOW: Latency = Latency::ZERO;

#[test]
fn a_note_played_by_hand_is_captured_where_it_was_meant() {
    let song = song(vec![vec![]]);
    let mut performance = Performance::new(&song);
    play_all(&mut performance, &song, 400);
    let late = Latency::new(10);
    // Heard 10 frames after the beat it was played to.
    let sent = performance.press(0, Occurrence::new(110), late, NoteEvent::on(60));
    let told = Some(Occurrence::new(110));
    assert_eq!(sent, told, "the song is already past that frame");
    performance.press(0, Occurrence::new(135), late, NoteEvent::off(60));
    let taken = performance.capture(&song, q(8, 1)).unwrap();
    assert_eq!(taken.clips().len(), song.clips().len() + 1);
    let placed = taken.track(0)[0];
    assert_eq!(
        (placed.at, placed.length),
        (q(0, 1), q(4, 1)),
        "a whole bar"
    );
    let notes = taken.clip(placed.clip).unwrap().notes().to_vec();
    let expected = model::Note {
        at: q(2, 1),
        length: q(1, 2),
        key: 60,
        ..model::Note::default()
    };
    assert_eq!(notes, [expected]);
    // A key that is still down ends where the take does.
    performance.press(0, Occurrence::new(260), late, NoteEvent::on(62));
    let taken = performance.capture(&song, q(6, 1)).unwrap();
    let last = *taken.clips().last().unwrap().notes().last().unwrap();
    assert_eq!((last.key, last.length), (62, q(1, 1)));
}

#[test]
fn a_note_played_ahead_of_the_song_comes_out_with_it() {
    let song = song(vec![vec![placed(KICK, 0, 8)]]);
    let mut performance = Performance::new(&song);
    let on = NoteEvent::on(60);
    let sent = performance.press(0, Occurrence::new(20), NOW, on);
    assert_eq!(sent, None, "it comes out with the song");
    let events = played(&mut performance, &song, 0, 40);
    assert_eq!(events, [(0, true, 36), (13, false, 36), (20, true, 60)]);
    // Someone who joins while it is held hears it from there on.
    let off = NoteEvent::off(60);
    performance.press(0, Occurrence::new(45), NOW, off);
    let mut late = performance.picked_up(&[Occurrence::new(30)], &[]);
    let events = played(&mut late, &song, 0, 50);
    assert_eq!(events, [(30, true, 60), (45, false, 60)]);
}

/// Hands on the same keys as the song, and on others, with rests of all lengths.
pub(crate) fn play_by_hand(
    performance: &mut Performance,
    dice: &mut Dice,
    track: usize,
    frames: i64,
) -> Events {
    let (mut events, mut frame) = (vec![], 0);
    for _ in 0..dice.below(12) {
        frame += i64::from(if dice.below(3) == 0 {
            dice.below(500)
        } else {
            dice.below(40)
        });
        let key = 60 + u8::try_from(dice.below(5)).expect("small");
        let up = frame + i64::from(dice.below(90));
        for (at, event) in [(frame, NoteEvent::on(key)), (up, NoteEvent::off(key))] {
            if at < frames {
                let told = performance.press(track, Occurrence::new(at), NOW, event);
                events.push((told.expect("it is in the past"), event));
            }
        }
        frame = up + 1;
    }
    events
}

/// The keys that sound on every frame.
pub(crate) fn held(events: &[(Occurrence, NoteEvent)], frames: i64) -> Vec<Vec<u8>> {
    let mut held = vec![vec![]; usize::try_from(frames).expect("small")];
    for (from, to, key) in notes(events, frames) {
        for frame in from..to {
            held[usize::try_from(frame).expect("small")].push(key);
        }
    }
    for keys in &mut held {
        keys.sort_unstable();
    }
    held
}

/// What an instrument makes of the keys it is sent: when each note starts and
/// ends. Pressing a key that is down starts it again, and letting go of one that
/// is up does nothing.
pub(crate) fn notes(events: &[(Occurrence, NoteEvent)], end: i64) -> Vec<(i64, i64, u8)> {
    let mut events: Vec<_> = events
        .iter()
        .map(|&(frame, event)| match event {
            NoteEvent::Off { key, .. } => (frame.get(), false, key),
            NoteEvent::On { key, .. } => (frame.get(), true, key),
        })
        .collect();
    events.sort_unstable();
    let (mut notes, mut down) = (vec![], std::collections::BTreeMap::new());
    for (frame, on, key) in events {
        if let Some(since) = down.remove(&key)
            && since < frame
        {
            notes.push((since, frame, key));
        }
        if on {
            down.insert(key, frame);
        }
    }
    let held = down.into_iter().filter(|&(_, since)| since < end);
    notes.extend(held.map(|(key, since)| (since, end, key)));
    notes.sort_unstable();
    notes
}

/// Whatever the song was doing, a take with played notes in it sounds the way it
/// did.
#[test]
fn random_playing_is_captured_as_it_was_heard() {
    const FRAMES: i64 = 1_000;
    for seed in 1..=400 {
        let mut dice = Dice(seed);
        let song = random_song(&mut dice);
        let mut performance = Performance::new(&song);
        if seed % 3 == 0 {
            let start = dice.eighths(20);
            let end = start.plus(q(8 + i64::from(dice.below(40)), 8)).unwrap();
            performance = performance.in_loop(Loop::new(start, end).unwrap()).unwrap();
        }
        for _ in 0..3 {
            let mut action = || match dice.below(4) {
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
        let mut heard = play_all(&mut performance, &song, FRAMES);
        for (track, heard) in heard.iter_mut().enumerate() {
            heard.extend(play_by_hand(&mut performance, &mut dice, track, FRAMES));
        }
        let end = song.tempo().quarters_at(ProjectFrame::new(FRAMES));
        let taken = performance.capture(&song, end).unwrap();
        let replay = play_all(&mut Performance::new(&taken), &taken, FRAMES);
        for (track, (heard, replay)) in heard.iter().zip(&replay).enumerate() {
            assert_eq!(
                notes(heard, FRAMES),
                notes(replay, FRAMES),
                "seed {seed}, track {track}"
            );
        }
    }
}

/// A pad can go down and up faster than a frame. It must not stay down.
#[test]
fn the_shortest_tap_still_lets_go() {
    let song = song(vec![vec![]]);
    let mut performance = Performance::new(&song);
    let at = Occurrence::new(20);
    for event in [NoteEvent::on(60), NoteEvent::off(60)] {
        assert_eq!(performance.press(0, at, NOW, event), None);
    }
    let mut taken = performance.clone();
    let events = played(&mut performance, &song, 0, 40);
    assert_eq!(events, [(20, true, 60), (21, false, 60)]);
    play_all(&mut taken, &song, 40);
    // It was meant earlier than something that was played before it.
    let late = Latency::new(15);
    let sent = taken.press(0, Occurrence::new(30), late, NoteEvent::on(61));
    assert_eq!(sent, Some(Occurrence::new(30)));
    taken.press(0, Occurrence::new(31), NOW, NoteEvent::off(61));
    let taken = taken.capture(&song, q(4, 1)).unwrap();
    let events = played(&mut Performance::new(&taken), &taken, 0, 60);
    assert_eq!(
        events,
        [
            (20, true, 60),
            (21, false, 60),
            (21, true, 61),
            (31, false, 61)
        ]
    );

    // What was heard can also jump back between a key's going down and up.
    let mut jumped = Performance::new(&song);
    play_all(&mut jumped, &song, 100);
    jumped.press(0, Occurrence::new(40), NOW, NoteEvent::on(60));
    jumped.press(0, Occurrence::new(41), late, NoteEvent::off(60));
    let taken = jumped.capture(&song, q(4, 1)).unwrap();
    let events = played(&mut Performance::new(&taken), &taken, 0, 60);
    assert_eq!(events, [(40, true, 60), (41, false, 60)]);
}

/// A clip that starts just after one of its notes ended doesn't play that note,
/// nor one that starts just before the clip ends. Neither does a take of it.
#[test]
fn a_take_adds_no_blips() {
    let song = song(vec![vec![Placement {
        rolls: timing::Rolls::default(),
        clip: ClipId::new(KICK),
        at: q(1, 100),
        // The next kick starts a twentieth of a frame before the clip ends.
        length: q(752, 1_000),
        // The one under way ends a twentieth of a frame after it starts.
        offset: q(249, 1_000),
    }]]);
    let mut performance = Performance::new(&song);
    let heard = played(&mut performance, &song, 0, 90);
    assert_eq!(heard, []);
    performance.press(0, Occurrence::new(100), NOW, NoteEvent::on(60));
    let taken = performance.capture(&song, q(4, 1)).unwrap();
    assert_eq!(played(&mut Performance::new(&taken), &taken, 0, 90), []);
}

/// It has been launched, looped, turned and played by hand. None of that is left,
/// and hands go on from where it had been played to.
#[test]
fn only_hands_are_heard_once_a_song_is_at_rest() {
    let song = song(vec![vec![placed(KICK, 0, 64)], vec![placed(LONG, 0, 64)]]);
    let song = song.with_controls(vec![vec![step(q(0, 1), 0.5)]]).unwrap();
    let looping = Loop::new(q(0, 1), q(4, 1)).unwrap();
    let mut performance = Performance::new(&song).in_loop(looping).unwrap();
    play_all(&mut performance, &song, 180);
    turned(&mut performance, &song, 180);
    let scene = Scene(vec![launch(BASS), Action::Leave]);
    performance.commit(&song, &scene, q(4, 1)).unwrap();
    performance.turn(&song, 0, 1.0, q(5, 1)).unwrap();
    let on = |key| NoteEvent::on(key);
    let sent = performance.press(1, Occurrence::new(170), NOW, on(70));
    assert_eq!(sent, Some(Occurrence::new(170)));

    let rest = song.at_rest(&[Some(0.5)], song.pulse().clone());
    assert_eq!((rest.track_count(), rest.control_count()), (2, 1));
    assert_eq!(rest.tempo(), song.tempo());
    let mut performance = performance.at_rest(&rest);
    let from = Occurrence::new(180);
    assert_eq!([0, 1].map(|track| performance.played_to(track)), [from; 2]);
    // One that its instrument is told of separately isn't told of twice.
    let sent = performance.press(0, Occurrence::new(175), NOW, on(71));
    assert_eq!(sent, Some(Occurrence::new(175)));
    performance.press(0, Occurrence::new(190), NOW, NoteEvent::off(71));
    performance.press(1, Occurrence::new(200), NOW, on(72));
    let events = play_all(&mut performance, &rest, 1_000);
    let off = (Occurrence::new(190), NoteEvent::off(71));
    assert_eq!(events, [vec![off], vec![(Occurrence::new(200), on(72))]]);
    // The device may not have come to the last value before the song stopped.
    assert_eq!(turned(&mut performance, &rest, 1_000), [(180, 0.5)]);
    assert_eq!(performance.route().looping(), None);
}

/// Somebody can play for hours without ever starting the song.
#[test]
fn hands_are_forgotten_once_nobody_needs_to_know() {
    let song = song(vec![vec![], vec![]]);
    let mut performance = Performance::new(&song);
    let press = |performance: &mut Performance, frame, event| {
        performance.press(0, Occurrence::new(frame), NOW, event);
    };
    let (on, off) = (NoteEvent::on(60), NoteEvent::off(60));
    for (frame, event) in [(10, on), (20, off), (30, on), (50, off)] {
        press(&mut performance, frame, event);
    }
    let heard_from = |performance: &Performance, frame| {
        let mut late = performance.picked_up(&[Occurrence::new(frame); 2], &[]);
        played(&mut late, &song, 0, 100)
    };
    let expected = heard_from(&performance, 40);
    assert_eq!(expected, [(40, true, 60), (50, false, 60)]);
    // A key is down there, so what came before still matters.
    performance.forget_hands_before(Occurrence::new(40));
    assert_eq!(heard_from(&performance, 40), expected);
    assert_eq!(heard_from(&performance, 5).len(), 4);
    performance.forget_hands_before(Occurrence::new(25));
    assert_eq!(heard_from(&performance, 5).len(), 2);
    performance.forget_hands_before(Occurrence::new(60));
    assert_eq!(heard_from(&performance, 5), []);
}
