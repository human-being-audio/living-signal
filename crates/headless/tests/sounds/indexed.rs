//! What an edit of one file means to the reel, in both engines.

use super::{BEAT, Band, Cut, Dice, Exact, Reading, Stand, Which, assert_same, between, lasts, q};

#[test]
fn a_new_direction_can_begin_on_the_very_frame_that_was_next() {
    let file = Dice(6).noise(2 * BEAT);
    let mut band = Band::new(1, vec![file.clone()]);
    let one = band.clip(0, 2);
    band.place(0, one, q(0, 1), q(2, 1));
    let cuts = &mut band.project.clips[0].sounds;
    cuts[0].reading.to = Some(Exact::whole(24_000));
    cuts.push(Cut {
        reading: Reading {
            backwards: true,
            fade_in: lasts(3),
            fade_out: lasts(2),
            ..between(cuts[0].reading.sound, 23_996, 24_001)
        },
        at: q(1, 1),
        ..Cut::default()
    });

    let source = file.whole().unwrap();
    let mut expected = source[..BEAT].to_vec();
    for (at, gain) in [
        (24_000, 0.0),
        (23_999, 0.5),
        (23_998, 1.0),
        (23_997, 1.0),
        (23_996, 0.0),
    ] {
        expected.push(source[at].map(|s| s * gain));
    }
    expected.resize(BEAT + 128, [0.0; 2]);
    for engine in [Which::Live, Which::Reference] {
        let heard = band.heard(engine, None, expected.len());
        assert_same(&heard, &expected);
    }
}

#[test]
fn equal_ages_of_two_edits_of_one_file_are_different_voices() {
    let file = Dice(8).noise(3 * BEAT);
    let mut band = Band::new(1, vec![file.clone()]);
    let one = band.clip(0, 2);
    band.place(0, one, q(0, 1), q(2, 1));
    let cuts = &mut band.project.clips[0].sounds;
    cuts[0].reading.to = Some(Exact::whole(72_000));
    cuts.push(Cut {
        reading: Reading {
            backwards: true,
            ..between(cuts[0].reading.sound, 0, 72_000)
        },
        at: q(1, 1),
        offset: q(1, 1),
        ..Cut::default()
    });
    // Both heads are one beat old. For the first 64 frames the new one
    // comes up and the previous one fades down. Then only the new one plays.
    let source = file.whole().unwrap();
    let mut expected = source[..BEAT].to_vec();
    for i in 0..64_u16 {
        let up = f32::from(i + 1) / 64.0;
        let down = f32::from(63 - i) / 64.0;
        let old = source[24_000 + usize::from(i)];
        let new = source[47_999 - usize::from(i)];
        expected.push(std::array::from_fn(|side| {
            new[side] * up + old[side] * down
        }));
    }
    expected.extend(source[24_000..47_936].iter().rev().copied());
    for engine in [Which::Live, Which::Reference] {
        let heard = band.heard(engine, None, 2 * BEAT);
        assert_same(&heard, &expected);
    }
}

#[test]
fn a_handover_cannot_reuse_a_player_that_numbers_its_sources_differently() {
    let file = Dice(12).noise(20 * BEAT);
    let mut band = Band::new(1, vec![file.clone()]);
    let one = band.clip(0, 20);
    band.place(0, one, q(0, 1), q(20, 1));
    let mut stand = Stand::new(&band);
    stand.play(50);
    let mut check = |band: &Band, reverse: bool| {
        stand.change(band);
        stand.play(40);
        let end = stand.song().len();
        let from = end - 8_000;
        let source = file.whole().unwrap();
        let expected: Vec<_> = (from..end)
            .map(|age| source[if reverse { 479_999 - age } else { age }])
            .collect();
        assert_same(&stand.song()[from..], &expected);
    };
    band.project.clips[0].sounds[0].reading.backwards = true;
    check(&band, true);
    // Inserting the ordinary source before the reversed one in the table
    // changes its index, but the same frame still belongs there.
    let later = band.clip(0, 1);
    band.place(0, later, q(20, 1), q(1, 1));
    check(&band, true);
    band.project.clips[0].sounds[0].reading.backwards = false;
    check(&band, false);
}

#[test]
fn a_missing_file_that_is_found_joins_at_the_current_reversed_frame() {
    let file = Dice(13).noise(20 * BEAT);
    let mut band = Band::new(1, vec![file.clone()]);
    let one = band.clip(0, 20);
    band.place(0, one, q(0, 1), q(20, 1));
    band.project.clips[0].sounds[0].reading.backwards = true;
    let unavailable = band.sounds.pop().unwrap();
    let mut stand = Stand::new(&band);
    stand.play(50);
    assert_same(stand.song(), &vec![[0.0; 2]; stand.song().len()]);

    band.sounds.push(unavailable);
    stand.change(&band);
    stand.play(40);
    let end = stand.song().len();
    let expected: Vec<_> = (end - 8_000..end)
        .map(|age| file.whole().unwrap()[479_999 - age])
        .collect();
    assert_same(&stand.song()[end - 8_000..], &expected);

    band.sounds.clear();
    stand.change(&band);
    stand.play(40);
    let end = stand.song().len();
    assert_same(&stand.song()[end - 8_000..], &vec![[0.0; 2]; 8_000]);
}
