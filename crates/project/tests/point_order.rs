//! A file can interleave the two sides of a jump with points at other beats.

use model::Performance;
use project::{Edit, LaneEdit, OpenError, Project};
use serde_json::{Value, json};
use timing::{Occurrence, Quarters};

const DEVICE: &str = "0000000000000022";

fn file() -> Value {
    let control = json!({"turns":{"part":DEVICE,"what":"oversampling"}, "steps":[
        {"at":"0","value":0.0,"line":true},
        {"at":"1","value":0.25,"future":"arrival"},
        {"at":"3","value":0.5,"future":"later"},
        {"at":"1","value":1.0,"future":"departure"}
    ]});
    json!({"format":"song","version":4,
           "tracks":[{"devices":[{"kind":"drive","id":DEVICE}]}],
           "controls":[control]})
}

fn saved(project: &Project) -> Value {
    serde_json::from_str(&project.to_text()).expect("a written song")
}

#[test]
fn playback_and_the_editor_follow_the_same_shuffled_jump() {
    let beat = Quarters::whole;
    let project = Project::from_text(&file().to_string()).unwrap();
    let song = project.song(48_000).unwrap();
    let mut live = Performance::new(&song);
    // At 120 BPM quarter two is frame 48,000, in the 188th callback.
    for block in 1..=188 {
        live.play_control(&song, 0, Occurrence::new(256 * block))
            .unwrap();
    }
    let lane = &project.controls[0];
    assert_eq!(live.sent(0), Some(1.0));
    assert_eq!(lane.value_at(beat(2)), Some(1.0));
    assert_eq!(lane.step_at(beat(2)), Some(2));
    assert_eq!(lane.value_at(Quarters::new(1, 2).unwrap()), Some(0.125));
}

#[test]
fn fields_stay_with_their_side_after_save_capture_and_delete() {
    let mut input = file();
    // Different fractions can name the same beat.
    input["controls"][0]["steps"][3]["at"] = "2/2".into();
    let project = Project::from_text(&input.to_string()).unwrap();
    let expected = json!([
        {"at":"0","value":0.0,"line":true},
        {"at":"1","value":0.25,"future":"arrival"},
        {"at":"1","value":1.0,"future":"departure"},
        {"at":"3","value":0.5,"future":"later"}
    ]);
    assert_eq!(saved(&project)["controls"][0]["steps"], expected);
    let song = project.song(48_000).unwrap();
    let mut live = Performance::new(&song);
    live.turn(&song, 0, 0.75, Quarters::whole(4)).unwrap();
    let take = live.take(&song, Quarters::whole(5)).unwrap();
    let mut kept = project
        .try_with_recorded(&take, &std::collections::HashMap::new())
        .unwrap();
    let written = saved(&kept);
    assert_eq!(
        &written["controls"][0]["steps"].as_array().unwrap()[..4],
        expected.as_array().unwrap()
    );
    kept.apply(&Edit::Lane {
        control: kept.controls[0].id,
        edit: LaneEdit::Remove(1),
    });
    let again = Project::from_text(&kept.to_text()).unwrap();
    assert_eq!(saved(&again)["controls"][0]["steps"][1], expected[2]);
}

#[test]
fn repairing_a_shuffled_tempo_jump_keeps_the_fields_in_order() {
    let input = json!({"format":"song","version":4,"tempos":[
        {"at":"4","speed":"90","future":"arrival"},
        {"at":"8","speed":"110","future":"later"},
        {"at":"4","speed":"60","future":"departure"}
    ]})
    .to_string();
    // Unlike lanes, out-of-order tempos need a repair and a warning.
    assert!(matches!(
        Project::from_text(&input),
        Err(OpenError::Broken(_))
    ));
    let opened = Project::read(&input).unwrap();
    assert_eq!(opened.mended, ["the tempo"]);
    let expected = json!([
        {"at":"4","speed":"90","future":"arrival"},
        {"at":"4","speed":"60","future":"departure"},
        {"at":"8","speed":"110","future":"later"}
    ]);
    assert_eq!(saved(&opened.project)["tempos"], expected);
    let again = Project::from_text(&opened.project.to_text()).unwrap();
    assert_eq!(saved(&again)["tempos"], expected);
}

#[test]
fn an_omitted_tempo_or_meter_cannot_lend_its_fields_to_a_neighbor() {
    let input = json!({"format":"song","version":4,"tempos":[
        {"at":"4","speed":"0","future":"broken"},
        {"at":"4","speed":"60","future":"good"}
    ], "meters":[
        {"bar":2,"beats":3,"unit":4,"future":"kept"},
        {"bar":1,"beats":4,"unit":4,"future":"before"},
        {"bar":2,"beats":5,"unit":4,"future":"copy"}
    ]})
    .to_string();
    let opened = Project::read(&input).unwrap();
    let stored = saved(&opened.project);
    assert_eq!(
        stored["tempos"],
        json!([{"at":"4","speed":"60","future":"good"}])
    );
    assert_eq!(
        stored["meters"],
        json!([
            {"bar":1,"beats":4,"unit":4,"future":"before"},
            {"bar":2,"beats":3,"unit":4,"future":"kept"}
        ])
    );
}
