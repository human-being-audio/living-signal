//! The pass and its outgoing join travel together across microphones.
use super::{Exact, Project, TakeEdit, apply, pick, q, song, together};

fn mapped(from: u64, to: u64, backwards: bool) -> Project {
    let mut piece = song();
    let map = project::BeatMap {
        rate: 48_000,
        points: vec![
            project::Anchor::new(q(0), from),
            project::Anchor::new(q(4), to),
        ],
        ..project::BeatMap::default()
    };
    let reading = &mut piece.clips[0].sounds[0].reading;
    reading.map = Some(map.id);
    reading.from = Exact::ZERO;
    reading.to = Some(Exact::whole(4));
    reading.backwards = backwards;
    piece.maps.push(map);
    piece
}

#[test]
fn a_map_must_stay_inside_the_pass_when_the_song_opens() {
    for backwards in [false, true] {
        let good = mapped(1000, 97_000, backwards);
        let opened = Project::read(&good.to_text()).unwrap();
        assert!(opened.mended.is_empty(), "{:?}", opened.mended);
        assert_eq!(opened.project.comps, good.comps);
        for (from, to) in [(999, 97_000), (1000, 97_001)] {
            let broken = mapped(from, to, backwards);
            let mut text = broken.to_text();
            for _ in 0..2 {
                let opened = Project::read(&text).unwrap();
                assert!(
                    opened.mended.iter().any(|s| s.contains("take lanes 1")),
                    "{from}..{to}"
                );
                let next = opened.project;
                assert_eq!(next.comps.len(), 1);
                assert_eq!(next.comps[0], broken.comps[1]);
                assert_eq!(next.clips, broken.clips);
                assert_eq!(next.maps, broken.maps);
                text = next.to_text();
                assert!(text.contains(&broken.comps[0].id.to_string()));
            }
        }
    }
}

#[test]
fn anchors_follow_the_microphones_through_a_join_and_make_independent() {
    let mut piece = together();
    apply(&mut piece, pick(0, 1, 3));
    apply(
        &mut piece,
        TakeEdit::Fade {
            join: q(1),
            frames: 65,
        },
    );
    // Both pieces of pass 1 have the same origin. Only the first
    // physically touches the join at beat one.
    for (cut, outgoing, count) in [(2, false, 2), (1, true, 4)] {
        let mut split = piece.anchors_for(0, cut, outgoing).unwrap();
        assert!(split.can_separate());
        split.make_independent(true);
        assert_eq!(split.readings(), count);
        let mut edited = piece.clone();
        edited.try_apply(&split.edit().unwrap()).unwrap();
        for clip in &edited.clips {
            let cuts = &clip.sounds;
            let join = &cuts[1].crossfade.as_ref().unwrap().reading;
            assert_eq!(cuts[0].reading.map.is_some(), outgoing);
            assert_eq!(join.map, cuts[0].reading.map);
            assert_eq!(cuts[2].reading.map.is_some(), !outgoing);
        }
    }
    let mut draft = piece.beat_anchors(0, 0).unwrap();
    assert_eq!(draft.readings(), 6);
    assert!(draft.can_separate());
    let files = std::collections::BTreeSet::from([piece.sounds[1].id, piece.sounds[3].id]);
    assert_eq!(draft.originals(), files);
    assert_eq!(
        draft.points().iter().map(|p| p.frame).collect::<Vec<_>>(),
        [0, 1000, 97_000, 100_000]
    );
    draft.make_independent(true);
    assert_eq!(draft.readings(), 4);
    assert_eq!(draft.originals(), files);
    draft.keep_pitch(Some(0)).unwrap();
    assert_eq!(draft.pitch_originals(), Some(files));
    draft.keep_pitch(None).unwrap();
    draft.insert(q(1), 22_000).unwrap();
    piece.try_apply(&draft.edit().unwrap()).unwrap();
    let id = piece.maps[0].id;
    for clip in &piece.clips {
        assert_eq!(clip.sounds[0].reading.map, Some(id));
        assert_eq!(
            clip.sounds[1].crossfade.as_ref().unwrap().reading.map,
            Some(id)
        );
        assert_eq!(clip.sounds[1].reading.map, None);
        assert_eq!(clip.sounds[2].reading.map, None);
    }
    let saved = Project::read(&piece.to_text()).unwrap();
    assert_eq!(saved.mended, Vec::<String>::new());
    assert_eq!(saved.project.comps, piece.comps);
    let draft = saved.project.anchors_for(1, 1, true).unwrap();
    assert_eq!(draft.readings(), 4);
    assert!(!draft.can_separate());
    piece.try_apply(&draft.stop_following().unwrap()).unwrap();
    assert!(
        piece
            .clips
            .iter()
            .all(|c| c.sounds[0].reading.map.is_none())
    );
}

#[test]
fn moving_an_anchor_cannot_borrow_a_frame_from_the_next_pass() {
    let mut piece = mapped(1000, 97_000, false);
    let original = piece.clone();
    let mut draft = piece.beat_anchors(0, 0).unwrap();
    draft.set(1, q(4), 97_001).unwrap();
    assert_eq!(
        draft.edit().unwrap_err(),
        "Keep each phrase inside its recorded pass"
    );
    assert_eq!(piece, original);
    draft.set(1, q(4), 96_999).unwrap();
    piece.try_apply(&draft.edit().unwrap()).unwrap();
    assert_eq!(piece.maps[0].points[1].frame, 96_999);
}

#[test]
fn a_fractional_frame_outside_the_pass_is_not_rounded_away() {
    let mut piece = mapped(999, 97_000, false);
    // At beat one the clock reads 999.5. Rounding it to 1000 would
    // silently move the file boundary into the preceding pass.
    piece.maps[0]
        .points
        .insert(1, project::Anchor::new(q(2), 1000));
    piece.clips[0].sounds[0].reading.from = Exact::whole(1);
    let read = Project::read(&piece.to_text()).unwrap();
    assert!(read.mended.iter().any(|s| s.contains("take lanes 1")));
    assert_eq!(read.project.clips[0], piece.clips[0]);
    piece.clips[0].sounds[0].reading.from = Exact::whole(2);
    assert_eq!(
        Project::read(&piece.to_text()).unwrap().mended,
        Vec::<String>::new()
    );
}

#[test]
fn a_join_cannot_sneak_in_a_reading_from_beyond_the_previous_pass() {
    let mut piece = song();
    apply(&mut piece, pick(0, 1, 3));
    apply(
        &mut piece,
        TakeEdit::Fade {
            join: q(1),
            frames: 65,
        },
    );
    let map = project::BeatMap {
        rate: 48_000,
        points: vec![
            project::Anchor::new(q(0), 1000),
            project::Anchor::new(q(4), 97_000),
        ],
        ..project::BeatMap::default()
    };
    let join = piece.clips[0].sounds[1].crossfade.as_mut().unwrap();
    join.reading.from = Exact::ZERO;
    join.reading.to = Some(Exact::whole(4));
    join.reading.map = Some(map.id);
    piece.maps.push(map);
    assert_eq!(
        Project::read(&piece.to_text()).unwrap().mended,
        Vec::<String>::new()
    );
    piece.maps[0].points[1].frame += 1;
    let read = Project::read(&piece.to_text()).unwrap();
    assert!(read.mended.iter().any(|s| s.contains("take lanes 1")));
    assert_eq!(read.project.clips[0], piece.clips[0]);
}

#[test]
fn the_shortest_file_and_pass_bound_both_microphones_first_suggestion() {
    let mut piece = together();
    piece.sounds[3].frames = 99_000;
    piece.comps[0].members[0].lanes[1].to = 98_000;
    for mic in [0, 1] {
        let mut draft = piece.beat_anchors(mic, 0).unwrap();
        let frames: Vec<_> = draft.points().iter().map(|a| a.frame).collect();
        assert_eq!(frames, [0, 1000, 97_000, 99_000]);
        assert_eq!(
            draft.keep_pitch(Some(0)),
            Err("Keep pitch needs recordings of the same length")
        );
        assert_eq!(draft.tuning(), None);
        assert_eq!(draft.pitch_originals(), None);
        draft.link(&[0, 1]).unwrap();
        assert_eq!(draft.readings(), 2);
        let mut copy = piece.clone();
        copy.try_apply(&draft.edit().unwrap()).unwrap();
        assert_eq!(copy.maps.len(), 1);
        assert_eq!(
            copy.clips[0].sounds[0].reading.map,
            copy.clips[1].sounds[0].reading.map
        );
    }
}
