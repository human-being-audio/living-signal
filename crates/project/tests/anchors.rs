//! A damaged map or reference must not turn beats into frames.
#[path = "anchors/edits.rs"]
mod edits;

use project::{Exact, OpenError, Project};
use serde_json::{Value, json};
use timing::Quarters;

const SONG: &str = include_str!("songs/4-anchors.json");

fn written() -> Value {
    serde_json::from_str(SONG).expect("a song")
}

#[test]
fn anchors_and_both_sides_of_a_join_keep_their_units() {
    let opened = Project::read(SONG).unwrap();
    assert!(opened.mended.is_empty(), "{:?}", opened.mended);
    let project = opened.project;
    assert_eq!(project.sped_sounds(), [project.sounds[0].id].into());
    for rate in [44_100, 48_000, 96_000] {
        let song = project.song(rate).unwrap();
        let cut = &song.clips()[0].cuts()[1];
        let window = cut.window().unwrap();
        assert_eq!((window.first, window.end), (50_000, 96_000));
        assert_eq!(window.map_rate, Some(48_000));
        assert!(window.reverse);
        assert_eq!(window.fade_in, i64::from(rate / 100));
        let clock = cut.follow.as_ref().unwrap();
        assert_eq!(clock.from, Quarters::whole(2));
        assert_eq!(clock.to, Quarters::whole(4));
        let before = cut.crossfade.as_ref().unwrap().follow.as_ref().unwrap();
        assert_eq!(clock.id, before.id);
        assert_eq!(clock.map, before.map);
        assert_eq!(before.from, Quarters::ZERO);
    }
    let saved: Value = serde_json::from_str(&project.to_text()).unwrap();
    assert_eq!(saved["maps"], written()["maps"]);
    assert_eq!(saved["needs"], json!(["beat-map"]));
    assert_eq!(saved["clips"][0]["sounds"], written()["clips"][0]["sounds"]);
    assert_eq!(project, Project::from_text(&saved.to_string()).unwrap());
}

#[test]
fn a_missing_end_is_the_exact_inverse_at_the_file_end() {
    let mut p = Project::from_text(SONG).unwrap();
    p.clips[0].sounds[0].reading.to = None;
    let follow = p
        .cut(&p.clips[0].sounds[0], 48_000)
        .unwrap()
        .follow
        .unwrap();
    // The final line covers 46,000 frames in two beats.
    assert_eq!(follow.to, Quarters::new(116, 23).unwrap());
    p.clips[0].sounds[0].reading.to = Some(Exact::whole(6));
    assert!(p.cut(&p.clips[0].sounds[0], 48_000).is_none());
}

#[test]
fn invalid_anchors_and_crossed_clocks_silence_and_preserve_whole_cuts() {
    for (path, value) in [
        ("/maps/0/rate", json!(44_100)),
        ("/maps/0/points/1/beat", json!("4")),
        ("/maps/0/points/1/frame", json!(0)),
        ("/maps/0/points/1/frame", json!(96_001)),
        ("/maps/0/points/1/frame", json!(12.3)),
        ("/maps/0/points/2", Value::Null),
        ("/maps/0/points", json!([])),
        ("/maps/0/points/1/beat", json!("1/65537")),
    ] {
        let mut raw = written();
        *raw.pointer_mut(path).unwrap() = value;
        let mut text = raw.to_string();
        for _ in 0..2 {
            let opened = Project::read(&text).unwrap();
            assert!(
                opened
                    .mended
                    .iter()
                    .any(|s| s.contains("Break") && s.ends_with("(2 times)")),
                "{path} {:?}",
                opened.mended
            );
            if path != "/maps/0/rate" {
                assert!(opened.mended.iter().any(|s| s.contains("beat map 1")));
            }
            assert!(opened.project.clips[0].sounds.is_empty(), "{path}");
            text = opened.project.to_text();
            let kept: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(kept["maps"], raw["maps"], "{path}");
            assert_eq!(
                kept["clips"][0]["sounds"], raw["clips"][0]["sounds"],
                "{path}"
            );
            assert_eq!(kept["needs"], json!(["beat-map"]));
        }
    }
}

#[test]
fn refuse_a_conflicting_reading_even_on_the_outgoing_side() {
    for (name, value) in [
        ("map", Value::Null),
        ("map", json!("9900000000000001")),
        ("speed", json!("2")),
        ("advance", json!("1/2")),
        ("advance", Value::Null),
        ("fade_offset", Value::Null),
        ("fade_offset", json!("9/4")),
        ("from", json!("8")),
    ] {
        let mut raw = written();
        raw["clips"][0]["sounds"][1]["join"]["reading"][name] = value;
        let opened = Project::read(&raw.to_string()).unwrap();
        assert_eq!(opened.mended.len(), 1, "{name}");
        assert_eq!(opened.project.clips[0].sounds.len(), 1);
        let kept: Value = serde_json::from_str(&opened.project.to_text()).unwrap();
        assert_eq!(
            kept["clips"][0]["sounds"], raw["clips"][0]["sounds"],
            "{name}"
        );
    }
}

#[test]
fn a_fade_cannot_start_in_the_future_or_have_its_own_clock_at_fixed_speed() {
    for mapped in [true, false] {
        let mut raw = written();
        let reading = &mut raw["clips"][0]["sounds"][0]["reading"];
        if mapped {
            reading["fade_offset"] = json!("-1/8");
        } else {
            reading.as_object_mut().unwrap().remove("map");
            reading["to"] = json!("48000");
        }
        let opened = Project::read(&raw.to_string()).unwrap();
        assert_eq!(opened.mended.len(), 1);
        assert_eq!(opened.project.clips[0].sounds.len(), 1);
        let kept: Value = serde_json::from_str(&opened.project.to_text()).unwrap();
        assert_eq!(kept["clips"][0]["sounds"], raw["clips"][0]["sounds"]);
    }
}

#[test]
fn an_unknown_need_still_refuses_and_a_damaged_one_is_preserved() {
    let mut raw = written();
    raw["needs"] = json!(["beat-map", "future"]);
    let err = Project::read(&raw.to_string()).unwrap_err();
    assert!(matches!(err, OpenError::Needs(names) if names == ["future"]));
    for value in [json!([false]), json!(false)] {
        raw["needs"] = value;
        let opened = Project::read(&raw.to_string()).unwrap();
        assert_eq!(opened.mended.len(), 1);
        let kept: Value = serde_json::from_str(&opened.project.to_text()).unwrap();
        assert_eq!(kept["needs"], json!(["beat-map", false]));
    }
}

#[test]
fn even_an_anchor_after_the_end_of_a_cut_must_be_in_the_recording() {
    let mut raw = written();
    raw["maps"][0]["points"]
        .as_array_mut()
        .unwrap()
        .push(json!({"beat":"5","frame":120_001}));
    let opened = Project::read(&raw.to_string()).unwrap();
    assert_eq!(opened.project.clips[0].sounds, [] as [project::Cut; 0]);
    let kept: Value = serde_json::from_str(&opened.project.to_text()).unwrap();
    assert_eq!(kept["clips"][0]["sounds"], raw["clips"][0]["sounds"]);
    assert_eq!(kept["maps"], raw["maps"]);
}

#[test]
fn stopping_the_last_playable_cut_keeps_the_clock_of_a_damaged_one() {
    for side in [
        "/clips/0/sounds/1/reading",
        "/clips/0/sounds/1/join/reading",
    ] {
        let mut raw = written();
        // The other cut still needs its clock if somebody repairs
        // the conflicting speed, including on the hidden side.
        raw.pointer_mut(side).unwrap()["speed"] = json!("2");
        let mut p = Project::read(&raw.to_string()).unwrap().project;
        assert_eq!(p.clips[0].sounds.len(), 1);
        p.apply(&p.beat_anchors(0, 0).unwrap().stop_following().unwrap());
        assert!(p.clips[0].sounds[0].reading.map.is_none());
        let mut saved: Value = serde_json::from_str(&p.to_text()).unwrap();
        assert_eq!(saved["maps"], raw["maps"]);
        assert_eq!(saved["clips"][0]["sounds"][1], raw["clips"][0]["sounds"][1]);
        saved
            .pointer_mut(side)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove("speed");
        let fixed = Project::read(&saved.to_string()).unwrap();
        assert_eq!(fixed.mended, [] as [String; 0]);
        assert_eq!(fixed.project.clips[0].sounds.len(), 2);
    }
}
