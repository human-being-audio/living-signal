//! How keys are played, from the clip to the instrument and into a take.

use model::{Action, Clip, ClipId, Note, NoteEvent, Performance, Placement, Scene, Song};
use timing::{Latency, Loop, Occurrence, ProjectFrame, Quarters, Tempo, TempoMap};
use touch::{Tuning, Velocity};

const NOW: Latency = Latency::ZERO;

/// One tempo, at so many frames a second.
fn steady(sample_rate: u32, beats_per_minute: u32) -> TempoMap {
    let tempo = Tempo::new(sample_rate, beats_per_minute, 1).expect("a real tempo");
    TempoMap::steady(tempo).expect("a playable tempo")
}

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

const fn at(frame: i64) -> Occurrence {
    Occurrence::new(frame)
}

const fn on(key: u8, velocity: u16, tuning: i32) -> NoteEvent {
    NoteEvent::On {
        key,
        velocity: Velocity::new(velocity),
        tuning: Tuning::new(tuning),
    }
}

const fn off(key: u8, velocity: u16) -> NoteEvent {
    let velocity = Velocity::new(velocity);
    NoteEvent::Off { key, velocity }
}

/// At 120 BPM and 100 frames a second, so a beat is 50 frames.
fn song(clips: Vec<Clip>, tracks: Vec<Vec<Placement>>) -> Song {
    let tempo = steady(100, 120);
    Song::new(tempo, clips, tracks).expect("a valid song")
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

/// From beat 1 to beat 7, hard, let go gently, and a little sharp.
fn long() -> Clip {
    let note = Note {
        at: q(1, 1),
        length: q(6, 1),
        key: 50,
        velocity: Velocity::new(60_000),
        release: Velocity::new(7),
        tuning: Tuning::new(1 << 20),
        ..Note::default()
    };
    Clip::new(q(8, 1), vec![note]).expect("a valid clip")
}

fn play(performance: &mut Performance, song: &Song, end: i64) -> Vec<(i64, NoteEvent)> {
    let events = performance.play(song, 0, at(end)).expect("it fits").notes;
    let events = events.into_iter();
    events.map(|(frame, event)| (frame.get(), event)).collect()
}

/// Wherever a note comes in or stops, it is played the way it is written.
#[test]
fn a_note_is_as_hard_as_it_is_written_wherever_it_starts() {
    let song = song(vec![long()], vec![vec![placed(0, 0, 8)]]);
    let hard = on(50, 60_000, 1 << 20);
    let soft = off(50, 7);
    let whole = play(&mut Performance::new(&song), &song, 400);
    assert_eq!(whole, [(50, hard), (350, soft)]);

    let mut stopped = Performance::new(&song);
    for (action, beat) in [(Action::Stop, 2), (Action::BackToArrangement, 4)] {
        stopped
            .commit(&song, &Scene(vec![action]), q(beat, 1))
            .unwrap();
    }
    let events = play(&mut stopped, &song, 400);
    let expected = [(50, hard), (100, soft), (200, hard), (350, soft)];
    assert_eq!(events, expected);

    let mut joined = stopped.picked_up(&[at(300)], &[]);
    assert_eq!(play(&mut joined, &song, 400), [(300, hard), (350, soft)]);
}

/// Nobody has let go of a note that an edit takes away.
#[test]
fn a_note_that_an_edit_ends_is_let_go_without_a_word() {
    let before = song(vec![long()], vec![vec![placed(0, 0, 8)]]);
    let after = song(vec![long()], vec![vec![]]);
    let mut performance = Performance::new(&before);
    play(&mut performance, &before, 100);
    performance.follow(&before, &after, at(0)).unwrap();
    assert_eq!(play(&mut performance, &after, 400), [(100, off(50, 0))]);
}

/// It was started already, so only the next time it is as hard as it is now.
#[test]
fn a_note_that_sounds_is_not_started_again_by_playing_it_harder() {
    let two = |velocity| {
        let note = |at| Note {
            at: q(at, 1),
            velocity: Velocity::new(velocity),
            ..long().notes()[0]
        };
        let short = |note| Note {
            length: q(2, 1),
            ..note
        };
        let notes = vec![short(note(1)), short(note(4))];
        let clip = Clip::new(q(8, 1), notes).expect("a valid clip");
        song(vec![clip], vec![vec![placed(0, 0, 8)]])
    };
    let (before, after) = (two(20_000), two(40_000));
    let mut performance = Performance::new(&before);
    let mut events = play(&mut performance, &before, 100);
    performance.follow(&before, &after, at(0)).unwrap();
    events.extend(play(&mut performance, &after, 400));
    let expected = [
        (50, on(50, 20_000, 1 << 20)),
        (150, off(50, 7)),
        (200, on(50, 40_000, 1 << 20)),
        (300, off(50, 7)),
    ];
    assert_eq!(events, expected);
}

/// The song and a hand play the same key on the same frame. Whoever is harder is told
/// last, and is in the take.
#[test]
fn of_two_that_start_together_the_harder_counts() {
    let written = song(vec![long()], vec![vec![placed(0, 0, 8)]]);
    for (by_hand, expected) in [(59_999, 60_000), (60_001, 60_001)] {
        let mut performance = Performance::new(&written);
        performance.press(0, at(50), NOW, on(50, by_hand, 0));
        let events = play(&mut performance, &written, 100);
        let Some((50, NoteEvent::On { velocity, .. })) = events.last() else {
            panic!("{events:?}");
        };
        assert_eq!(velocity.get(), expected);
        let taken = performance.capture(&written, q(8, 1)).unwrap();
        let clip = taken.clip(taken.track(0)[0].clip).unwrap();
        assert_eq!(clip.notes()[0].velocity.get(), expected);
    }
}

/// A take could not be kept with one of them in it.
#[test]
fn a_key_that_there_is_not_is_not_played_by_hand() {
    let song = song(vec![], vec![vec![]]);
    let mut performance = Performance::new(&song);
    for key in [127, 128, 255] {
        performance.press(0, at(10), NOW, on(key, 9, 0));
        performance.press(0, at(60), NOW, off(key, 0));
    }
    let events = play(&mut performance, &song, 100);
    assert_eq!(events, [(10, on(127, 9, 0)), (60, off(127, 0))]);
    let take = performance.capture(&song, q(2, 1)).unwrap();
    let keys: Vec<_> = take.clips().iter().flat_map(Clip::notes).collect();
    assert_eq!(keys.iter().map(|note| note.key).collect::<Vec<_>>(), [127]);
}

#[test]
fn keys_are_captured_as_hard_as_they_were_played() {
    let song = song(vec![], vec![vec![]]);
    let mut performance = Performance::new(&song);
    let played = [
        (10, on(60, 1, 0)),
        (20, off(60, 65_535)),
        (30, on(61, 65_535, -9)),
        // The same key again, before anyone let go of it.
        (40, on(61, 300, 9)),
        (55, off(61, 12)),
        // This one is still down in the end.
        (70, on(62, 44_444, 0)),
    ];
    for (frame, event) in played {
        assert_eq!(performance.press(0, at(frame), NOW, event), None);
    }
    // Whoever joins while a key is down hears it come in as hard as it was.
    let mut joined = performance.picked_up(&[at(45)], &[]);
    let events = play(&mut joined, &song, 60);
    assert_eq!(events, [(45, on(61, 300, 9)), (55, off(61, 12))]);

    let taken = performance.capture(&song, q(2, 1)).unwrap();
    let note = |at, length, key, velocity, release, tuning| Note {
        at: q(at, 50),
        length: q(length, 50),
        key,
        velocity: Velocity::new(velocity),
        release: Velocity::new(release),
        tuning: Tuning::new(tuning),
        ..Note::default()
    };
    let expected = [
        note(10, 10, 60, 1, 65_535, 0),
        note(30, 10, 61, 65_535, 0, -9),
        note(40, 15, 61, 300, 12, 9),
        note(70, 30, 62, 44_444, 0, 0),
    ];
    assert_eq!(taken.clips()[0].notes(), expected);
}

/// A later gesture cannot change the end of a take. A hand still down
/// there has no release speed or ordering from after the cut.
#[test]
fn capture_keeps_only_releases_up_to_the_chosen_end() {
    let song = Song::new(steady(48_000, 120), vec![], vec![vec![]]).unwrap();
    let down = [on(48, 40_000, -335_544), on(76, 52_428, i32::MAX)];
    for block in [32, 64, 128, 256, 512, 1_024] {
        let margin = Latency::new(block + 96);
        let end = q(2_048, 24_000);
        for (frame, until, released) in [
            (2_047, end, true),
            (2_048, end, true),
            (2_049, end, false),
            // Half a frame earlier. Same rendered end, different touch.
            (2_048, q(4_095, 48_000), false),
        ] {
            let mut live = Performance::new(&song);
            let mut send = |when, event| {
                let heard = at(when + i64::from(margin.get()));
                live.press(0, heard, margin, event);
            };
            send(1_024, down[0]);
            send(1_024, down[1]);
            send(frame, off(76, 65_535));
            send(frame, off(48, 1));
            let taken = live.capture(&song, until).unwrap();
            let [first, second] = if released {
                [(frame, off(76, 65_535)), (frame, off(48, 1))]
            } else {
                [(2_048, off(48, 0)), (2_048, off(76, 0))]
            };
            let expected = [(1_024, down[0]), (1_024, down[1]), first, second];
            let replay = play(&mut Performance::new(&taken), &taken, 2_050);
            assert_eq!(
                replay, expected,
                "block {block}, release {frame}, cut {until:?}"
            );
        }
    }
}

/// There need not be room in a beat to name an event outside this take.
#[test]
fn the_take_can_end_before_a_release_too_far_away_to_write() {
    let song = Song::new(steady(48_000, 127), vec![], vec![vec![]]).unwrap();
    let mut live = Performance::new(&song)
        .in_loop(Loop::new(q(0, 1), q(4, 1)).unwrap())
        .unwrap();
    let start = on(61, 20_000, -1);
    live.press(0, at(0), NOW, start);
    live.press(0, at(i64::MAX - 20), NOW, off(61, 65_535));
    let taken = live.capture(&song, q(127, 2_880)).unwrap();
    let events = play(&mut Performance::new(&taken), &taken, 1_010);
    assert_eq!(events, [(0, start), (1_000, off(61, 0))]);
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: u64) -> i64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        i64::try_from(self.0 % sides).expect("small")
    }

    /// Few enough that two are often the same.
    fn strength(&mut self) -> u16 {
        u16::try_from(self.below(4)).expect("small") * 21_845
    }

    fn tuning(&mut self) -> i32 {
        i32::try_from(self.below(3)).expect("small") - 1
    }

    fn key(&mut self) -> u8 {
        60 + u8::try_from(self.below(4)).expect("small")
    }

    /// Notes of all lengths on a few keys, with rests between them or none.
    fn clip(&mut self) -> Clip {
        let mut notes = vec![];
        for key in 60..64 {
            let mut from = self.below(20);
            while from < 60 {
                let length = 1 + self.below(20);
                notes.push(Note {
                    at: q(from, 7),
                    length: q(length, 7),
                    key,
                    velocity: Velocity::new(self.strength()),
                    release: Velocity::new(self.strength()),
                    tuning: Tuning::new(self.tuning()),
                    ..Note::default()
                });
                from += length + self.below(2) * self.below(30);
            }
        }
        Clip::new(q(80, 7), notes).expect("a valid clip")
    }
}

/// One note as an instrument plays it: from when to when, its key, how hard and how
/// far from its pitch, and how it was let go.
type Heard = (i64, i64, u8, Velocity, Tuning, Velocity);

/// What an instrument makes of what it is told, one frame after another. Pressing a
/// key that is down starts it again, and letting go of one that is up does nothing.
fn heard(mut events: Vec<(i64, NoteEvent)>, end: i64) -> Vec<Heard> {
    // On one frame keys go up first. Of two that press the same one, the harder is
    // told last.
    events.sort_by_key(|&(frame, event)| match event {
        NoteEvent::Off { key, velocity } => (frame, 0, key, velocity, Tuning::NONE),
        NoteEvent::On {
            key,
            velocity,
            tuning,
        } => (frame, 1, key, velocity, tuning),
    });
    let (mut notes, mut down) = (vec![], [None; 128]);
    let mut stop = |down: &mut Option<_>, frame, key, release| {
        if let Some((since, velocity, tuning)) = down.take()
            && since < frame
        {
            notes.push((since, frame, key, velocity, tuning, release));
        }
    };
    for (frame, event) in events {
        match event {
            NoteEvent::Off { key, velocity } => {
                stop(&mut down[usize::from(key)], frame, key, velocity);
            }
            NoteEvent::On {
                key,
                velocity,
                tuning,
            } => {
                stop(&mut down[usize::from(key)], frame, key, Velocity::NONE);
                down[usize::from(key)] = Some((frame, velocity, tuning));
            }
        }
    }
    for (key, down) in (0..).zip(&mut down) {
        stop(down, end, key, Velocity::NONE);
    }
    notes.sort_unstable();
    notes
}

/// Clips are launched, stopped and played over, and the take is played by somebody
/// who knows nothing of all that.
#[test]
fn random_playing_is_captured_with_every_touch() {
    const FRAMES: i64 = 1_000;
    let (mut by_hand, mut notes) = (0, 0);
    for seed in 1..=400 {
        let mut dice = Dice(seed);
        let clips = vec![dice.clip(), dice.clip()];
        let song = song(clips, vec![vec![placed(0, 0, 9), placed(1, 11, 30)]]);
        let mut performance = Performance::new(&song);
        if seed % 3 == 0 {
            let looping = Loop::new(q(2, 1), q(7 + dice.below(5), 1)).unwrap();
            performance = performance.in_loop(looping).unwrap();
        }
        for _ in 0..3 {
            let action = match dice.below(4) {
                0 => Action::Stop,
                1 => Action::BackToArrangement,
                clip => Action::Launch(ClipId::new(u32::try_from(clip).unwrap() - 2)),
            };
            let beat = q(dice.below(140), 7);
            performance
                .commit(&song, &Scene(vec![action]), beat)
                .unwrap();
        }
        let mut told = play(&mut performance, &song, FRAMES);
        let mut frame = 0;
        for _ in 0..dice.below(12) {
            frame += dice.below(90);
            let (key, up) = (dice.key(), frame + 1 + dice.below(60));
            let down = on(key, dice.strength(), dice.tuning());
            for (frame, event) in [(frame, down), (up, off(key, dice.strength()))] {
                if frame < FRAMES {
                    let sent = performance.press(0, at(frame), NOW, event);
                    told.push((sent.expect("it is in the past").get(), event));
                }
            }
            (frame, by_hand) = (up, by_hand + 1);
        }
        let end = song.tempo().quarters_at(ProjectFrame::new(FRAMES));
        let taken = performance.capture(&song, end).unwrap();
        let replay = play(&mut Performance::new(&taken), &taken, FRAMES);
        let (told, replay) = (heard(told, FRAMES), heard(replay, FRAMES));
        // Whether a note that is cut at the very end was let go nobody can tell.
        let open = |notes: Vec<Heard>| -> Vec<Heard> {
            let ends = |mut note: Heard| {
                if note.1 == FRAMES {
                    note.5 = Velocity::NONE;
                }
                note
            };
            notes.into_iter().map(ends).collect()
        };
        let (told, replay) = (open(told), open(replay));
        assert_eq!(told, replay, "seed {seed}");
        notes += told.len();
    }
    assert!(by_hand > 1_500 && notes > 10_000, "{by_hand}, {notes}");
}

#[test]
fn a_chord_keeps_the_order_of_each_hand_on_the_way_down_and_up() {
    let empty = song(vec![], vec![vec![]]);
    let ways = [
        [10, 30, 50],
        [10, 50, 30],
        [30, 10, 50],
        [30, 50, 10],
        [50, 10, 30],
        [50, 30, 10],
    ];
    for down in ways {
        for up in ways {
            let mut live = Performance::new(&empty);
            let expected = down
                .map(|key| (40, on(key, 12_000, 1)))
                .into_iter()
                .chain(up.map(|key| (80, off(key, 200))))
                .collect::<Vec<_>>();
            for &(frame, event) in &expected {
                live.press(0, at(frame), NOW, event);
            }
            assert_eq!(play(&mut live, &empty, 100), expected);
            let take = live.capture(&empty, q(4, 1)).unwrap();
            let mut replay = Performance::new(&take);
            let got = [40, 41, 80, 81, 100]
                .into_iter()
                .flat_map(|end| play(&mut replay, &take, end))
                .collect::<Vec<_>>();
            assert_eq!(got, expected);
        }
    }
}

#[test]
fn one_key_can_go_down_before_another_comes_up_on_the_same_frame() {
    let empty = song(vec![], vec![vec![]]);
    let mut live = Performance::new(&empty);
    let expected = [
        (10, on(32, 35_000, -8)),
        (30, on(60, 23_000, 9)),
        (30, off(32, 12)),
        (30, on(32, 33_000, -99)),
        (50, off(32, 6)),
        (70, off(60, 0)),
    ];
    for (frame, event) in expected {
        live.press(0, at(frame), NOW, event);
    }
    let take = live.capture(&empty, q(4, 1)).unwrap();
    assert_eq!(play(&mut Performance::new(&take), &take, 100), expected);
    assert_eq!(play(&mut live, &empty, 100), expected);
}

/// A take only writes one of the two starts on key 50. The harder
/// one should still reach an instrument after the other pitches.
#[test]
fn a_chord_can_land_between_two_strikes_on_one_key() {
    let written = song(vec![long()], vec![vec![placed(0, 0, 8)]]);
    let mut live = Performance::new(&written);
    for event in [on(65, 22_222, 17), on(50, 12_345, 8)] {
        live.press(0, at(50), NOW, event);
    }
    assert_eq!(
        play(&mut live, &written, 100),
        [
            (50, on(50, 12_345, 8)),
            (50, on(65, 22_222, 17)),
            (50, on(50, 60_000, 1 << 20)),
        ]
    );
    let take = live.capture(&written, q(8, 1)).unwrap();
    assert_eq!(
        play(&mut Performance::new(&take), &take, 100),
        [(50, on(65, 22_222, 17)), (50, on(50, 60_000, 1 << 20)),]
    );
}

#[test]
fn every_key_can_change_hands_on_one_frame_and_survive_another_take() {
    let empty = song(vec![], vec![vec![]]);
    let mut live = Performance::new(&empty);
    let mut expected = vec![];
    for key in (0..128).rev() {
        expected.push((50, on(key, 30_000, 7)));
    }
    for key in (0..128).rev() {
        expected.push((100, off(key, 31)));
        expected.push((100, on(key, 40_000, 9)));
    }
    for key in 0..128 {
        expected.push((150, off(key, 17)));
    }
    for &(frame, event) in &expected {
        live.press(0, at(frame), NOW, event);
    }
    let take = live.capture(&empty, q(4, 1)).unwrap();
    assert_eq!(play(&mut Performance::new(&take), &take, 200), expected);
    let mut next = Performance::new(&take);
    for (frame, event) in [(160, on(73, 20_000, -4)), (170, off(73, 19))] {
        next.press(0, at(frame), NOW, event);
        expected.push((frame, event));
    }
    let twice = next.capture(&take, q(4, 1)).unwrap();
    assert_eq!(play(&mut Performance::new(&twice), &twice, 200), expected);
}

/// The first lasts one frame at twice this sample rate. At this rate
/// the two attacks both round to 50. The earlier release moves to 51.
fn close_pair() -> Song {
    let first = Note {
        key: 60,
        at: q(99, 100),
        length: q(1, 100),
        velocity: Velocity::new(21_000),
        tuning: Tuning::new(-7),
        release: Velocity::new(411),
        ..Note::default()
    };
    let second = Note {
        key: 60,
        at: q(1, 1),
        length: q(1, 1),
        velocity: Velocity::new(49_000),
        tuning: Tuning::new(9),
        release: Velocity::new(228),
        ..Note::default()
    };
    let fields = [
        ((60, first.at), "one".into()),
        ((60, second.at), "two".into()),
    ]
    .into();
    let clip = Clip::new(q(4, 1), vec![first, second])
        .expect("two adjacent notes")
        .with_note_fields(fields);
    song(vec![clip], vec![vec![placed(0, 0, 4)]])
}

#[test]
fn a_take_keeps_the_exact_pair_around_a_chord_and_another_strike_later() {
    let source = close_pair();
    let mut live = Performance::new(&source);
    for (frame, event) in [
        (50, on(48, 30_000, 0)),
        (75, off(48, 7)),
        (150, on(60, 38_000, 3)),
        (175, off(60, 11)),
    ] {
        live.press(0, at(frame), NOW, event);
    }
    let heard = [
        (50, on(60, 21_000, -7)),
        (50, on(60, 49_000, 9)),
        (50, on(48, 30_000, 0)),
        (51, off(60, 411)),
        (75, off(48, 7)),
        (100, off(60, 228)),
        (150, on(60, 38_000, 3)),
        (175, off(60, 11)),
    ];
    assert_eq!(play(&mut live, &source, 200), heard);
    let take = live.capture(&source, q(4, 1)).unwrap();
    assert_eq!(play(&mut Performance::new(&take), &take, 200), heard);
    let clip = take.clip(take.track(0)[0].clip).unwrap();
    let kept: Vec<_> = clip
        .notes()
        .iter()
        .filter(|n| n.key == 60)
        .map(|n| (n.at, n.length, clip.note_fields(n).map(AsRef::as_ref)))
        .collect();
    assert_eq!(
        kept,
        [
            (q(99, 100), q(1, 100), Some("one")),
            (q(1, 1), q(1, 1), Some("two")),
            (q(3, 1), q(1, 2), None)
        ]
    );
}

#[test]
fn an_attack_that_really_overlaps_another_can_still_sound_for_a_frame() {
    let source = close_pair();
    let mut live = Performance::new(&source);
    live.press(0, at(50), NOW, on(60, 55_000, 5));
    live.press(0, at(90), NOW, off(60, 0));
    let take = live.capture(&source, q(4, 1)).unwrap();
    assert_eq!(
        play(&mut Performance::new(&take), &take, 200),
        [(50, on(60, 55_000, 5)), (51, off(60, 411))]
    );
}

#[test]
fn the_harder_of_two_live_strikes_keeps_the_last_place_in_a_chord() {
    let song = song(vec![], vec![vec![]]);
    let mut live = Performance::new(&song);
    for event in [on(60, 50_000, -7), on(72, 20_000, 3), on(60, 10_000, 16)] {
        live.press(0, at(12), NOW, event);
    }
    let mut late = live.picked_up(&[at(20)], &[]);
    assert_eq!(
        play(&mut late, &song, 32),
        [(20, on(72, 20_000, 3)), (20, on(60, 50_000, -7))]
    );
    let take = live.capture(&song, q(4, 1)).unwrap();
    assert_eq!(
        play(&mut Performance::new(&take), &take, 32),
        [(12, on(72, 20_000, 3)), (12, on(60, 50_000, -7))]
    );
}

#[test]
fn a_new_strike_right_after_a_pair_does_not_merge_the_pair() {
    let song = close_pair();
    let mut live = Performance::new(&song);
    live.press(0, at(100), NOW, on(60, 30_000, 1));
    live.press(0, at(150), NOW, off(60, 10));
    let take = live.capture(&song, q(4, 1)).unwrap();
    let clip = take.clip(take.track(0)[0].clip).unwrap();
    assert_eq!(clip.notes().len(), 3);
    assert_eq!(clip.notes()[0].at, q(99, 100));
    assert_eq!(clip.notes()[1].length, q(1, 1));
    assert_eq!(clip.notes()[2].at, q(2, 1));
}

#[test]
fn recording_sound_preserves_both_short_notes_and_their_unknown_fields() {
    let song = close_pair();
    let mut live = Performance::new(&song);
    live.record(0, 7, at(130));
    live.end_recording(0, at(180));
    let take = live.take(&song, q(4, 1)).unwrap();
    let clip = take.clip(take.track(0)[0].clip).unwrap();
    assert_eq!(clip.cuts().len(), 1);
    assert_eq!(clip.notes().len(), 2);
    assert_eq!(clip.notes()[0].at, q(99, 100));
    assert_eq!(clip.notes()[0].length, q(1, 100));
    assert_eq!(clip.notes()[1].length, q(1, 1));
    for (note, word) in clip.notes().iter().zip(["one", "two"]) {
        assert_eq!(clip.note_fields(note).map(AsRef::as_ref), Some(word));
    }
}

#[path = "touch/pickup.rs"]
mod pickup;

#[path = "touch/handed.rs"]
mod handed;

#[path = "touch/chance.rs"]
mod chance;
