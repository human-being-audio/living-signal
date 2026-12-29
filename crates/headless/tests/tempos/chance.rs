//! Independent scores for the first draw, a loop and the file that keeps it.

use std::collections::HashMap;

use super::{
    Id, LIVE, Loop, Note, Project, Setup, Stand, Which, assert_same, drums, export, hold, kicks,
    played, q, ramp, rendered, rig, song,
};

fn drums_with_chance(mut project: Project, chance: bool) -> Project {
    let clip = &mut project.clips[0];
    let mut note = Note {
        at: q(1, 2),
        length: q(1, 4),
        number: 17,
        key: 36,
        chance: 400,
        ..Note::default()
    };
    if chance {
        clip.length = q(1, 1);
        clip.notes = vec![note];
    } else {
        // Seed 42, note 17. The first eight draws in thousandths
        // are 368, 455, 14, 331, 773, 493, 321, 675.
        clip.length = q(8, 1);
        note.chance = 1000;
        clip.notes = [0, 2, 3, 6]
            .map(|beat| Note {
                at: q(2 * beat + 1, 2),
                number: 0,
                ..note.clone()
            })
            .to_vec();
    }
    project.clips[0] = project.clips[0].clone().numbered();
    project.tracks[0].placements[0].id = Id::numbered(42);
    project.tracks[0].placements[0].length = q(8, 1);
    project
}

#[test]
fn chance_matches_a_written_pattern_through_a_ramp_sidechain_and_both_stems() {
    let mut template = song(120, &[ramp(3, 120), hold(7, 60)]);
    template.tracks[0].nudge_microseconds = -7000;
    template.tracks[1].nudge_microseconds = 3000;
    let right = drums_with_chance(template.clone(), false);
    let draws = drums_with_chance(template, true);
    let draws = Project::from_text(&draws.to_text()).unwrap();
    let reference = Setup {
        engine: Which::Reference,
        ..Setup::default()
    };
    let expected = rendered(&right, reference, &[1024], 250_000);
    assert!(expected.iter().any(|x| x[0].abs() > 0.2));
    for (engine, sizes) in [
        (Which::Live, &[17, 480, 993][..]),
        (Which::Reference, &[701, 64, 1]),
    ] {
        let actual = rendered(
            &draws,
            Setup {
                engine,
                ..reference
            },
            sizes,
            expected.len(),
        );
        assert_same(&actual, &expected, "chance in a ramp");
    }
    let written = |p: &Project| export(&played(p), rig(p), q(8, 1)).expect("export");
    let expected = written(&right);
    let actual = written(&draws);
    assert_eq!(kicks(&actual.stems[0]).len(), 4);
    assert_same(&actual.mix, &expected.mix, "mix");
    for track in [0, 1] {
        assert_same(&actual.stems[track], &expected.stems[track], "stem");
    }
}

#[test]
fn a_take_past_the_original_limit_exports_every_hit_in_both_stems() {
    let mut p = song(120, &[]);
    let mut clip = p.clips[0].clone();
    clip.length = q(1, 64);
    clip.notes = (0..16)
        .map(|i| Note {
            at: q(i, 1024),
            length: q(1, 1024),
            key: 36,
            number: if i == 0 {
                17
            } else {
                u32::try_from(i).unwrap()
            },
            chance: if i == 0 { 500 } else { 1000 },
            ..Note::default()
        })
        .collect();
    p.clips[0] = clip.numbered();
    p.tracks[1].devices = vec![super::device("kick", &[])];
    let end = q(32, 1);
    for (track, seed) in [(0, 42), (1, 43)] {
        let place = &mut p.tracks[track].placements[0];
        place.clip = 0;
        place.id = Id::numbered(seed);
        place.length = end;
    }
    // 2,048 turns on each track cost 69,632 inspections. Independently
    // tabulated hits for note 17 are 1,015 and 1,021 plus 30,720 certain.
    let mut live = Stand::new(&p, LIVE);
    live.play_to(768_000);
    let capture = live.player.capture(end).unwrap();
    let kept = p.try_with_recorded(&capture, &HashMap::new()).unwrap();
    let saved = Project::from_text(&kept.to_text()).unwrap();
    let written = |p: &Project| export(&played(p), rig(p), end).expect("export");
    let from_take = written(&saved);
    let original = written(&p);
    assert_same(&from_take.mix[..768_000], &live.heard, "heard");
    assert_same(&from_take.mix, &original.mix, "saved mix");
    for (track, attacks) in [(0, 31_735), (1, 31_741)] {
        assert_eq!(kicks(&from_take.stems[track]).len(), attacks);
        assert_same(
            &from_take.stems[track],
            &original.stems[track],
            "saved stem",
        );
    }
}

#[test]
fn three_visits_to_one_bar_agree_live_offline_and_after_capture() {
    let p = drums_with_chance(drums(120, &[]), true);
    let setup = Setup {
        looping: Loop::new(q(0, 1), q(4, 1)),
        ..LIVE
    };
    let mut live = Stand::new(&p, setup);
    live.play_to(288_000);
    // 368 455 14 331 | 766 52 178 727 | 562 362 630 217
    let attacks = [12_000, 60_000, 84_000, 132_000, 156_000, 228_000, 276_000];
    assert_eq!(kicks(&live.heard), attacks);
    for engine in [Which::Live, Which::Reference] {
        let heard = rendered(
            &p,
            Setup { engine, ..setup },
            &[1, 256, 997],
            live.heard.len(),
        );
        assert_same(&heard, &live.heard, "visits");
    }
    let captured = live.player.capture(q(12, 1)).unwrap();
    let saved = p.with_take(&captured).to_text();
    let song = Project::from_text(&saved).unwrap();
    let bounced = export(&played(&song), rig(&song), q(12, 1)).unwrap();
    assert_eq!(kicks(&bounced.mix), attacks);
    assert_same(&bounced.mix[..288_000], &live.heard, "captured visits");
    assert_same(&bounced.stems[0], &bounced.mix, "kick");
}
