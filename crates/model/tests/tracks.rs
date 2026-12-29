//! Tracks that come and go while a song is performed. Each is known by its id and
//! not by its place, so nobody else notices.

use std::collections::HashMap;

use model::{
    Action, Clip, ClipId, Note, NoteEvent, Performance, Placement, Released, Scene, Song, Source,
};
use timing::{Latency, Loop, Occurrence, Quarters, Tempo, TempoMap};

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

const fn at(frame: i64) -> Occurrence {
    Occurrence::new(frame)
}

fn clip(length: Quarters, notes: &[(Quarters, Quarters, u8)]) -> Clip {
    let note = |&(at, length, key)| Note {
        at,
        length,
        key,
        ..Note::default()
    };
    Clip::new(length, notes.iter().map(note).collect()).expect("a valid clip")
}

fn placed(clip: u32, at: i64, length: i64) -> Placement {
    Placement {
        rolls: timing::Rolls::default(),
        clip: ClipId::new(clip),
        at: q(at, 1),
        length: q(length, 1),
        offset: Quarters::ZERO,
    }
}

const LONG: u32 = 0;
const SHORT: u32 = 1;

/// Tracks by their ids. A beat is 50 frames.
fn song(tracks: &[(u64, Vec<Placement>)]) -> Song {
    let clips = vec![
        clip(q(8, 1), &[(q(1, 1), q(6, 1), 50)]),
        clip(q(1, 1), &[(q(0, 1), q(1, 2), 40)]),
    ];
    let tempo = Tempo::new(100, 120, 1).expect("a real tempo");
    let tempo = TempoMap::steady(tempo).expect("a playable one");
    let lanes = tracks.iter().map(|(_, placed)| placed.clone()).collect();
    let song = Song::new(tempo, clips, lanes).expect("a valid song");
    song.with_track_ids(tracks.iter().map(|&(id, _)| id).collect())
}

type Heard = Vec<(i64, bool, u8)>;

/// What every track plays up to a frame, by its id.
fn play(performance: &mut Performance, song: &Song, end: i64) -> HashMap<u64, Heard> {
    play_each(performance, song, |_| end)
}

/// The same up to a frame of its own, as it is if some are nudged.
fn play_each(
    performance: &mut Performance,
    song: &Song,
    end: impl Fn(u64) -> i64,
) -> HashMap<u64, Heard> {
    let tracks = (0..song.track_count()).map(|track| {
        let end = at(end(song.track_id(track)));
        let events = performance.play(song, track, end).expect("it fits").notes;
        let events = events.iter().map(|&(frame, event)| match event {
            NoteEvent::On { key, .. } => (frame.get(), true, key),
            NoteEvent::Off { key, .. } => (frame.get(), false, key),
        });
        (song.track_id(track), events.collect())
    });
    tracks.collect()
}

fn launch(clip: u32) -> Action {
    Action::Launch(ClipId::new(clip))
}

#[test]
fn a_track_is_known_by_its_id_and_not_by_its_place() {
    let bass = (7, vec![placed(LONG, 0, 16)]);
    let one = song(&[(3, vec![]), bass.clone()]);
    // A new one in front, and the first is gone.
    let two = song(&[(9, vec![placed(LONG, 0, 16)]), bass]);
    let mut performance = Performance::new(&one);
    let leave = |action| Scene(vec![Action::Leave, action]);
    performance
        .commit(&one, &leave(launch(SHORT)), q(4, 1))
        .unwrap();
    let mut heard = play(&mut performance, &one, 120).remove(&7).unwrap();
    assert_eq!(performance.follow(&one, &two, at(0)), Ok(vec![]));
    assert_eq!(performance.playing(0), Source::Arrangement);
    let next = play(&mut performance, &two, 320);
    heard.extend(&next[&7]);
    // The long note began on beat 1, and gives way to the short ones on beat 4.
    let mut expected = vec![(50, true, 50), (200, false, 50)];
    expected.extend(
        [200, 250, 300]
            .map(|on| [(on, true, 40), (on + 25, false, 40)])
            .concat(),
    );
    expected.pop_if(|last| last.0 >= 320);
    assert_eq!(heard, expected);
    // The new one comes in where the others are, in the middle of its note.
    assert_eq!(next[&9], [(120, true, 50)]);
}

/// Nobody plays it any more, so somebody has to be told what it still holds.
#[test]
fn a_track_that_goes_lets_go_of_its_keys() {
    let one = song(&[(3, vec![placed(LONG, 0, 16)]), (7, vec![])]);
    let two = song(&[(7, vec![])]);
    let mut performance = Performance::new(&one);
    for (track, frame, event) in [
        (0, 60, NoteEvent::on(70)),
        (0, 70, NoteEvent::on(71)),
        (0, 80, NoteEvent::off(70)),
        (1, 90, NoteEvent::on(72)),
    ] {
        performance.press(track, at(frame), Latency::ZERO, event);
    }
    play(&mut performance, &one, 120);
    let gone = Released {
        track: 3,
        at: at(120),
        keys: vec![50, 71],
    };
    assert_eq!(performance.follow(&one, &two, at(0)), Ok(vec![gone]));
    // The other hand is still where it was.
    performance.press(0, at(130), Latency::ZERO, NoteEvent::off(72));
    assert_eq!(play(&mut performance, &two, 200)[&7], [(130, false, 72)]);
}

/// Undoing a deletion brings back the track that was there, with what was launched on
/// it and what was played by hand.
#[test]
fn a_track_that_comes_back_plays_what_it_played() {
    let one = song(&[(3, vec![placed(SHORT, 0, 64)]), (7, vec![])]);
    let two = song(&[(7, vec![])]);
    let mut performance = Performance::new(&one);
    let scene = Scene(vec![launch(LONG), Action::Leave]);
    performance.commit(&one, &scene, q(2, 1)).unwrap();
    for (frame, event) in [(110, NoteEvent::on(70)), (400, NoteEvent::on(71))] {
        performance.press(0, at(frame), Latency::ZERO, event);
    }
    play(&mut performance, &one, 200);
    let gone = performance.follow(&one, &two, at(0)).unwrap();
    assert_eq!(gone[0].keys, [50, 70]);
    play(&mut performance, &two, 300);
    assert_eq!(performance.follow(&two, &one, at(0)), Ok(vec![]));
    assert_eq!(performance.playing(0), Source::Launcher(ClipId::new(LONG)));
    // The long note lasts from beat 3 to beat 9. No key comes back by itself.
    let heard = play(&mut performance, &one, 460);
    assert_eq!(heard[&3], [(300, true, 50), (450, false, 50)]);
    let take = performance.capture(&one, q(9, 1)).unwrap();
    let by_hand = take.track(0).iter().filter(|placed| placed.clip.get() > 1);
    assert_eq!(by_hand.count(), 1, "what was played before is kept");
}

/// Its instrument has been told of everything up to there already.
#[test]
fn a_track_that_was_ahead_comes_back_where_it_was() {
    let one = song(&[(3, vec![placed(SHORT, 0, 64)]), (7, vec![])]);
    let two = song(&[(7, vec![])]);
    let mut performance = Performance::new(&one);
    play_each(&mut performance, &one, |id| if id == 3 { 220 } else { 100 });
    performance.follow(&one, &two, at(0)).unwrap();
    performance.follow(&two, &one, at(0)).unwrap();
    let heard = play(&mut performance, &one, 300);
    assert_eq!(
        heard[&3],
        [
            (220, true, 40),
            (225, false, 40),
            (250, true, 40),
            (275, false, 40)
        ]
    );
}

/// With nobody else there, only the one who plays it knows where the song is.
#[test]
fn a_track_joins_where_the_song_is_when_it_is_alone() {
    let one = song(&[(3, vec![placed(LONG, 0, 64)])]);
    let none = song(&[]);
    let mut performance = Performance::new(&none);
    performance.follow(&none, &one, at(100)).unwrap();
    assert_eq!(play(&mut performance, &one, 120)[&3], [(100, true, 50)]);
    performance.follow(&one, &none, at(0)).unwrap();
    performance.follow(&none, &one, at(500)).unwrap();
    // The next one begins on beat 9 and lasts until beat 15.
    assert_eq!(play(&mut performance, &one, 700)[&3], [(500, true, 50)]);
}

/// Undoing a clip that was launched is an edit like any other.
#[test]
fn a_clip_that_goes_while_it_plays_falls_silent() {
    let all = song(&[(3, vec![placed(LONG, 0, 64)])]);
    let clips = all.clips()[..1].to_vec();
    let less = Song::new(all.tempo(), clips, vec![all.track(0).to_vec()]).unwrap();
    let less = less.with_track_ids(vec![3]);
    let commit = |performance: &mut Performance, beat| {
        let scene = Scene(vec![launch(SHORT)]);
        performance.commit(&all, &scene, q(beat, 1)).unwrap();
    };
    let mut performance = Performance::new(&all);
    commit(&mut performance, 4);
    let heard = play(&mut performance, &all, 210);
    assert_eq!(
        heard[&3],
        [(50, true, 50), (200, false, 50), (200, true, 40)]
    );
    performance.follow(&all, &less, at(0)).unwrap();
    assert_eq!(performance.playing(0), Source::Stopped);
    assert_eq!(play(&mut performance, &less, 900)[&3], [(210, false, 40)]);
    // What was heard until then is still in the take.
    let take = performance.capture(&less, q(18, 1)).unwrap();
    let placed: Vec<_> = take.track(0).iter().map(|on| (on.at, on.length)).collect();
    assert_eq!(placed, [(q(0, 1), q(4, 1)), (q(18, 1), q(46, 1))]);

    // One that is still to come never does.
    let mut performance = Performance::new(&all);
    commit(&mut performance, 6);
    play(&mut performance, &all, 210);
    performance.follow(&all, &less, at(0)).unwrap();
    assert_eq!(performance.queued(0), None);
    assert_eq!(performance.playing(0), Source::Arrangement);
    let heard = play(&mut performance, &less, 500);
    assert_eq!(heard[&3], [(350, false, 50), (450, true, 50)]);
}

#[test]
fn a_take_has_every_track_by_its_id() {
    let one = song(&[
        (3, vec![placed(SHORT, 0, 8)]),
        (7, vec![placed(LONG, 0, 8)]),
    ]);
    let performance = Performance::new(&one);
    let take = performance.capture(&one, q(4, 1)).unwrap();
    assert_eq!(
        [3, 7, 8].map(|id| take.track_called(id)),
        [Some(0), Some(1), None]
    );
    let rest = one.at_rest(&[], one.pulse().clone());
    assert_eq!(rest.track_called(7), Some(1));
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

/// However many come and go around it, a track that stays plays what it would have
/// played alone, and no key is ever left down.
#[test]
fn tracks_that_stay_never_notice() {
    for seed in 1..=300 {
        let mut dice = Dice(seed);
        let lane = |dice: &mut Dice| {
            let mut beat = 0;
            let mut placements = vec![];
            for _ in 0..dice.below(5) {
                beat += i64::from(dice.below(6));
                let length = 1 + i64::from(dice.below(9));
                placements.push(placed(dice.below(2), beat, length));
                beat += length;
            }
            placements
        };
        let stays = [(100, lane(&mut dice)), (200, lane(&mut dice))];
        let mut others: Vec<_> = (0..3).map(|id| (id, lane(&mut dice))).collect();
        let mut now = song(&stays);
        let looping = Loop::new(q(4, 1), q(9, 1)).unwrap();
        let loops = dice.below(2) == 0;
        let new = |song: &Song| {
            let performance = Performance::new(song);
            if loops {
                performance.in_loop(looping).unwrap()
            } else {
                performance
            }
        };
        let (mut performance, mut alone) = (new(&now), new(&now));
        let (still, mut heard) = (now.clone(), HashMap::<u64, Heard>::new());
        for part in 1..=8 {
            let end = part * 130;
            // Every track is a little ahead or behind the others.
            let own = |id| end + i64::try_from(id % 7).unwrap() * 15;
            for (id, events) in play_each(&mut performance, &now, own) {
                heard.entry(id).or_default().extend(events);
            }
            others.rotate_left(1);
            let some = dice.below(4) as usize;
            let mut tracks = others[..some].to_vec();
            for one in &stays {
                let place = dice.below(u32::try_from(tracks.len()).unwrap() + 1) as usize;
                tracks.insert(place, one.clone());
            }
            let next = song(&tracks);
            for Released { track, at, keys } in performance.follow(&now, &next, at(0)).unwrap() {
                let off = keys.iter().map(|&key| (at.get(), false, key));
                heard.entry(track).or_default().extend(off);
            }
            now = next;
        }
        for (id, events) in play(&mut performance, &now, 1_200) {
            heard.entry(id).or_default().extend(events);
        }
        let expected = play(&mut alone, &still, 1_200);
        for id in [100, 200] {
            assert_eq!(heard[&id], expected[&id], "seed {seed}, track {id}");
        }
        // Every key goes down and up in turn.
        for (id, events) in heard {
            let is_in_order = events.is_sorted_by_key(|event| event.0);
            assert!(is_in_order, "seed {seed}, track {id}: {events:?}");
            let mut down = vec![];
            for (frame, on, key) in events {
                let held = down.iter().position(|&held| held == key);
                assert_eq!(held.is_none(), on, "seed {seed}, track {id}, {frame}");
                match held {
                    Some(held) => drop(down.swap_remove(held)),
                    None => down.push(key),
                }
            }
            let is_there = now.track_called(id).is_some();
            assert!(
                is_there || down.is_empty(),
                "seed {seed}, track {id}: {down:?}"
            );
        }
    }
}

#[test]
fn removal_releases_only_the_keys_given_to_this_instrument() {
    let one = song(&[(3, vec![placed(LONG, 0, 8)])]);
    let none = song(&[]);
    let mut live = Performance::new(&one);
    for (frame, event) in [
        (100, NoteEvent::on(59)),
        (550, NoteEvent::off(59)),
        (800, NoteEvent::on(60)),
    ] {
        live.press(0, at(frame), Latency::ZERO, event);
    }
    play(&mut live, &one, 900);
    for (start, end, keys) in [
        (0, 0, vec![]),
        (0, 50, vec![]),
        (0, 51, vec![50]),
        (0, 350, vec![50, 59]),
        (100, 351, vec![59]),
        (0, 500, vec![59]),
        (250, 550, vec![59]),
        (250, 551, vec![]),
        (0, 900, vec![60]),
        (900, 900, vec![]),
        (900, 901, vec![60]),
    ] {
        let mut next = live.picked_up(&[at(start)], &[]);
        play(&mut next, &one, end);
        let expected = if keys.is_empty() {
            vec![]
        } else {
            vec![Released {
                track: 3,
                at: at(end),
                keys,
            }]
        };
        assert_eq!(
            next.follow(&one, &none, at(0)),
            Ok(expected),
            "from {start} until {end}"
        );
        next.follow(&none, &one, at(0)).unwrap();
        let edge = end.max(900);
        assert_eq!(next.played_to(0), at(edge));
        let take = next.take(&one, q(20, 1)).unwrap();
        let mut captured = play(&mut Performance::new(&take), &take, 1000);
        let hands = captured.get_mut(&3).unwrap();
        hands.retain(|&(_, _, k)| k != 50);
        assert_eq!(
            *hands,
            [
                (100, true, 59),
                (550, false, 59),
                (800, true, 60),
                (edge, false, 60)
            ]
        );
        let events = play(&mut next, &one, 950);
        assert!(
            events[&3].iter().all(|&(_, _, k)| k == 50),
            "{start}..{end} {events:?}"
        );
    }
}

#[test]
fn removal_accounts_for_a_finger_that_played_after_the_score_was_sent() {
    let one = song(&[(3, vec![placed(LONG, 0, 16)])]);
    for (frame, until, event, keys) in [
        (100, 360, NoteEvent::on(50), vec![]),
        (350, 360, NoteEvent::on(50), vec![50]),
        (351, 360, NoteEvent::on(50), vec![50]),
        (100, 110, NoteEvent::off(50), vec![]),
        (50, 110, NoteEvent::off(50), vec![50]),
        (49, 110, NoteEvent::off(50), vec![50]),
    ] {
        let mut live = Performance::new(&one);
        play(&mut live, &one, until);
        assert_eq!(
            live.press(0, at(frame), Latency::ZERO, event),
            Some(at(frame))
        );
        let gone = live.follow(&one, &song(&[]), at(0)).unwrap();
        let held: Vec<u8> = gone.into_iter().flat_map(|lift| lift.keys).collect();
        assert_eq!(held, keys, "key at {frame} until {until}");
    }
}

#[test]
fn a_jump_does_not_hand_a_key_over_while_rebuilding_the_score() {
    let one = song(&[(3, vec![placed(LONG, 0, 8)])]);
    let none = song(&[]);
    let mut live = Performance::new(&one);
    play(&mut live, &one, 300);
    live.forget_written_before(at(200));
    // The unedited score can be read across that gap. At 300 its
    // written key is down. This instrument has not played that far.
    let mut joining = live.picked_up(&[at(0)], &[]);
    assert_eq!(joining.follow(&one, &none, at(0)), Ok(vec![]));
    joining.follow(&none, &one, at(0)).unwrap();
    assert_eq!(joining.played_to(0), at(300));
}

#[test]
fn only_a_fresh_strike_returns_on_undo_even_if_it_arrived_early() {
    let one = song(&[(3, vec![])]);
    let none = song(&[]);
    let mut live = Performance::new(&one);
    for frame in [0, 100, 200] {
        let press = NoteEvent::on(60);
        assert_eq!(live.pending_key_count(0), 0);
        assert_eq!(live.strike_at(0, at(0)), at(frame));
        assert_eq!(live.press(0, at(0), Latency::ZERO, press), None);
        assert_eq!(live.pending_key_count(0), 1);
        assert_eq!(play(&mut live, &one, frame + 100)[&3], [(frame, true, 60)]);
        let released = live.follow(&one, &none, at(0)).unwrap();
        assert_eq!(
            released,
            [Released {
                track: 3,
                at: at(frame + 100),
                keys: vec![60]
            }]
        );
        live.follow(&none, &one, at(0)).unwrap();
    }
    let take = live.take(&one, q(8, 1)).unwrap();
    let played = play(&mut Performance::new(&take), &take, 400);
    assert_eq!(
        played[&3],
        [
            (0, true, 60),
            (100, false, 60),
            (100, true, 60),
            (200, false, 60),
            (200, true, 60),
            (300, false, 60),
        ]
    );
}

#[test]
fn forgetting_old_gestures_never_forgets_a_key_still_down() {
    let one = song(&[(3, vec![])]);
    let mut live = Performance::new(&one);
    for (frame, event) in [
        (10, NoteEvent::on(71)),
        (30, NoteEvent::off(71)),
        (50, NoteEvent::on(72)),
    ] {
        live.press(0, at(frame), Latency::ZERO, event);
    }
    play(&mut live, &one, 300);
    live.forget_hands_before(at(200));
    let keys = live.follow(&one, &song(&[]), at(0)).unwrap();
    assert_eq!(
        keys,
        [Released {
            track: 3,
            at: at(300),
            keys: vec![72]
        }]
    );
}

fn named(ids: &[u64]) -> Song {
    let clips = ids
        .iter()
        .map(|&id| {
            let key = if id == 10 { 40 } else { 60 };
            clip(q(1, 1), &[(q(0, 1), q(1, 2), key)]).with_origin(id)
        })
        .collect();
    let tempo = TempoMap::steady(Tempo::new(100, 120, 1).expect("tempo")).expect("map");
    Song::new(tempo, clips, vec![vec![]])
        .expect("song")
        .with_track_ids(vec![3])
}

#[test]
fn removing_a_named_launch_keeps_only_what_was_handed_over() {
    for less in [named(&[]), named(&[11])] {
        let full = named(&[10]);
        let mut live = Performance::new(&full);
        for beat in [4, 6] {
            live.commit(&full, &Scene(vec![launch(0)]), q(beat, 1))
                .unwrap();
        }
        assert_eq!(play(&mut live, &full, 210)[&3], [(200, true, 40)]);
        live.follow(&full, &less, at(0)).unwrap();
        assert_eq!(live.playing(0), Source::Stopped);
        assert_eq!(live.queued(0), None);
        assert_eq!(play(&mut live, &less, 500)[&3], [(210, false, 40)]);
        for (end, frame) in [(q(4, 1), 200), (q(41, 10), 205), (q(9, 1), 210)] {
            let take = live.take(&less, end).unwrap();
            if frame == 200 {
                assert_eq!(take.track(0), []);
            } else {
                let placements = take.track(0);
                assert_eq!(placements.len(), 1);
                assert_eq!(placements[0].at, q(4, 1));
                assert_eq!(placements[0].length, q(frame - 200, 50));
                let source = take.clip(placements[0].clip).unwrap();
                assert_eq!(source.origin(), Some(10));
                let mut copy = Performance::new(&take);
                assert_eq!(
                    play(&mut copy, &take, 500)[&3],
                    [(200, true, 40), (frame, false, 40)]
                );
            }
        }
    }
}

#[test]
fn a_launch_moves_by_name_and_repeated_starts_keep_their_stops() {
    let full = named(&[10, 11]);
    let moved = named(&[11, 10]);
    let less = named(&[11]);
    let mut live = Performance::new(&full);
    for (beat, action) in [
        (0, launch(0)),
        (1, Action::Stop),
        (2, launch(0)),
        (4, launch(0)),
    ] {
        live.commit(&full, &Scene(vec![action]), q(beat, 1))
            .unwrap();
    }
    play(&mut live, &full, 15);
    live.follow(&full, &moved, at(0)).unwrap();
    assert_eq!(live.playing(0), Source::Launcher(ClipId::new(1)));
    assert_eq!(
        play(&mut live, &moved, 200)[&3],
        [
            (25, false, 40),
            (100, true, 40),
            (125, false, 40),
            (150, true, 40),
            (175, false, 40)
        ]
    );
    live.follow(&moved, &less, at(0)).unwrap();
    assert_eq!(live.queued(0), None);
    assert_eq!(play(&mut live, &less, 301)[&3], []);
    live.follow(&less, &full, at(0)).unwrap();
    let take = live.capture(&full, q(6, 1)).unwrap();
    let placements = take.track(0);
    assert_eq!(placements.len(), 2);
    assert_eq!(placements[0].clip, placements[1].clip);
    assert_eq!((placements[0].at, placements[0].length), (q(0, 1), q(1, 1)));
    assert_eq!((placements[1].at, placements[1].length), (q(2, 1), q(2, 1)));
}

#[test]
fn a_loop_cuts_a_removed_launch_only_at_its_last_handed_frame() {
    let full = named(&[10]);
    let less = named(&[]);
    let looping = Loop::new(q(2, 1), q(4, 1)).unwrap();
    let mut live = Performance::new(&full).in_loop(looping).unwrap();
    live.commit(&full, &Scene(vec![launch(0)]), q(3, 1))
        .unwrap();
    play(&mut live, &full, 260);
    live.follow(&full, &less, at(0)).unwrap();
    play(&mut live, &less, 401);
    let all = live.capture(&less, q(8, 1)).unwrap();
    let mut copy = Performance::new(&all);
    assert_eq!(
        play(&mut copy, &all, 401)[&3],
        [
            (150, true, 40),
            (175, false, 40),
            (200, true, 40),
            (225, false, 40),
            (250, true, 40),
            (260, false, 40)
        ]
    );
    let passes = live.takes(&less, q(8, 1)).unwrap();
    assert_eq!(passes[0].song.track(0)[0].length, q(1, 1));
    let second = &passes[1].song;
    assert_eq!(second.track(0)[0].at, q(2, 1));
    assert_eq!(second.track(0)[0].length, q(6, 5));
    assert_eq!(passes[2].song.track(0), []);
    assert_eq!(live.take(&less, q(8, 1)).unwrap(), *second);
}
