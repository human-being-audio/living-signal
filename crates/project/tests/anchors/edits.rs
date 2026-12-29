use super::{Exact, Project, SONG};
use project::{History, Id, Placement, Reading, SoundChange, SoundSettings};
use timing::Quarters as Q;

fn original() -> Project {
    let mut p = Project::from_text(SONG).expect("mapped fixture");
    p.apply(&p.remove_clip_crossfades(0).expect("a join"));
    p.maps.pop();
    let file = p.sounds[0].id;
    p.clips[0].sounds[0].reading = Reading {
        to: Some(Exact::whole(48_000)),
        ..Reading::new(file, 0)
    };
    p.clips[0].sounds[1].reading = Reading::new(file, 48_000);
    p
}

#[test]
fn put_a_beat_on_a_hit_in_the_same_step_that_starts_following() {
    let before = original();
    let mut draft = before.beat_anchors(0, 1).unwrap();
    assert!(!draft.follows());
    assert_eq!(draft.readings(), 2);
    assert_eq!(draft.points()[1].beat, Q::whole(5));
    assert_eq!(draft.insert(Q::whole(2), 50_000).unwrap(), 1);
    let edit = draft.edit().unwrap();
    let mut history = History::new(before.clone());
    history.edit(edit.name(), |p| p.apply(&edit));
    let saved = history.now().to_text();
    let after = Project::from_text(&saved).unwrap();
    assert_eq!(history.now(), &after);
    let cuts = &after.clips[0].sounds;
    assert_eq!(cuts[0].reading.to, Some(Exact::whole(2)));
    assert_eq!(cuts[1].reading.from, Exact::whole(2));
    assert_eq!(cuts[1].reading.to, None);
    assert_eq!(cuts[0].reading.map, cuts[1].reading.map);
    let song = after.song(44_100).unwrap();
    let heard = song.clips()[0].cuts();
    assert_eq!(heard[0].window().unwrap().end, 50_000);
    assert_eq!(heard[1].window().unwrap().first, 50_000);
    assert!(history.undo());
    assert_eq!(history.now(), &before);
    assert!(history.redo());
    assert_eq!(history.now(), &after);
}

#[test]
fn independent_cut_takes_the_outgoing_side_and_extra_fields_with_it() {
    let mut p = Project::from_text(SONG).unwrap();
    let old = p.maps[0].clone();
    let mut draft = p.beat_anchors(0, 0).unwrap();
    assert!(draft.can_separate());
    assert_eq!(draft.readings(), 3);
    draft.make_independent(true);
    assert_eq!(draft.readings(), 2);
    draft.set(1, Q::whole(2), 51_000).unwrap();
    p.apply(&draft.edit().unwrap());
    assert_eq!(p.maps[0], old);
    assert_eq!(p.maps[1].points[1].unknown, old.points[1].unknown);
    let a = &p.clips[0].sounds[0].reading;
    let b = &p.clips[0].sounds[1];
    assert_eq!(a, &b.crossfade.as_ref().unwrap().reading);
    assert_eq!(a.map, Some(p.maps[1].id));
    assert_eq!(b.reading.map, Some(old.id));
    assert_eq!(p.maps[1].points[1].frame, 51_000);
    let draft = p.anchors_for(0, 1, true).unwrap();
    assert!(!draft.can_separate());
    p.apply(&draft.stop_following().unwrap());
    assert_eq!(p.maps.len(), 1);
    assert_eq!(p.clips[0].sounds[0].reading.to, Some(Exact::whole(96_000)));
    assert_eq!(
        p.clips[0].sounds[1].crossfade.as_ref().unwrap().reading.map,
        None
    );
    assert_eq!(p, Project::from_text(&p.to_text()).unwrap());
}

#[test]
fn an_edit_checks_the_other_cut_and_refuses_a_stale_clock() {
    let mut p = Project::from_text(SONG).unwrap();
    let mut draft = p.beat_anchors(0, 1).unwrap();
    draft.edit().unwrap_err();
    draft.set(1, Q::ZERO, 12).unwrap_err();
    draft.set(1, Q::whole(2), 96_000).unwrap_err();
    draft.insert(Q::whole(3), 40_000).unwrap_err();
    draft.insert(Q::new(1, 65_537).unwrap(), 1).unwrap_err();
    draft.set(2, Q::whole(5), 120_001).unwrap_err();
    draft.set(0, Q::whole(1), 0).unwrap();
    draft.edit().unwrap_err();
    draft.make_independent(true);
    let edit = draft.edit().unwrap();
    p.maps[0].points[1].frame -= 9;
    let before = p.clone();
    p.apply(&edit);
    assert_eq!(before, p);
    draft.remove(1).unwrap();
    draft.remove(1).unwrap_err();
}

#[test]
fn a_join_can_be_made_independent_without_dividing_its_clock() {
    let mut p = Project::from_text(SONG).unwrap();
    let first = p.tracks[0].placements[0];
    let second = Placement {
        id: Id::new(),
        at: Q::whole(4),
        ..first
    };
    p.tracks[0].placements.push(second);
    p.apply(&p.make_independent(&[(0, second)]).unwrap());
    assert_eq!(p.maps.len(), 2);
    assert_eq!(p.clips.len(), 2);
    assert_ne!(p.maps[0].id, p.maps[1].id);
    for i in [0, 1] {
        let every = p.clips[i].sounds.iter().flat_map(project::Cut::readings);
        assert_eq!(
            every.map(|r| r.map).collect::<Vec<_>>(),
            vec![Some(p.maps[i].id); 3]
        );
    }
    let mut draft = p.beat_anchors(1, 1).unwrap();
    draft.set(1, Q::whole(2), 49_000).unwrap();
    p.apply(&draft.edit().unwrap());
    assert_eq!(p.maps[0].points[1].frame, 50_000);
    assert_eq!(p.maps[1].points[1].frame, 49_000);
    assert_eq!(p.tracks[0].placements[1].id, second.id);
}

#[test]
fn microphones_can_share_a_map_then_separate_without_an_extra_placement() {
    let mut p = original();
    let mut file = p.sounds[0].clone();
    file.id = Id::new();
    let mut clip = p.clips[0].clone();
    clip.id = Id::new();
    for cut in &mut clip.sounds {
        cut.reading.sound = file.id;
    }
    p.clips.push(clip);
    p.sounds.push(file);
    let mut draft = p.beat_anchors(0, 0).unwrap();
    draft.link(&[0, 1]).unwrap();
    assert_eq!(draft.readings(), 4);
    p.apply(&draft.edit().unwrap());
    assert_eq!(p.maps.len(), 1);
    assert_eq!(p.clips_sharing_maps(), [0, 1].into());
    let first = p.tracks[0].placements[0];
    p.apply(&p.make_independent(&[(0, first)]).unwrap());
    assert_eq!(p.maps.len(), 2);
    assert!(p.clips_sharing_maps().is_empty());
    assert_eq!(p.tracks[0].placements, vec![first]);
    let mut p = original();
    p.sounds[0].rate = 44_100;
    let mut clip = p.clips[0].clone();
    let mut file = p.sounds[0].clone();
    file.rate = 48_000;
    file.id = Id::new();
    clip.sounds[0].reading.sound = file.id;
    p.sounds.push(file);
    p.clips.push(clip);
    assert!(p.beat_anchors(0, 0).unwrap().link(&[1]).is_err());
}

#[test]
fn gain_direction_and_fades_can_change_while_following() {
    let mut p = Project::from_text(SONG).unwrap();
    p.apply(&p.remove_clip_crossfades(0).unwrap());
    let select = p.clip_sounds(0, 48_000).unwrap();
    let w = select.pieces()[1].window;
    assert_eq!(w.end - w.first, 48_000);
    let new = SoundSettings {
        gain: model::ClipGain::from_tenths(-40),
        reverse: Some(false),
        fade_in: Some(480),
        fade_out: Some(46_500),
        ..SoundSettings::default()
    };
    p.apply(&select.edit(Some(1), SoundChange::Set(new)).unwrap());
    let select = p.clip_sounds(0, 48_000).unwrap();
    assert!(!select.pieces()[1].window.reverse);
    let r = &p.clips[0].sounds[1].reading;
    assert_eq!(r.from, Exact::whole(2));
    assert_eq!(r.map, Some(p.maps[0].id));
    assert_eq!(r.fade_out, Exact::new(31, 32).unwrap());
    let speed = SoundSettings {
        speed: model::Speed::new(2, 1),
        ..SoundSettings::default()
    };
    select.edit(None, SoundChange::Set(speed)).unwrap_err();
    select.edit(Some(1), SoundChange::FadeOut(47_520)).unwrap();
    select
        .edit(Some(1), SoundChange::FadeOut(48_000))
        .unwrap_err();
    let mut stale = p.clone();
    stale.maps[0].points[1].frame += 2;
    let old = stale.clone();
    stale.apply(&select.edit(Some(1), SoundChange::Reverse).unwrap());
    assert_eq!(stale, old);
}

#[test]
fn find_the_previous_audible_cut_even_if_the_file_lists_it_last() {
    let mut piece = Project::from_text(SONG).unwrap();
    let cuts = &mut piece.clips[0].sounds;
    cuts[1]
        .crossfade
        .as_mut()
        .unwrap()
        .reading
        .unknown
        .insert("colour".into(), serde_json::json!(42));
    cuts.swap(0, 1);
    let mut draft = piece.anchors_for(0, 0, true).unwrap();
    draft.make_independent(true);
    assert_eq!(draft.readings(), 2);
    piece.try_apply(&draft.edit().unwrap()).unwrap();
    let cuts = &piece.clips[0].sounds;
    let join = &cuts[0].crossfade.as_ref().unwrap().reading;
    assert_eq!(join.map, cuts[1].reading.map);
    assert_ne!(join.map, cuts[0].reading.map);
    assert_eq!(join.unknown["colour"], serde_json::json!(42));
    assert!(!cuts[1].reading.unknown.contains_key("colour"));
}
