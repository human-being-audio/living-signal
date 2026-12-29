//! A cut is a position on a line. It does not replace the visible points.

use project::{Edit, LaneEdit, Project, Step};
use serde_json::{Value, json};
use timing::Quarters;

const TRIANGLE: &str = include_str!("songs/4-line-parts.json");
const fn q(n: u32) -> Quarters {
    Quarters::whole(n)
}

fn apply(song: &mut Project, edit: LaneEdit) {
    song.apply(&Edit::Lane {
        control: song.controls[0].id,
        edit,
    });
}

fn written(song: &Project) -> Value {
    serde_json::from_str(&song.to_text()).expect("a saved song")
}

#[test]
fn a_stopped_turn_closes_the_original_sweep_and_starts_a_new_one() {
    let mut song = Project::from_text(TRIANGLE).unwrap();
    let cut = Quarters::new(827, 750).unwrap();
    song.controls[0].steps = vec![Step::line(q(0), 0.0), Step::new(q(2), 1.0)];
    assert_eq!(written(&song)["needs"], json!(["mixer-lanes"]));
    apply(
        &mut song,
        LaneEdit::Jump {
            at: cut,
            value: 0.9,
        },
    );
    assert_eq!(song.controls[0].value_at(q(1)), Some(0.5));
    assert_eq!(song.controls[0].value_at(cut), Some(0.9));
    let saved = written(&song);
    assert_eq!(
        saved["controls"][0]["steps"],
        json!([
            {"at":"0","value":0.0,"line":true,"source_line":["0","2",0.0,1.0]},
            {"at":"827/750","value":827.0/1500.0},
            {"at":"827/750","value":0.9,"line":true},
            {"at":"2","value":1.0}
        ])
    );
    assert_eq!(Project::from_text(&saved.to_string()).unwrap(), song);
    assert_eq!(saved["needs"], json!(["mixer-lanes", "line-parts"]));
    apply(
        &mut song,
        LaneEdit::Change {
            step: 1,
            at: cut,
            value: 0.5,
        },
    );
    assert_eq!(written(&song)["needs"], json!(["mixer-lanes"]));
    assert_eq!(
        song.controls[0].value_at(Quarters::new(827, 1500).unwrap()),
        Some(0.25)
    );
}

#[test]
fn edits_replace_only_the_lines_they_change() {
    for edit in [
        LaneEdit::Add(Step::new(q(1), 0.375)),
        LaneEdit::Change {
            step: 0,
            at: q(0),
            value: -0.0,
        },
        LaneEdit::Change {
            step: 1,
            at: q(1),
            value: 0.375,
        },
        LaneEdit::Line {
            step: 0,
            line: false,
        },
        LaneEdit::Remove(1),
    ] {
        let mut song = Project::from_text(TRIANGLE).unwrap();
        apply(&mut song, edit);
        let steps = &song.controls[0].steps;
        assert!(steps[0].source_line.is_none());
        let second = steps[steps.len() - 2].source_line.as_ref().unwrap();
        assert_eq!(second.offset, Quarters::new(1, 2).unwrap());
        assert_eq!(second.length, q(2));
        assert_eq!(Project::from_text(&song.to_text()).unwrap(), song);
    }
}

#[test]
fn a_bad_original_never_costs_a_point_or_the_next_line() {
    let original = Project::from_text(TRIANGLE).unwrap();
    let mut expected = original.clone();
    expected.controls[0].steps[0].source_line = None;
    for raw in [
        json!(null),
        json!(false),
        json!({}),
        json!(["0", "2", 0.0]),
        json!(["0", "2", 0.0, 1.0, 2.0]),
        json!(["0", "1/0", 0.0, 1.0]),
        json!(["-1", "2", 0.0, 1.0]),
        json!(["0", "0", 0.0, 1.0]),
        json!(["0", "1", 0.0, 1.0]),
        json!(["0", "2", -0.0, 1.0]),
        json!(["0", "2", 0.0, 0.875]),
        json!(["0", "2", "0.0", 1.0]),
    ] {
        let mut file = written(&original);
        file["controls"][0]["steps"][0]["source_line"] = raw;
        file["controls"][0]["steps"][0]["later"] = json!(true);
        let text = file.to_string();
        assert!(Project::from_text(&text).is_err(), "{text}");
        let repaired = Project::read(&text).unwrap();
        assert_eq!(repaired.mended.len(), 1);
        let mut correct = written(&expected);
        correct["controls"][0]["steps"][0]["later"] = json!(true);
        assert_eq!(written(&repaired.project), correct);
        assert_eq!(
            Project::from_text(&repaired.project.to_text()).unwrap(),
            repaired.project
        );
    }
}

#[test]
fn a_source_requires_a_line_and_an_end() {
    for index in [1, 2, 4] {
        let song = Project::from_text(TRIANGLE).unwrap();
        let mut file = written(&song);
        file["controls"][0]["steps"][index]["source_line"] = json!(["0", "2", 0.0, 1.0]);
        let repaired = Project::read(&file.to_string()).unwrap();
        assert_eq!(repaired.mended.len(), 1);
        assert_eq!(repaired.project, song);
    }
}

#[test]
fn a_dormant_lane_keeps_its_original_without_becoming_active() {
    let mut file: Value = serde_json::from_str(TRIANGLE).unwrap();
    let mut second = file["controls"][0].clone();
    second["id"] = json!("ea00000000000002");
    file["controls"][0]["steps"] = json!([{"at":"0","value":0.0}]);
    file["controls"].as_array_mut().unwrap().push(second);
    let mut opened = Project::read(&file.to_string()).unwrap();
    assert_eq!(opened.project.controls.len(), 1);
    for _ in 0..2 {
        let saved = written(&opened.project);
        assert_eq!(saved["needs"], json!(["mixer-lanes", "line-parts"]));
        opened = Project::read(&saved.to_string()).unwrap();
        assert_eq!(opened.project.controls.len(), 1);
        assert_eq!(opened.project.controls[0].steps, [Step::new(q(0), 0.0)]);
    }
}
