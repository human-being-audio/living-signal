//! An integer ledger of note starts, ends and keys. A lookup may
//! return extra notes. Every possible match must appear once, in order.

use super::{Clip, Note, Quarters};

fn q(tick: i64) -> Quarters {
    Quarters::new(tick, 96_000).expect("four ticks to a frame at 120 BPM and 48 kHz")
}

fn note(start: i64, end: i64, key: u8) -> Note {
    Note {
        at: q(start),
        length: q(end.checked_sub(start).expect("ends inside the clip")),
        key,
        ..Note::default()
    }
}

#[test]
fn a_hold_does_not_make_a_block_read_all_the_earlier_chords() {
    let mut notes = vec![note(0, 4 * 760_000, 60)];
    for i in 960..5_280 {
        notes.extend((61..69).map(|key| note(i * 400, i * 400 + 200, key)));
    }
    let clip = Clip::new(Quarters::whole(36), notes).unwrap();
    let copy = clip.clone();
    assert!(std::sync::Arc::ptr_eq(
        clip.held.as_ref().unwrap(),
        copy.held.as_ref().unwrap()
    ));
    let mut visited = 0;
    let mut matches = vec![];
    let from = q(4 * 480_000);
    let to = q(4 * 480_256);
    for n in clip.notes_around(from, to).unwrap() {
        visited += 1;
        if n.at.plus(n.length).unwrap() >= from {
            matches.push(*n);
        }
    }
    let mut expected = vec![note(0, 4 * 760_000, 60)];
    for frame in [480_000, 480_100, 480_200] {
        expected.extend((61..69).map(|key| note(4 * frame, 4 * frame + 200, key)));
    }
    assert_eq!(matches, expected);
    assert_eq!(visited, 25, "candidates for one sustain and three chords");
}

#[test]
fn ordinary_four_note_chords_keep_the_direct_time_search() {
    for count in [4, 512, 4_096] {
        let notes = (0..count).map(|i| {
            let start = (i / 4) * 24_000;
            note(start, start + 24_000, u8::try_from(i % 4).unwrap())
        });
        let clip = Clip::new(Quarters::whole(256), notes.collect()).unwrap();
        assert!(clip.held.is_none());
    }
}

#[test]
fn every_release_and_start_on_both_edges_keeps_its_place() {
    // Vary where the ties in a chord fall across a lookup boundary.
    // Some notes touch the next on their key, others leave a gap.
    for keys in [1, 3, 8, 31, 32, 33, 63, 64, 65, 127] {
        let mut ledger = vec![(0, 431, 127)];
        for step in 0..40 {
            for key in 0..keys {
                let start = 11 * step + i64::from(key % 3);
                let length = [1, 3, 7, 11][usize::from(key % 4)];
                ledger.push((start, start + length, key));
            }
        }
        ledger.sort_by_key(|&(start, _, key)| (start, key));
        let notes = ledger.iter().rev().map(|&(a, b, key)| note(a, b, key));
        let clip = Clip::new(Quarters::whole(1), notes.collect()).unwrap();
        for first in -1..=443 {
            for width in [0, 1, 32, 192] {
                let last = first + width;
                let wanted = ledger.iter().filter(|&&(a, b, _)| a <= last && b >= first);
                let mut expected = wanted.map(|&(a, b, key)| note(a, b, key));
                let from = q(first);
                let mut earlier = 0;
                for n in clip.notes_around(from, q(last)).unwrap() {
                    earlier += usize::from(n.at < from);
                    if n.at.plus(n.length).unwrap() >= from && n.at <= q(last) {
                        assert_eq!(Some(*n), expected.next(), "{keys} keys, {first}..={last}");
                    }
                }
                assert_eq!(expected.next(), None, "{keys} keys, {first}..={last}");
                assert!(earlier <= 128, "{earlier} earlier starts, {keys} keys");
            }
        }
    }
}

#[test]
fn a_hold_and_one_frame_taps_survive_joins_and_an_overdub() {
    use crate::{ClipId, NoteEvent, Performance, Placement, Song};
    use timing::{Latency, Occurrence, Tempo, TempoMap};
    use touch::Velocity;

    let at = Occurrence::new;
    let release = Velocity::new(7);
    let mut notes = vec![Note {
        release,
        ..note(0, 4 * 3_072, 90)
    }];
    let mut expected = vec![
        (at(0), NoteEvent::on(90)),
        (
            at(3_072),
            NoteEvent::Off {
                key: 90,
                velocity: release,
            },
        ),
    ];
    // A tap begins a quarter frame after a multiple of four and ends
    // half a frame after it. It sounds on the next frame, for one frame.
    for i in 0..1_024 {
        notes.push(note(16 * i + 1, 16 * i + 2, 61));
        expected.push((at(4 * i + 1), NoteEvent::on(61)));
        expected.push((at(4 * i + 2), NoteEvent::off(61)));
    }
    let tempo = TempoMap::steady(Tempo::new(48_000, 120, 1).unwrap()).unwrap();
    let length = Quarters::whole(1);
    let clip = Clip::new(length, notes).unwrap();
    let piece = Placement {
        rolls: timing::Rolls::default(),
        clip: ClipId::new(0),
        at: Quarters::ZERO,
        offset: Quarters::ZERO,
        length,
    };
    let song = Song::new(tempo, vec![clip], vec![vec![piece]]).unwrap();
    let mut performance = Performance::new(&song);
    for (frame, event) in [
        (at(1_040), NoteEvent::on(88)),
        (at(1_060), NoteEvent::off(88)),
    ] {
        performance.press(0, frame, Latency::ZERO, event);
        expected.push((frame, event));
    }
    expected.sort_unstable();
    let take = performance.capture(&song, length).unwrap();
    for (song, live) in [(&song, performance), (&take, Performance::new(&take))] {
        for block in [32, 64, 128, 256, 512, 1_024] {
            let mut part = live.clone();
            let mut played = vec![];
            for end in (block..=4_096).step_by(block) {
                played.extend(
                    part.play(song, 0, at(i64::try_from(end).unwrap()))
                        .unwrap()
                        .notes,
                );
            }
            assert!(played.iter().eq(&expected), "block {block}");
        }
        for start in [512, 1_024, 2_048, 3_071] {
            let mut part = live.picked_up(&[at(start)], &[]);
            let mut wanted = vec![(at(start), NoteEvent::on(90))];
            wanted.extend(expected.iter().filter(|(t, _)| t.get() >= start));
            let played = part.play(song, 0, at(4_096)).unwrap().notes;
            assert!(played.iter().eq(&wanted), "join {start}");
        }
    }
}
