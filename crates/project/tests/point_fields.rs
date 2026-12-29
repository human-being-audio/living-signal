//! A take may replace part of a lane. Optional fields belong to their own point.

use model::Performance;
use project::{Edit, LaneEdit, Project, Step};
use serde_json::{Value, json};
use timing::{Loop, Quarters};

fn song(steps: &Value) -> Project {
    let mut file: Value =
        serde_json::from_str(include_str!("songs/4-everything.json")).expect("a saved song");
    file["controls"][2]["steps"] = steps.clone();
    Project::from_text(&file.to_string()).expect("with a plugin lane")
}

fn written(project: &Project) -> Value {
    let mut file: Value = serde_json::from_str(&project.to_text()).expect("saved");
    file["controls"][2]["steps"].take()
}

fn take(original: &Project, at: u32, until: u32, looping: Option<Loop>) -> Project {
    let song = original.song(48_000).expect("a song");
    let mut live = Performance::new(&song);
    if let Some(region) = looping {
        live = live.in_loop(region).expect("a valid loop");
    }
    live.turn(&song, 2, 0.75, Quarters::whole(at))
        .expect("an on-time turn");
    let captured = live.take(&song, Quarters::whole(until)).expect("a take");
    let kept = original.with_take(&captured);
    Project::from_text(&kept.to_text()).expect("it reopens")
}

#[test]
fn a_later_turn_leaves_both_sides_of_an_earlier_jump_and_repeated_holds_intact() {
    let original = song(&json!([
        {"at":"0", "value":0.25},
        {"at":"1", "value":0.25, "future":"arriving"},
        {"at":"1", "value":0.5, "future":"leaving"},
        {"at":"2", "value":0.5, "future":"hold"},
        {"at":"4", "value":0.5, "future":"end of hand"},
        {"at":"4", "value":0.125, "future":"back"},
        {"at":"5", "value":0.125, "future":"later"}
    ]));
    let expected = json!([
        {"at":"0", "value":0.25},
        {"at":"1", "value":0.25, "future":"arriving"},
        {"at":"1", "value":0.5, "future":"leaving"},
        {"at":"2", "value":0.5, "future":"hold"},
        {"at":"3", "value":0.75},
        {"at":"4", "value":0.5, "future":"end of hand"},
        {"at":"4", "value":0.125, "future":"back"},
        {"at":"5", "value":0.125, "future":"later"}
    ]);
    assert_eq!(written(&take(&original, 3, 4, None)), expected);
    let region = Loop::new(Quarters::whole(1), Quarters::whole(4)).unwrap();
    assert_eq!(written(&take(&original, 6, 7, Some(region))), expected);
}

#[test]
fn a_turn_on_a_jump_keeps_the_arrival_but_does_not_inherit_the_replaced_points_fields() {
    let original = song(&json!([
        {"at":"0","value":0.25,"line":true},
        {"at":"2","value":1.0,"future":"left"},
        {"at":"2","value":0.125,"future":"right"},
        {"at":"4","value":0.5,"future":"end"}
    ]));
    let captured = take(&original, 2, 4, None);
    assert_eq!(
        written(&captured),
        json!([
            {"at":"0","value":0.25,"line":true},
            {"at":"2","value":1.0,"future":"left"},
            {"at":"2","value":0.75},
            {"at":"4","value":0.5,"future":"end"}
        ])
    );
}

#[test]
fn an_erased_points_extra_fields_never_come_back_on_a_later_edit() {
    let original = song(&json!([
        {"at":"0","value":0.25},
        {"at":"2","value":0.125,"future":"gone"},
        {"at":"4","value":0.5}
    ]));
    let source = original.song(48_000).unwrap();
    let mut live = Performance::new(&source);
    live.turn(&source, 2, 0.75, Quarters::whole(1)).unwrap();
    let recorded = live.take(&source, Quarters::whole(4)).unwrap();
    let mut current = original.with_take(&recorded);
    current.apply(&Edit::Lane {
        control: current.controls[2].id,
        edit: LaneEdit::Add(Step::new(Quarters::whole(2), 0.4)),
    });
    assert_eq!(written(&current)[2], json!({"at":"2","value":0.4}));
}

#[test]
fn writing_out_several_passes_preserves_the_original_points_in_the_first() {
    let points = json!([
        {"at":"0", "value":0.125, "future":"first"},
        {"at":"0", "value":0.25, "future":"start"},
        {"at":"1", "value":0.25, "future":"one"},
        {"at":"1", "value":0.5, "future":"two"},
        {"at":"2", "value":0.5, "future":"three"}
    ]);
    let original = song(&points);
    let source = original.song(48_000).unwrap();
    let region = Loop::new(Quarters::whole(1), Quarters::whole(4)).unwrap();
    let live = Performance::new(&source).in_loop(region).unwrap();
    let captured = live.capture(&source, Quarters::whole(7)).unwrap();
    let result = written(&original.with_take(&captured));
    for (i, expected) in points.as_array().unwrap().iter().enumerate() {
        assert_eq!(result[i], *expected);
    }
}
