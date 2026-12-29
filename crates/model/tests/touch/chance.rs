use std::num::NonZeroU32;

use model::{Chance, Placement};
use timing::Rolls;

use super::{
    Clip, NOW, NoteEvent, Performance, Song, at, long, off, on, placed, play, q, song, steady,
};

const SONG: NoteEvent = on(50, 60_000, 1 << 20);
const HAND: NoteEvent = on(50, 22_000, 123);

fn voice(thousandths: u16) -> Clip {
    long()
        .with_chances([(
            (q(1, 1), 50),
            Chance {
                number: NonZeroU32::new(17).expect("note 17"),
                turn: 0,
                thousandths,
            },
        )])
        .expect("a chance")
}

fn roll(seed: u64, turn: i64, start: i64, count: i64) -> Placement {
    Placement {
        rolls: Rolls { seed, turn },
        ..placed(0, 8 * start, 8 * count)
    }
}

#[test]
fn a_miss_has_no_release_and_a_seek_into_a_hit_keeps_its_touch() {
    for (seed, heard) in [(2200, true), (1618, false)] {
        let song = song(vec![voice(500)], vec![vec![roll(seed, 0, 0, 1)]]);
        let mut live = Performance::new(&song);
        live.press(0, at(100), NOW, HAND);
        let mut jumped = live.picked_up(&[at(80)], &[]);
        let end = if heard {
            vec![(50, SONG), (100, HAND), (350, off(50, 7))]
        } else {
            vec![(100, HAND)]
        };
        assert_eq!(play(&mut live, &song, 400), end);
        let attacks = if heard { vec![(80, SONG)] } else { vec![] };
        assert_eq!(play(&mut jumped, &song, 100), attacks);
        let mut later = live.picked_up(&[at(400)], &[]);
        let held = if heard { vec![] } else { vec![(400, HAND)] };
        assert_eq!(play(&mut later, &song, 401), held);
    }
}

fn sparse(count: i64, first: bool) -> Song {
    // Independently tabulated for seed 42, number 17. Turn 24,649 rolls
    // zero, none of the next 6,234 do. Repeat those misses in full.
    let pieces = (0..count)
        .step_by(6234)
        .map(|start| {
            let turn = if start == 0 && first { 24649 } else { 24650 };
            roll(42, turn, start, 6234.min(count - start))
        })
        .collect();
    Song::new(steady(48_000, 120), vec![voice(1)], vec![pieces]).expect("many repeats")
}

#[test]
fn after_39998_misses_the_first_release_still_counts() {
    let other = on(61, 29_000, 0);
    let start = 192_000 * 39_999;
    let empty = Song::new(steady(48_000, 120), vec![], vec![vec![]]).unwrap();
    for first in [true, false] {
        let song = sparse(40_000, first);
        for sent in [256, 43_000] {
            let mut live = Performance::new(&song);
            live.press(0, at(20), NOW, other);
            live.press(0, at(42_000), NOW, HAND);
            play(&mut live, &song, sent);
            let mut last = live.picked_up(&[at(start)], &[]);
            let mut expected = vec![(start, other)];
            if !first {
                expected.push((start, HAND));
            }
            assert_eq!(play(&mut last, &song, start + 128), expected);
            last.follow(&song, &empty, at(start + 128)).unwrap();
            let take = last.capture(&empty, q(12, 1)).unwrap();
            let mut written = vec![(20, other), (42_000, HAND)];
            if first {
                written.push((168_000, off(50, 7)));
            }
            assert_eq!(play(&mut Performance::new(&take), &take, 288_000), written);
        }
    }
}

#[test]
fn empty_turns_also_cost_work_and_a_refused_entry_changes_nothing() {
    let start = 192_000 * 530_000;
    let song = sparse(530_002, false);
    let mut live = Performance::new(&song);
    live.press(0, at(42_000), NOW, HAND);
    play(&mut live, &song, 43_000);
    let mut last = live.picked_up(&[at(start)], &[]);
    let before = last.clone();
    assert_eq!(
        last.play(&song, 0, at(start + 128)).unwrap_err(),
        timing::OutOfRange
    );
    assert_eq!(last, before);
    assert_eq!(play(&mut live, &song, 192_000), []);
}

#[test]
fn never_is_cheap_even_across_millions_of_turns() {
    let end = 192_000 * 4_000_000;
    let song = Song::new(
        steady(48_000, 120),
        vec![voice(0)],
        vec![vec![roll(42, 0, 0, 4_000_001)]],
    )
    .unwrap();
    let mut live = Performance::new(&song);
    live.press(0, at(42_000), NOW, HAND);
    play(&mut live, &song, 43_000);
    let mut last = live.picked_up(&[at(end)], &[]);
    assert_eq!(play(&mut last, &song, end + 128), [(end, HAND)]);
}

fn play_take(take: &Song, end: i64) -> Vec<(i64, NoteEvent)> {
    play(&mut Performance::new(take), take, end)
}

#[test]
fn a_silent_launch_turn_owns_its_time_and_its_sound() {
    let source = voice(500)
        .with_origin(42)
        .with_file_cuts(vec![(
            model::Cut {
                sound: 9,
                from: 77,
                ..model::Cut::default()
            },
            Some(79),
        )])
        .unwrap();
    let song = song(vec![long(), source], vec![vec![placed(0, 0, 32)]]);
    let mut live = Performance::new(&song);
    let scene = model::Scene(vec![model::Action::Launch(model::ClipId::new(1))]);
    live.commit(&song, &scene, q(3, 2)).unwrap();
    // The Arrangement yields a held key to the launch. Draws 88, 772, 436.
    let expected = [
        (50, SONG),
        (75, off(50, 7)),
        (125, SONG),
        (425, off(50, 7)),
        (925, SONG),
        (1225, off(50, 7)),
    ];
    assert_eq!(play(&mut live, &song, 1275), expected);
    let take = live.take(&song, q(51, 2)).unwrap();
    assert_eq!(play_take(&take, 1275), expected);
    assert_eq!(take.track(0).len(), 5);
    for (i, n) in [1, 0, 1].into_iter().enumerate() {
        let piece = &take.track(0)[i + 1];
        let clip = take.clip(piece.clip).unwrap();
        assert_ne!(piece.clip, model::ClipId::new(1));
        assert_eq!(clip.origin(), None);
        assert_eq!(clip.notes().len(), n);
        assert!(!clip.has_chance());
        assert_eq!(clip.cuts()[0].sound, 9);
        assert_eq!(clip.file_frame(0), Some(79));
    }
    let rest = &take.track(0)[4];
    assert_eq!(
        (rest.clip, rest.at, rest.offset),
        (model::ClipId::new(0), q(51, 2), q(3, 2))
    );
}

#[test]
fn each_pass_keeps_its_own_notes_before_a_key_is_written_over_them() {
    let song = song(vec![voice(500)], vec![vec![roll(42, 0, 0, 1)]]);
    let mut live = Performance::new(&song)
        .in_loop(timing::Loop::new(q(0, 1), q(8, 1)).unwrap())
        .unwrap();
    live.press(0, at(460), NOW, HAND);
    live.press(0, at(770), NOW, off(50, 21));
    let expected = [
        (50, SONG),
        (350, off(50, 7)),
        (460, HAND),
        (770, off(50, 21)),
    ];
    assert_eq!(play(&mut live, &song, 1200), expected);
    let whole = live.capture(&song, q(24, 1)).unwrap();
    assert_eq!(play_take(&whole, 1200), expected);
    let passes = live.takes(&song, q(24, 1)).unwrap();
    assert_eq!(passes.len(), 3);
    for take in passes {
        let want = match take.pass {
            0 => vec![(50, SONG), (350, off(50, 7))],
            1 => vec![(60, HAND), (370, off(50, 21))],
            2 => vec![],
            _ => unreachable!(),
        };
        assert_eq!(play_take(&take.song, 400), want);
        for p in take.song.track(0) {
            assert!(!take.song.clip(p.clip).unwrap().has_chance());
        }
    }
}

#[test]
fn starting_and_stopping_mid_note_keep_other_turns_live() {
    let song = song(vec![voice(500)], vec![vec![roll(42, 0, 0, 6)]]);
    let live = Performance::new(&song).starting_at(q(10, 1));
    let take = live.take(&song, q(11, 1)).unwrap();
    let p = take.track(0);
    assert_eq!(p.len(), 3);
    assert_eq!(p[0], roll(42, 0, 0, 1));
    assert_eq!(p[2], roll(42, 2, 2, 4));
    assert_eq!(take.clip(p[1].clip).unwrap().notes(), long().notes());
    // Turns 0, 1, 2, 3 and 5 roll below 500. No new attack at stop.
    let expected: Vec<_> = [0, 1, 2, 3, 5]
        .into_iter()
        .flat_map(|i| [(400 * i + 50, SONG), (400 * i + 350, off(50, 7))])
        .collect();
    assert_eq!(play_take(&take, 2400), expected);
}

#[test]
fn even_turns_of_silence_count_towards_the_take_limit() {
    let song = song(vec![voice(0)], vec![vec![roll(42, 0, 0, 33_000)]]);
    let live = Performance::new(&song);
    assert_eq!(
        live.take(&song, q(33_000 * 8, 1)).unwrap_err(),
        model::SongError::OutOfRange
    );
    let short = live.take(&song, q(8, 1)).unwrap();
    assert_eq!(short.track(0)[1], roll(42, 1, 1, 32_999));
    assert_eq!(short.clip(short.track(0)[0].clip).unwrap().notes(), []);
}

fn launched(clip: Clip) -> (Song, Performance) {
    let song = song(vec![clip.with_origin(42)], vec![vec![]]);
    let mut live = Performance::new(&song);
    let scene = model::Scene(vec![model::Action::Launch(model::ClipId::new(0))]);
    live.commit(&song, &scene, q(0, 1)).expect("launch");
    (song, live)
}

#[test]
fn editing_the_source_does_not_put_a_note_in_a_turn_that_missed() {
    // Clip 42, beat 0. Turn 1 drew 726. It must stay silent.
    let (before, mut live) = launched(voice(500));
    let (after, _) = launched(voice(800));
    let first = [(50, SONG), (350, off(50, 7))];
    assert_eq!(play(&mut live, &before, 800), first);
    live.follow(&before, &after, at(800)).unwrap();
    let final_turn = [(850, SONG), (1150, off(50, 7))];
    assert_eq!(play(&mut live, &after, 1200), final_turn);
    let take = live.take(&after, q(24, 1)).unwrap();
    assert_eq!(play_take(&take, 1200), [first, final_turn].concat());
}

#[test]
fn identical_hits_across_a_live_edit_keep_their_own_release() {
    let source = voice(500);
    let mut changed = source.notes()[0];
    changed.release = touch::Velocity::new(1234);
    let next = Clip::new(q(8, 1), vec![changed])
        .unwrap()
        .with_chances([((changed.at, changed.key), source.chance(0).unwrap())])
        .unwrap();
    let (before, mut live) = launched(source);
    let (after, _) = launched(next);
    // Launch 42 at zero. Draws 217, 726, 452 and 228.
    let mut played = play(&mut live, &before, 800);
    live.follow(&before, &after, at(800)).unwrap();
    played.extend(play(&mut live, &after, 1600));
    let expected = [
        (50, SONG),
        (350, off(50, 7)),
        (850, SONG),
        (1150, off(50, 1234)),
        (1250, SONG),
        (1550, off(50, 1234)),
    ];
    assert_eq!(played, expected);
    let take = live.take(&after, q(32, 1)).unwrap();
    assert_eq!(play_take(&take, 1600), expected);
}

#[test]
fn a_live_edit_cannot_invent_a_past_attack_or_change_its_touch() {
    for (before, after, expected) in [
        (500, 0, vec![(50, SONG), (150, NoteEvent::off(50))]),
        (0, 500, vec![]),
        (500, 750, vec![(50, SONG), (350, off(50, 7))]),
    ] {
        let (before, mut live) = launched(voice(before));
        let (after, _) = launched(voice(after));
        let mut heard = play(&mut live, &before, 150);
        live.follow(&before, &after, at(150)).unwrap();
        heard.extend(play(&mut live, &after, 400));
        assert_eq!(heard, expected);
        let take = live.take(&after, q(8, 1)).unwrap();
        assert_eq!(play_take(&take, 400), expected);
    }
}

#[test]
fn changing_the_cycle_keeps_the_first_held_attack_and_the_next_real_turn() {
    let old = voice(500);
    let mut short = old.notes()[0];
    short.length = q(2, 1);
    let draw = old.chance(0).unwrap();
    let (before, mut live) = launched(old);
    let (after, _) = launched(
        Clip::new(q(4, 1), vec![short])
            .unwrap()
            .with_chances([((short.at, short.key), draw)])
            .unwrap(),
    );
    let mut heard = play(&mut live, &before, 120);
    live.follow(&before, &after, at(120)).unwrap();
    heard.extend(play(&mut live, &after, 800));
    // A held note is now shorter. Turns 1, 2 and 3 draw 726,452,228.
    let expected = [
        (50, SONG),
        (150, off(50, 7)),
        (450, SONG),
        (550, off(50, 7)),
        (650, SONG),
        (750, off(50, 7)),
    ];
    assert_eq!(heard, expected);
    let take = live.take(&after, q(16, 1)).unwrap();
    assert_eq!(play_take(&take, 800), expected);
    let pieces: Vec<_> = take.track(0).iter().map(|p| (p.at, p.length)).collect();
    assert_eq!(pieces, [0, 4, 8, 12].map(|beat| (q(beat, 1), q(4, 1))));
}

#[test]
fn launching_at_three_halves_is_different_from_launching_at_zero() {
    // Draws 88 and 217, on opposite sides of 150.
    let source = voice(150).with_origin(42);
    let song = song(vec![source], vec![vec![]]);
    for (beat, expected) in [
        (q(3, 2), vec![(125, SONG), (425, off(50, 7))]),
        (q(0, 1), vec![]),
    ] {
        let mut live = Performance::new(&song);
        let scene = model::Scene(vec![model::Action::Launch(model::ClipId::new(0))]);
        live.commit(&song, &scene, beat).unwrap();
        assert_eq!(play(&mut live, &song, 475), expected);
        let take = live.take(&song, q(19, 2)).unwrap();
        assert_eq!(play_take(&take, 475), expected);
    }
}

fn short() -> Song {
    let note = model::Note {
        at: q(1, 2),
        length: q(1, 4),
        ..long().notes()[0]
    };
    let voice = Clip::new(q(1, 1), vec![note])
        .expect("one beat")
        .with_chances([(
            (note.at, note.key),
            Chance {
                number: NonZeroU32::new(17).expect("note 17"),
                turn: 0,
                thousandths: 400,
            },
        )])
        .expect("a chance");
    song(vec![voice], vec![vec![roll(42, 0, 0, 1)]])
}

#[test]
fn completing_a_bar_of_keys_or_tape_never_adds_a_missed_note() {
    // At 40%, turns 0, 2 and 3 sound in the first bar. Capture
    // stops early in turn 0 or starts and ends inside turn 2.
    for first in [0, 100] {
        for tape in [false, true] {
            let song = short();
            let mut live = Performance::new(&song).starting_at(q(first, 50));
            let mut expected = vec![
                (25, SONG),
                (38, off(50, 7)),
                (125, SONG),
                (138, off(50, 7)),
                (175, SONG),
                (188, off(50, 7)),
            ];
            if tape {
                live.record(0, 7, at(first + 5));
                live.end_recording(0, at(first + 10));
            } else {
                let press = on(61, 18_000, 0);
                let release = off(61, 91);
                live.press(0, at(first + 5), NOW, press);
                live.press(0, at(first + 10), NOW, release);
                expected.extend([(first + 5, press), (first + 10, release)]);
                expected.sort_by_key(|event| event.0);
            }
            let take = live.take(&song, q(first + 20, 50)).unwrap();
            assert_eq!(play_take(&take, 200), expected, "{first}, tape {tape}");
            let first_clip = take.clip(take.track(0)[0].clip).unwrap();
            assert_eq!(first_clip.cuts().len(), usize::from(tape));
            assert_eq!(first_clip.length(), q(4, 1));
            let tail = *take.track(0).last().unwrap();
            assert_eq!(tail.at, q(4, 1));
            assert_eq!(tail.rolls, Rolls { seed: 42, turn: 4 });
            assert!(take.clip(tail.clip).unwrap().has_chance());
        }
    }
}

#[test]
fn a_missed_note_across_the_next_bar_does_not_enlarge_the_overdub() {
    for (seed, length) in [(1618, 4), (2200, 8)] {
        let p = Placement {
            at: q(1, 1),
            ..roll(seed, 0, 0, 1)
        };
        let song = song(vec![voice(500)], vec![vec![p]]);
        let mut live = Performance::new(&song);
        live.record(0, 8, at(1));
        live.end_recording(0, at(10));
        let take = live.take(&song, q(1, 2)).unwrap();
        assert_eq!(take.track(0)[0].length, q(length, 1));
        let expected = if length == 4 {
            vec![]
        } else {
            vec![(100, SONG), (400, off(50, 7))]
        };
        assert_eq!(play_take(&take, 450), expected);
    }
}

#[test]
fn the_extra_space_in_a_recorded_bar_counts_misses_too() {
    let template = long().notes()[0];
    let notes = |count| {
        (0..count)
            .map(|i| model::Note {
                at: q(i, 16384),
                length: q(1, 16384),
                ..template
            })
            .collect()
    };
    let draw = Chance {
        number: NonZeroU32::new(17).unwrap(),
        turn: 0,
        thousandths: 0,
    };
    let clip = |count| {
        Clip::new(q(1, 64), notes(count))
            .unwrap()
            .with_chances((0..count).map(|i| ((q(i, 16384), 50), draw)))
            .unwrap()
    };
    let take = |count| {
        let song = Song::new(
            steady(48000, 120),
            vec![clip(count)],
            vec![vec![roll(42, 0, 0, 1)]],
        )
        .unwrap();
        let mut live = Performance::new(&song);
        live.record(0, 9, at(1));
        live.end_recording(0, at(2));
        live.take(&song, q(1, 256))
    };
    // One turn is written for the take and the other 255 complete
    // its bar. With 191 notes this costs exactly 49,152 units.
    assert!(!take(190).unwrap().near_take_limit());
    assert!(take(191).unwrap().near_take_limit());
    assert_eq!(take(256).unwrap_err(), model::SongError::OutOfRange);
}

#[test]
fn rerolling_one_placement_mid_play_keeps_the_past_and_only_changes_its_own_draw() {
    let score = |seed| {
        song(
            vec![voice(500)],
            vec![vec![roll(42, 0, 0, 1), roll(seed, 0, 1, 2)]],
        )
    };
    for (early, late, edge, expected) in [
        (2200, 1618, 800, vec![(450, SONG), (750, off(50, 7))]),
        (1618, 2200, 800, vec![(850, SONG), (1150, off(50, 7))]),
        (
            2200,
            1618,
            510,
            vec![(450, SONG), (510, NoteEvent::off(50))],
        ),
        (1618, 2200, 510, vec![(850, SONG), (1150, off(50, 7))]),
    ] {
        let before = score(early);
        let after = score(late);
        let mut live = Performance::new(&before);
        let mut heard = play(&mut live, &before, edge);
        live.follow(&before, &after, at(edge)).unwrap();
        heard.extend(play(&mut live, &after, 1200));
        let mut full = vec![(50, SONG), (350, off(50, 7))];
        full.extend(expected);
        assert_eq!(heard, full, "live {early} to {late} at {edge}");
        let take = live.take(&after, q(24, 1)).unwrap();
        assert_eq!(
            play_take(&take, 1200),
            full,
            "capture {early} to {late} at {edge}"
        );
    }
}

#[test]
fn a_launched_note_held_across_a_return_is_not_drawn_again_when_an_instrument_joins() {
    // Clip 42 launched at beat zero draws 217 for the first long
    // note. A new draw at the pickup instead would be 243 and miss.
    let (song, live) = launched(voice(230));
    let live = live
        .in_loop(timing::Loop::new(q(0, 1), q(4, 1)).unwrap())
        .unwrap();
    let mut picked = live.picked_up(&[at(240)], &[]);
    assert_eq!(play(&mut picked, &song, 270), [(240, SONG)]);
    picked.follow(&song, &song, at(270)).unwrap();
    assert_eq!(play(&mut picked, &song, 400), [(350, off(50, 7))]);
}

#[test]
fn growing_on_the_old_boundary_never_adds_the_middle_of_a_note() {
    for chance in [500, 0] {
        let old = voice(chance);
        let mut short = old.notes()[0];
        short.length = q(2, 1);
        let draw = old.chance(0).unwrap();
        let (before, mut live) = launched(
            Clip::new(q(4, 1), vec![short])
                .unwrap()
                .with_chances([((short.at, short.key), draw)])
                .unwrap(),
        );
        let (after, _) = launched(voice(500));
        let mut heard = play(&mut live, &before, 200);
        live.follow(&before, &after, at(200)).unwrap();
        heard.extend(play(&mut live, &after, 400));
        let expected = if chance == 0 {
            vec![]
        } else {
            vec![(50, SONG), (150, off(50, 7))]
        };
        assert_eq!(heard, expected);
        let take = live.take(&after, q(8, 1)).unwrap();
        assert_eq!(play_take(&take, 400), expected);
    }
}

#[test]
fn the_same_draw_after_a_live_edit_uses_the_new_sound_and_file_frame() {
    let sounding = |chance, sound, from, frame| {
        voice(chance)
            .with_file_cuts(vec![(
                model::Cut {
                    sound,
                    from,
                    ..model::Cut::default()
                },
                Some(frame),
            )])
            .expect("paired origins")
    };
    let (before, mut live) = launched(sounding(500, 9, 77, 79));
    let (after, _) = launched(sounding(800, 11, 277, 281));
    let mut played = play(&mut live, &before, 800);
    live.follow(&before, &after, at(800)).unwrap();
    played.extend(play(&mut live, &after, 1600));
    // Clip 42 at zero draws 217, 726, 452, 228. The same hit
    // on either side of the edit belongs to a different source.
    let expected = [
        (50, SONG),
        (350, off(50, 7)),
        (850, SONG),
        (1150, off(50, 7)),
        (1250, SONG),
        (1550, off(50, 7)),
    ];
    assert_eq!(played, expected);
    let take = live.take(&after, q(32, 1)).unwrap();
    assert_eq!(play_take(&take, 1600), expected);
    assert_eq!(take.track(0).len(), 4);
    for (turn, p) in take.track(0).iter().enumerate() {
        let clip = take.clip(p.clip).unwrap();
        let cut = &clip.cuts()[0];
        let origin = if turn < 2 {
            (9, 77, Some(79))
        } else {
            (11, 277, Some(281))
        };
        assert_eq!((cut.sound, cut.from, clip.file_frame(0)), origin);
    }
}

#[test]
fn a_65th_attack_follows_the_edited_release_and_cut_on_the_next_hit() {
    let chord = |release, sound, frame| {
        let mut notes: Vec<_> = (60..124)
            .map(|key| model::Note {
                key,
                length: q(1, 2),
                velocity: touch::Velocity::new(45_000),
                release: touch::Velocity::new(400),
                ..model::Note::default()
            })
            .collect();
        notes.push(model::Note {
            release: touch::Velocity::new(release),
            ..long().notes()[0]
        });
        let chance = Chance {
            number: NonZeroU32::new(17).expect("note 17"),
            turn: 0,
            thousandths: 500,
        };
        Clip::new(q(8, 1), notes)
            .expect("one chord then one key")
            .with_chances([((q(1, 1), 50), chance)])
            .expect("chance on the last note")
            .with_file_cuts(vec![(
                model::Cut {
                    sound,
                    ..model::Cut::default()
                },
                Some(frame),
            )])
            .expect("a sound and its frame")
    };
    let (before, mut live) = launched(chord(7, 9, 79));
    let (after, _) = launched(chord(39, 11, 281));
    let mut heard = play(&mut live, &before, 800);
    live.follow(&before, &after, at(800)).unwrap();
    heard.extend(play(&mut live, &after, 1600));
    // Clip 42 at zero, note 17. Draws 217, 726, 452, 228.
    // The two hits around the miss have identical masks but different edits.
    let mut expected = Vec::new();
    for (start, release) in [(0, Some(7)), (400, None), (800, Some(39)), (1200, Some(39))] {
        expected.extend((60..124).map(|key| (start, on(key, 45_000, 0))));
        expected.extend((60..124).map(|key| (start + 25, off(key, 400))));
        if let Some(value) = release {
            expected.push((start + 50, SONG));
            expected.push((start + 350, off(50, value)));
        }
    }
    assert_eq!(heard, expected);
    let take = live.take(&after, q(32, 1)).unwrap();
    assert_eq!(play_take(&take, 1600), expected);
    assert_eq!(take.track(0).len(), 4);
    for (turn, p) in take.track(0).iter().enumerate() {
        let clip = take.clip(p.clip).unwrap();
        let cut = if turn < 2 {
            (9, Some(79))
        } else {
            (11, Some(281))
        };
        assert_eq!((clip.cuts()[0].sound, clip.file_frame(0)), cut);
    }
}
