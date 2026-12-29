//! Crop changes what counts as a cycle. Draws must remain audible and editable.

use super::{
    Chord, Phrase, Project, Rolls, again, beat, chord, json, notes, phrase, placed, q, seed, song,
    text, triad,
};

fn crop(s: &mut Project) {
    let plan = s.crop(&placed(s)).expect("crop");
    s.apply(&plan);
}

fn three() -> Project {
    let mut s = song();
    s.clips[0].notes[0].chance = 400;
    s.tracks[0].placements[0].length = q(12);
    phrase(&mut s, Phrase::Split { at: q(10) });
    s
}

fn pattern(s: &Project, expected: &[i64]) {
    assert_eq!(
        notes(s),
        expected
            .iter()
            .flat_map(|&n| [beat(n, true), beat(n + 2, false)])
            .collect::<Vec<_>>()
    );
}

#[test]
fn repeated_crop_keeps_the_old_turns_and_joins_the_held_note() {
    let mut s = three();
    pattern(&s, &[1, 9]);
    crop(&mut s);
    let mut s = again(&s);
    let parts = &s.tracks[0].placements;
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].draws(), parts[1].draws());
    assert_eq!(s.song(48000).unwrap().track(0).len(), 1);
    let v = text(&s);
    let n = &v["clips"][1]["notes"];
    assert_eq!(n[0]["number"], 17);
    assert_eq!(n[1]["number"], 18);
    assert_eq!(n[1]["from_roll"], json!({"number":17,"turn":1}));
    assert_eq!(n[2]["from_roll"], json!({"number":17,"turn":2}));
    pattern(&s, &[1, 9]);
    s.tracks[0].placements[1].length = q(14);
    pattern(&s, &[1, 9, 17, 21]);
    crop(&mut s);
    let s = again(&s);
    pattern(&s, &[1, 9, 17, 21]);
    let v = text(&s);
    assert_eq!(
        v["clips"][2]["notes"][5]["from_roll"],
        json!({"number":17,"turn":3})
    );
}

#[test]
fn a_cropped_chord_stays_together_within_each_new_group() {
    let mut s = triad();
    s.tracks[0].placements[0].length = q(12);
    chord(&mut s, &[1, 0, 2], Chord::RollTogether);
    let original = notes(&s);
    crop(&mut s);
    assert_eq!(notes(&again(&s)), original);
    let groups: Vec<_> = s.clips[1]
        .notes
        .iter()
        .map(|n| n.rolls_as.unwrap().get())
        .collect();
    assert_eq!(groups, [17, 17, 17, 20, 20, 20, 23, 23, 23]);
}

#[test]
fn a_new_cycle_must_have_room_for_its_last_earlier_turn() {
    let mut s = three();
    crop(&mut s);
    s.tracks[0].placements.truncate(1);
    let p = &mut s.tracks[0].placements[0];
    p.length = q(12);
    p.rolls = Some(Rolls {
        seed: seed(),
        turn: i64::MAX - 2,
    });
    let opened = Project::read(&s.to_text()).unwrap();
    assert_eq!(opened.mended.len(), 0);
    assert_eq!(opened.project.tracks[0].placements.len(), 1);
    s.tracks[0].placements[0].rolls = Some(Rolls {
        seed: seed(),
        turn: i64::MAX - 1,
    });
    let opened = Project::read(&s.to_text()).unwrap();
    assert_eq!(opened.mended.len(), 1);
    assert_eq!(opened.project.tracks[0].placements, []);
}

#[test]
fn copying_part_of_a_cropped_chord_gives_it_one_new_draw() {
    let mut s = triad();
    s.tracks[0].placements[0].length = q(12);
    chord(&mut s, &[1, 0, 2], Chord::RollTogether);
    crop(&mut s);
    let clip = &s.clips[1];
    let hits: Vec<_> = [5, 4]
        .map(|i| super::Hit {
            clip: clip.id,
            note: clip.notes[i].clone(),
        })
        .into();
    let copied = s.copy_notes(&hits).unwrap();
    let edit = s.paste_notes(&copied, clip.id, q(13)).unwrap();
    s.try_apply(&edit).unwrap();
    let mut s = again(&s);
    let pasted = &s.clips[1].notes[9..];
    assert_eq!(pasted.len(), 2);
    for n in pasted {
        assert_eq!(n.draw_number().unwrap().get(), 26);
        assert!(n.extra.is_none());
    }
    let chosen: Vec<_> = [9, 10]
        .map(|i| super::Hit {
            clip: s.clips[1].id,
            note: s.clips[1].notes[i].clone(),
        })
        .into();
    s.apply(&s.chord(&chosen, Chord::RollSeparately).unwrap());
    let s = again(&s);
    assert!(
        s.clips[1].notes[9..]
            .iter()
            .all(|note| note.rolls_as.is_none())
    );
    assert_eq!(s.clips[1].notes[4].draw_number().unwrap().get(), 20);
    assert!(s.clips[1].notes[4].extra.is_some());
}

#[test]
fn changing_the_cycle_recounts_turns_at_a_split_inside_a_held_note() {
    let mut s = song();
    s.clips[0].notes[0].at = q(0);
    s.clips[0].notes[0].length = q(3);
    phrase(&mut s, Phrase::Split { at: q(9) });
    s.try_apply(&super::Edit::Length {
        clip: 0,
        length: q(8),
    })
    .unwrap();
    let mut s = again(&s);
    let expected = [0, 8, 16]
        .into_iter()
        .flat_map(|n| [beat(n, true), beat(n + 3, false)])
        .collect::<Vec<_>>();
    assert_eq!(notes(&s), expected);
    assert_eq!(s.tracks[0].placements[1].draws().turn, 1);
    s.try_apply(&super::Edit::Length {
        clip: 0,
        length: q(2),
    })
    .unwrap();
    let s = again(&s);
    assert_eq!(s.tracks[0].placements[1].draws().turn, 4);
    assert!(!notes(&s).contains(&beat(9, true)));
}

#[test]
fn a_new_cycle_does_not_join_an_independent_draw_at_the_same_phase() {
    let mut s = song();
    phrase(&mut s, Phrase::Split { at: q(9) });
    let draw = Rolls {
        seed: seed(),
        turn: -9,
    };
    s.tracks[0].placements[1].rolls = Some(draw);
    s.try_apply(&super::Edit::Length {
        clip: 0,
        length: q(8),
    })
    .unwrap();
    assert_eq!(again(&s).tracks[0].placements[1].draws(), draw);
}

#[test]
fn a_shorter_cycle_cannot_run_out_of_draws() {
    let mut s = song();
    s.tracks[0].placements[0].rolls = Some(Rolls {
        seed: seed(),
        turn: i64::MAX - 5,
    });
    let before = text(&s);
    drop(s.song(48_000).unwrap());
    assert!(
        s.try_apply(&super::Edit::Length {
            clip: 0,
            length: q(2)
        })
        .is_err()
    );
    assert_eq!(text(&s), before);
    drop(s.song(48_000).unwrap());
}

#[test]
fn a_longer_cycle_from_paste_or_duplicate_also_recounts_the_split() {
    let mut s = song();
    s.clips[0].notes[0].at = q(0);
    s.clips[0].notes[0].length = q(3);
    phrase(&mut s, Phrase::Split { at: q(9) });
    let one = super::select(&s, &[0]);
    let copied = s.copy_notes(&one).unwrap();
    for plan in [
        s.again(0, &s.clips[0].notes, q(1)).unwrap(),
        s.paste_notes(&copied, one[0].clip, q(4)).unwrap(),
        s.chord(&one, Chord::Duplicate { step: q(1) }).unwrap(),
    ] {
        let mut changed = s.clone();
        changed.try_apply(&plan).unwrap();
        let changed = again(&changed);
        assert_eq!(changed.clips[0].length, q(8));
        assert_eq!(changed.tracks[0].placements[1].draws().turn, 1);
        assert!(!notes(&changed).contains(&beat(9, true)));
    }
}

#[test]
fn adding_chance_is_atomic_when_the_last_turn_cannot_fit() {
    let mut s = song();
    s.clips[0].notes[0].chance = 1000;
    s.tracks[0].placements[0].rolls = Some(Rolls {
        seed: seed(),
        turn: i64::MAX,
    });
    let before = text(&s);
    drop(s.song(48_000).unwrap());
    let plan = s
        .chord(&super::select(&s, &[0]), Chord::Chance(700))
        .unwrap();
    assert!(s.try_apply(&plan).is_err());
    assert_eq!(text(&s), before);
}

#[test]
fn an_independent_start_survives_while_chance_is_turned_off() {
    let mut s = song();
    phrase(&mut s, Phrase::Split { at: q(9) });
    let draw = Rolls {
        seed: seed(),
        turn: -9,
    };
    s.tracks[0].placements[1].rolls = Some(draw);
    chord(&mut s, &[0], Chord::Chance(1000));
    s.try_apply(&super::Edit::Length {
        clip: 0,
        length: q(8),
    })
    .unwrap();
    chord(&mut s, &[0], Chord::Chance(500));
    assert_eq!(again(&s).tracks[0].placements[1].draws(), draw);
}
