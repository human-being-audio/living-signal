//! The same draw is a reason to share storage, never a reason to link edits.

use std::num::NonZeroU32;

use model::{Action, Chance, Clip, ClipId, Note, Performance, Scene, Song, SongError};
use timing::{Quarters, Tempo, TempoMap};

const fn q(beats: u32) -> Quarters {
    Quarters::whole(beats)
}

fn pattern(notes: u32, uncertain: u32) -> Clip {
    let step = |i: u32| Quarters::new(i.into(), notes / 4).expect("a step");
    let phrase = (0..notes).map(|i| Note {
        at: step(i),
        length: step(1),
        key: 60,
        ..Note::default()
    });
    let draws = (0..uncertain).map(|i| {
        (
            (step(i), 60),
            Chance {
                number: NonZeroU32::new(17 + i).expect("a note number"),
                turn: 0,
                thousandths: 500,
            },
        )
    });
    Clip::new(q(4), phrase.collect())
        .expect("one bar")
        .with_chances(draws)
        .expect("one draw per uncertain note")
}

fn launch(clip: &Clip, tracks: u32, shared: bool) -> (Song, Performance) {
    let tempo = Tempo::new(48_000, 174, 1).expect("174 BPM");
    let count = if shared { 1 } else { tracks };
    let clips = (0..count).map(|i| clip.clone().with_origin(41 + u64::from(i)));
    let song = Song::new(
        TempoMap::steady(tempo).expect("steady"),
        clips.collect(),
        vec![vec![]; tracks as usize],
    )
    .expect("a song");
    let mut live = Performance::new(&song);
    let action = |i| Action::Launch(ClipId::new(if shared { 0 } else { i }));
    live.commit(&song, &Scene((0..tracks).map(action).collect()), q(0))
        .expect("launch");
    (song, live)
}

fn hits(take: &Song, bars: usize) -> (usize, usize) {
    let mut count = 0;
    let mut sum = 0;
    let mut seen = vec![false; take.clips().len()];
    for i in 0..take.track_count() {
        assert_eq!(take.track(i).len(), bars);
        for (bar, p) in take.track(i).iter().enumerate() {
            assert!(!std::mem::replace(&mut seen[p.clip.get() as usize], true));
            assert_eq!(p.at, q(u32::try_from(bar).expect("a bar") * 4));
            assert_eq!(p.length, q(4));
            let clip = take.clip(p.clip).expect("a private turn");
            assert!(!clip.has_chance());
            assert_eq!(clip.origin(), None);
            let n = clip.notes();
            assert!((15..=16).contains(&n.len()));
            if n.len() == 16 {
                assert_eq!(n[0].at, q(0));
                count += 1;
                sum += i * bars + bar + 1;
            } else {
                assert_eq!(n[0].at, Quarters::new(1, 4).expect("a sixteenth"));
            }
        }
    }
    (count, sum)
}

#[test]
fn twenty_minutes_of_private_turns_include_the_hits_and_the_misses() {
    // From the specified integer folds evaluated separately, first note
    // 17, launches 41..=104 at zero. Sum one-based positions, track first.
    let clip = pattern(16, 1);
    for (n, shared, expected) in [
        (16, true, (6800, 47_321_152)),
        (16, false, (6940, 48_046_450)),
        (64, true, (27_200, 757_220_608)),
        (64, false, (27_644, 768_024_072)),
    ] {
        let (song, live) = launch(&clip, n, shared);
        let take = live.take(&song, q(3480)).unwrap();
        assert_eq!(hits(&take, 870), expected);
        assert_eq!(take.near_take_limit(), n == 64);
    }
}

#[test]
fn there_is_time_to_finish_the_set_after_the_first_warning() {
    let clip = pattern(16, 1);
    // With 64 tracks, 1,088 inspections per bar reach 786,432
    // during bar 723. With 16, each track reaches 49,152 in bar
    // 2,892. Both budgets run out well after twenty minutes.
    for (tracks, warning, last) in [(64, 723, 963), (16, 2892, 3855)] {
        let (song, live) = launch(&clip, tracks, false);
        for (bars, near) in [(warning - 1, false), (warning, true), (last, true)] {
            let take = live.take(&song, q(bars * 4)).unwrap();
            assert_eq!(take.near_take_limit(), near);
            assert_eq!(take.track(0).len(), bars as usize);
        }
        assert_eq!(
            live.take(&song, q((last + 1) * 4)).unwrap_err(),
            SongError::OutOfRange
        );
    }
}

#[test]
fn every_result_can_be_different_and_a_refusal_does_not_consume_the_take() {
    let (song, live) = launch(&pattern(64, 64), 2, true);
    // The first 505 masks are all different. Two tracks with 504 turns
    // each use 65,520 units. No room for both 505th turns.
    assert_eq!(
        live.take(&song, q(2020)).unwrap_err(),
        SongError::OutOfRange
    );
    let take = live.take(&song, q(2016)).unwrap();
    assert_eq!(take.track(1).len(), 504);
    let first = take.clip(take.track(0)[0].clip).unwrap();
    let mut keys = 0_u64;
    for note in first.notes() {
        let (at, denominator) = note.at.times(16).unwrap().ratio();
        assert_eq!(denominator, 1);
        keys |= 1 << at;
    }
    assert_eq!(keys, 0x8c2b_91bd_27af_91b7);
}

#[test]
fn a_partial_final_turn_never_inherits_the_unused_end_of_a_matching_bar() {
    let (song, live) = launch(&pattern(16, 1), 64, true);
    let take = live.take(&song, q(3481)).unwrap();
    let last = take.track(63)[870];
    assert_eq!((last.at, last.length), (q(3480), q(1)));
    // Draw 376. The other three sixteenths in this beat are certain.
    let n = take.clip(last.clip).unwrap().notes();
    assert_eq!(n.len(), 4);
    assert_eq!(n[3].at, Quarters::new(3, 4).unwrap());

    // Even if all four attacks fit, a shortened last turn pays in
    // full. 755 turns + 8 for two outcomes + 5 for the last part
    // cost exactly 768 per track, three quarters of the allowance.
    let (song, live) = launch(&pattern(4, 1), 64, true);
    let short = Quarters::new(6047, 2).unwrap();
    assert!(live.take(&song, short).unwrap().near_take_limit());
    assert!(!live.take(&song, q(3024)).unwrap().near_take_limit());
}

#[test]
fn repeated_notes_still_exhaust_each_separate_allowance() {
    // 64 tracks with four candidates and two outcomes cost 512 plus
    // one per turn. 760 bars is the first warning. 1,016 exactly fit.
    let (song, live) = launch(&pattern(4, 1), 64, true);
    for (bars, warn) in [(759, false), (760, true), (1016, true)] {
        let take = live.take(&song, q(4 * bars)).unwrap();
        assert_eq!(take.near_take_limit(), warn);
    }
    assert_eq!(
        live.take(&song, q(4068)).unwrap_err(),
        SongError::OutOfRange
    );

    // 65 inspections per turn across 64 tracks. 252 bars need
    // 1,048,320. A 253rd would go past the limit with room to store.
    let (song, live) = launch(&pattern(64, 1), 64, true);
    let take = live.take(&song, q(1008)).unwrap();
    assert!(take.near_take_limit());
    assert_eq!(
        live.take(&song, q(1012)).unwrap_err(),
        SongError::OutOfRange
    );
}

fn sounds(clip: Clip, count: u32) -> Clip {
    let cuts = (0..count).map(|i| model::Cut {
        sound: 45 + u64::from(i),
        from: 901 + i64::from(i),
        at: q(i),
        length: Some(q(5)),
        offset: Quarters::new(1, 4).expect("phase"),
        ..model::Cut::default()
    });
    clip.with_cuts(cuts.collect()).expect("overhanging sounds")
}

#[test]
fn a_cut_in_every_bar_still_leaves_twenty_minutes_of_independent_turns() {
    let clip = sounds(pattern(16, 1), 1);
    // Adding a sound must leave every specified draw alone.
    for (tracks, shared, expected) in [
        (16, true, (6800, 47_321_152)),
        (16, false, (6940, 48_046_450)),
        (64, true, (27_200, 757_220_608)),
        (64, false, (27_644, 768_024_072)),
    ] {
        let (song, live) = launch(&clip, tracks, shared);
        let take = live.take(&song, q(3480)).unwrap();
        assert_eq!(hits(&take, 870), expected);
        assert_eq!(take.near_take_limit(), tracks == 64);
        for line in 0..take.track_count() {
            for place in take.track(line) {
                assert_eq!(take.clip(place.clip).unwrap().cuts(), clip.cuts());
            }
        }
    }
}

#[test]
fn every_sound_costs_an_inspection_even_when_the_same_notes_play() {
    for (tracks, cuts, warn, last) in [(16, 1, 2731, 3640), (64, 1, 683, 910), (64, 4, 586, 780)] {
        let clip = sounds(pattern(16, 1), cuts);
        let (song, live) = launch(&clip, tracks, true);
        for (bars, near) in [(warn - 1, false), (warn, true), (last, true)] {
            let take = live.take(&song, q(4 * bars)).unwrap();
            assert_eq!(
                take.near_take_limit(),
                near,
                "{tracks} tracks and {cuts} cuts at {bars}"
            );
            assert_eq!(take.track(0).len(), bars as usize);
        }
        assert_eq!(
            live.take(&song, q(4 * (last + 1))).unwrap_err(),
            SongError::OutOfRange
        );
    }
}

#[test]
fn the_first_copy_of_each_selection_also_accounts_for_its_cut() {
    // The same distinct selections as in the 64-draw check above.
    // 992 turns cost 65,472. Omitting the cuts would let 994 fit.
    let (song, live) = launch(&sounds(pattern(64, 64), 1), 2, true);
    assert_eq!(
        live.take(&song, q(4 * 497)).unwrap_err(),
        SongError::OutOfRange
    );
    assert_eq!(live.take(&song, q(4 * 496)).unwrap().track(1).len(), 496);
}

// Attack 65, or 129, shares a time with the preceding key but has its own draw.
fn dense(count: u32) -> Clip {
    let step = |i: u32| Quarters::new(i.into(), 16).expect("a step");
    let last = step(63);
    let keys = if count > 65 { 2 } else { 1 };
    let mut notes: Vec<_> = (0..count - 1)
        .map(|i| Note {
            at: step(i / keys),
            length: step(1),
            key: if i % keys == 0 { 60 } else { 61 },
            ..Note::default()
        })
        .collect();
    notes.push(Note {
        at: last,
        length: Quarters::new(1, 32).expect("a short note"),
        key: 62,
        release: touch::Velocity::new(12_345),
        ..Note::default()
    });
    let half = |id| Chance {
        number: NonZeroU32::new(id).expect("a note number"),
        turn: 0,
        thousandths: 500,
    };
    Clip::new(q(4), notes)
        .expect("one dense bar")
        .with_chances([((q(0), 60), half(17)), ((last, 62), half(81))])
        .expect("first and last")
}

#[test]
fn a_distinct_draw_after_each_word_boundary_survives_even_when_the_first_notes_match() {
    // Launch 41 at zero. Independently folded draws for 17 and 81 give
    // both, first, last or neither. On turn six the lower word matches
    // turn three, but draw 826 replaces 217 and the last attack is gone.
    for count in [63, 64, 65, 127, 128, 129] {
        let (song, live) = launch(&dense(count), 1, true);
        let take = live.take(&song, q(64)).unwrap();
        let track = take.track(0);
        assert_eq!(track.len(), 16);
        for (p, expected) in track.iter().zip(b"BBLLB.LLLfBLLf.f") {
            let clip = take.clip(p.clip).unwrap();
            assert!(!clip.has_chance());
            let notes = clip.notes();
            let first = matches!(expected, b'B' | b'f');
            let last = matches!(expected, b'B' | b'L');
            assert_eq!(
                notes.len(),
                count as usize - 2 + usize::from(first) + usize::from(last)
            );
            assert_eq!(notes.iter().any(|n| n.at == q(0) && n.key == 60), first);
            let high = notes.iter().find(|n| n.key == 62);
            assert_eq!(high.is_some(), last, "{count} notes at {:?}", p.at);
            if let Some(note) = high {
                assert_eq!(note.at, Quarters::new(63, 16).unwrap());
                assert_eq!(note.length, Quarters::new(1, 32).unwrap());
                assert_eq!(note.release, touch::Velocity::new(12_345));
            }
        }
    }
}

#[test]
fn one_more_note_costs_one_more_inspection_even_after_note_64() {
    // Two tracks share a storage allowance. Each separately has 65,536
    // inspections. 744 * 66 = 49,104 and 993 * 66 = 65,538.
    let (song, live) = launch(&dense(65), 2, false);
    let take = |bars: u32| live.take(&song, q(4 * bars));
    for (bars, near) in [(744, false), (745, true), (992, true)] {
        let kept = take(bars).unwrap();
        assert_eq!(kept.near_take_limit(), near);
        assert_eq!(kept.track(1).len(), bars as usize);
    }
    assert_eq!(take(993).unwrap_err(), SongError::OutOfRange);
}

#[test]
fn a_partial_wide_turn_keeps_its_own_edge() {
    let (song, live) = launch(&dense(65), 1, true);
    let end = Quarters::new(127, 16).unwrap();
    let take = live.take(&song, end).unwrap();
    let last = take.track(0)[1];
    assert_eq!(last.length, Quarters::new(63, 16).unwrap());
    // Both uncertain notes played in bar one and both would play in
    // bar two. The final two simultaneous keys are outside this part.
    let turn = take.clip(last.clip).unwrap();
    assert_eq!(turn.notes().len(), 63);
    assert!(
        turn.notes()
            .iter()
            .all(|n| n.key == 60 && n.at < last.length)
    );
}

#[test]
fn a_partial_turn_costs_a_copy_even_if_all_the_same_attacks_played() {
    // Clip 41, note 17 hits on both turns. Stop halfway through
    // the last note. Every attack is present but the last turn
    // needs a copy. 31 * 2050 fits. 32 * 2050 = 65,600 does not.
    let clip = pattern(1024, 1);
    let stop = Quarters::new(4095, 512).unwrap();
    let (song, live) = launch(&clip, 31, true);
    let take = live.take(&song, stop).unwrap();
    for p in take.track(0) {
        assert_eq!(take.clip(p.clip).unwrap().notes().len(), 1024);
    }
    let (song, live) = launch(&clip, 32, true);
    assert_eq!(live.take(&song, stop).unwrap_err(), SongError::OutOfRange);
    // Let the key finish. Both turns now fit in 1026 units per track.
    assert_eq!(live.take(&song, q(8)).unwrap().track(31).len(), 2);
}

#[test]
fn a_different_draw_on_every_turn_still_pays_for_every_note() {
    // Launches 41 through 104. With all notes at 50% the first
    // 16 turns on each track differ. 64 * 15 * 66 = 63,360
    // shared units. 64 * 16 * 66 = 67,584 exceeds the limit.
    let clip = dense(65);
    let draws: Vec<_> = clip
        .notes()
        .iter()
        .zip(17..)
        .map(|(n, number)| {
            (
                (n.at, n.key),
                Chance {
                    number: NonZeroU32::new(number).expect("note number"),
                    turn: 0,
                    thousandths: 500,
                },
            )
        })
        .collect();
    let all = clip.with_chances(draws).unwrap();
    let (song, live) = launch(&all, 64, false);
    for (bars, near) in [(11, false), (12, true), (15, true)] {
        let take = live.take(&song, q(4 * bars)).unwrap();
        assert_eq!(take.near_take_limit(), near);
        assert_eq!(take.track(63).len(), bars as usize);
    }
    assert_eq!(live.take(&song, q(64)).unwrap_err(), SongError::OutOfRange);
}
