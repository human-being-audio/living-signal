//! Keep the decisions, including unknown fields. Never let a broken
//! clock play as an ordinary reading on the next Save and Open.

use project::{History, Id, Project, Reading, SoundChange, SoundSettings};
use serde_json::{Value, json};

const SONG: &str = include_str!("songs/4-stretch.json");

#[test]
fn save_both_directions_tuning_and_the_origins_on_both_sides_of_a_join() {
    let opened = Project::read(SONG).unwrap();
    assert!(opened.mended.is_empty(), "{:?}", opened.mended);
    let song = opened.project;
    let guide = song.maps[0].stretch.as_ref().unwrap();
    assert_eq!(guide.forward[2], [73_331, 1272]);
    assert_eq!(guide.reverse[1], [16_000, 432]);
    for rate in [44_100, 48_000, 96_000] {
        let ready = song.song(rate).unwrap();
        let cut = &ready.clips()[0].cuts()[1];
        let incoming = cut.follow.as_ref().unwrap();
        assert_eq!(incoming.map.pitch(), Some((-83, 120_000)));
        let phase = incoming.phase.unwrap();
        assert_eq!((phase.frame, phase.shift.ratio()), (103_999, (1, 32)));
        let outgoing = cut.crossfade.as_ref().unwrap().follow.as_ref().unwrap();
        let phase = outgoing.phase.unwrap();
        assert_eq!((phase.frame, phase.shift.ratio()), (24_000, (1, 12)));
    }
    let kept: Value = serde_json::from_str(&song.to_text()).unwrap();
    let original: Value = serde_json::from_str(SONG).unwrap();
    for key in ["needs", "maps", "clips"] {
        assert_eq!(kept[key], original[key]);
    }
}

#[test]
fn a_broken_or_newer_search_never_plays_with_the_wrong_clock() {
    for (key, value) in [
        ("kind", json!("another")),
        ("version", json!(2)),
        ("frames", json!(119_999)),
        ("cents", json!(-1201)),
        ("cents", json!(1201)),
        ("forward", json!([[1, 512]])),
        ("forward", json!([[0, 512], [500, 512]])),
        ("forward", json!([[0, 512], [2000, 512], [1000, 512]])),
        ("forward", json!([[0, 4097]])),
        ("reverse", json!([[0, 512], [120_000, 1]])),
        ("reverse", json!([[0, 0]])),
        ("reverse", json!([[0, 1, 2]])),
        ("reverse", json!([])),
        ("reverse", Value::Null),
    ] {
        let mut raw: Value = serde_json::from_str(SONG).unwrap();
        raw["maps"][0]["stretch"][key] = value;
        let mut text = raw.to_string();
        for _ in 0..2 {
            let opened = Project::read(&text).unwrap();
            assert!(!opened.mended.is_empty(), "{key}");
            assert!(opened.project.clips[0].sounds.is_empty(), "{key}");
            text = opened.project.to_text();
            let kept: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(kept["needs"], json!(["beat-map", "stretch"]));
            assert_eq!(kept["maps"], raw["maps"], "{key}");
            assert_eq!(
                kept["clips"][0]["sounds"], raw["clips"][0]["sounds"],
                "{key}"
            );
        }
    }
}

#[test]
fn a_phase_has_to_name_an_attack_in_the_right_direction() {
    for phase in [
        json!([0, "1/2"]),
        json!([24000, "0"]),
        json!([103_999, "1/0"]),
        Value::Null,
    ] {
        let mut raw: Value = serde_json::from_str(SONG).unwrap();
        raw["clips"][0]["sounds"][1]["reading"]["phase"] = phase;
        let opened = Project::read(&raw.to_string()).unwrap();
        assert_eq!(opened.project.clips[0].sounds.len(), 1);
        let kept: Value = serde_json::from_str(&opened.project.to_text()).unwrap();
        assert_eq!(kept["clips"][0]["sounds"], raw["clips"][0]["sounds"]);
    }
}

#[test]
fn tuning_is_one_edit_and_does_not_need_another_search() {
    let song = Project::from_text(SONG).unwrap();
    let mut draft = song.beat_anchors(0, 1).unwrap();
    assert_eq!(draft.tuning(), Some(-83));
    draft.keep_pitch(Some(-1201)).unwrap_err();
    draft.keep_pitch(Some(1201)).unwrap_err();
    assert!(!draft.edited());
    draft.keep_pitch(Some(1200)).unwrap();
    assert!(draft.edited());
    assert!(draft.pitch_originals().is_none());
    let edit = draft.edit().unwrap();
    let mut history = History::new(song.clone());
    history.edit(edit.name(), |now| now.apply(&edit));
    let kept: Value = serde_json::from_str(&history.now().to_text()).unwrap();
    let mut expected: Value = serde_json::from_str(SONG).unwrap();
    expected["maps"][0]["stretch"]["cents"] = json!(1200);
    assert_eq!(kept["maps"], expected["maps"]);
    assert_eq!(kept["clips"], expected["clips"]);
    assert!(history.undo());
    assert_eq!(history.now(), &song);
    assert!(history.redo());
    let mut copy = history.now().clone();
    let mut separate = copy.beat_anchors(0, 1).unwrap();
    separate.make_independent(true);
    assert!(separate.pitch_originals().is_none());
    separate.keep_pitch(Some(-1200)).unwrap();
    copy.apply(&separate.edit().unwrap());
    assert_eq!(copy.maps.len(), 2);
    assert_eq!(copy.beat_anchors(0, 0).unwrap().tuning(), Some(1200));
    assert_eq!(copy.beat_anchors(0, 1).unwrap().tuning(), Some(-1200));
}

#[test]
fn removing_the_guide_or_turning_a_cut_around_releases_the_old_phase() {
    let mut song = Project::from_text(SONG).unwrap();
    let mut draft = song.beat_anchors(0, 1).unwrap();
    draft.keep_pitch(None).unwrap();
    song.apply(&draft.edit().unwrap());
    let saved: Value = serde_json::from_str(&song.to_text()).unwrap();
    assert_eq!(saved["needs"], json!(["beat-map"]));
    assert!(
        song.clips[0]
            .sounds
            .iter()
            .flat_map(project::Cut::readings)
            .all(|r| r.phase.is_none())
    );
    assert_eq!(Project::from_text(&song.to_text()).unwrap(), song);
    for change in [
        SoundChange::Reverse,
        SoundChange::Set(SoundSettings {
            reverse: Some(false),
            ..SoundSettings::default()
        }),
    ] {
        let mut song = Project::from_text(SONG).unwrap();
        song.apply(&song.remove_clip_crossfades(0).unwrap());
        let reads = song.clip_sounds(0, 48_000).unwrap();
        song.apply(&reads.edit(Some(1), change).unwrap());
        assert!(song.clips[0].sounds[0].reading.phase.is_some());
        assert!(song.clips[0].sounds[1].reading.phase.is_none());
        assert_eq!(Project::from_text(&song.to_text()).unwrap(), song);
    }
}

fn two() -> Project {
    let mut song = Project::from_text(SONG).expect("shared clock");
    let mut room = song.sounds[0].clone();
    room.id = Id::new();
    let mut clip = song.clips[0].clone();
    clip.id = Id::new();
    clip.sounds.truncate(1);
    clip.sounds[0].reading = Reading::new(room.id, 0);
    song.sounds.push(room);
    song.clips.push(clip);
    song
}

#[test]
fn only_apply_analysis_completed_for_the_right_microphones_and_revision() {
    let mut song = two();
    let ids = [song.sounds[0].id, song.sounds[1].id];
    let mut draft = song.beat_anchors(0, 0).unwrap();
    draft.link(&[0, 1]).unwrap();
    let wanted = draft.pitch_originals().unwrap();
    assert_eq!(wanted, ids.into());
    let valid = vec![[0, 751]];
    draft.edit().unwrap_err();
    draft
        .periods(wanted.clone(), valid.clone(), vec![])
        .unwrap_err();
    draft.link(&[]).unwrap();
    assert!(draft.pitch_originals().is_none());
    draft
        .periods(wanted.clone(), valid.clone(), valid.clone())
        .unwrap_err();
    draft.link(&[0, 1]).unwrap();
    draft.periods(wanted, valid.clone(), valid).unwrap();
    let edit = draft.edit().unwrap();
    let mut changed = song.clone();
    changed.sounds[0].hash = "ee".repeat(32);
    let before = changed.clone();
    changed.apply(&edit);
    assert_eq!(changed, before);
    song.apply(&edit);
    assert_eq!(song.maps.len(), 1);
    let guide = song.maps[0].stretch.as_ref().unwrap();
    assert_eq!(guide.cents, -83);
    assert_eq!(guide.forward, [[0, 751]]);
    assert!(song.clips[0].sounds[0].reading.phase.is_some());
    assert!(
        song.clips[0].sounds[1]
            .readings()
            .all(|r| r.phase.is_none())
    );
    assert_eq!(song.clips[1].sounds[0].reading.map, Some(song.maps[0].id));
    let saved = song.to_text();
    assert_eq!(Project::from_text(&saved).unwrap(), song);
    let raw: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(raw["maps"][0]["stretch"]["later"], 5);
}

#[test]
fn a_new_search_survives_a_toggle_in_the_same_draft() {
    let song = two();
    let mut draft = song.beat_anchors(1, 0).unwrap();
    assert_eq!(draft.tuning(), None);
    draft.keep_pitch(Some(0)).unwrap();
    let one = draft.pitch_originals().unwrap();
    assert_eq!(one, [song.sounds[1].id].into());
    draft.edit().unwrap_err();
    draft.periods(one, vec![[0, 451]], vec![[0, 403]]).unwrap();
    assert!(draft.pitch_originals().is_none());
    draft.edit().unwrap();
    draft.keep_pitch(None).unwrap();
    assert!(!draft.edited());
    draft.keep_pitch(Some(102)).unwrap();
    assert!(draft.pitch_originals().is_none());
}

#[test]
fn a_known_difference_between_the_starts_of_two_tapes_prevents_linking() {
    let batch = Id::new();
    for (one, two) in [(-480, -479), (-479, -480), (i64::MIN, i64::MAX)] {
        let mut song = self::two();
        song.sounds[0].recorded = Some((batch, one));
        song.sounds[1].recorded = Some((batch, two));
        let mut draft = song.beat_anchors(0, 0).unwrap();
        assert!(
            draft
                .link(&[0, 1])
                .unwrap_err()
                .contains("different frames")
        );
        assert!(!draft.edited());
        song.sounds[1].recorded = Some((batch, one));
        song.beat_anchors(0, 0).unwrap().link(&[0, 1]).unwrap();
        // An imported third recording is no evidence that the two
        // made together have a common first sample.
        let mut third = song.sounds[1].clone();
        third.recorded = None;
        third.id = Id::new();
        let mut clip = song.clips[1].clone();
        clip.id = Id::new();
        clip.sounds[0].reading.sound = third.id;
        song.sounds.push(third);
        song.clips.push(clip);
        song.clips[0].sounds.truncate(1);
        song.clips[0].sounds[0].reading = Reading::new(song.sounds[0].id, 0);
        song.sounds[1].recorded = Some((batch, two));
        let mut draft = song.beat_anchors(2, 0).unwrap();
        draft.link(&[0, 2]).unwrap();
        draft.link(&[1, 2, 0]).unwrap_err();
        assert_eq!(
            draft.originals(),
            [song.sounds[0].id, song.sounds[2].id].into()
        );
    }
}
