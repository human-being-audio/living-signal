//! Applying an earlier take must account for intervening edits.

use model::Performance;
use project::{Edit, LaneEdit, Project, Step};
use serde_json::{Value, json};
use std::collections::HashMap;
use timing::Quarters;

fn q(n: u32) -> Quarters {
    Quarters::whole(n)
}

fn sweep() -> Project {
    let mut file: Value =
        serde_json::from_str(include_str!("songs/4-everything.json")).expect("the example file");
    file["controls"][2]["steps"] = json!([
        {"at":"0","value":0.25},{"at":"8","value":1.0,"from":"unchanged"}
    ]);
    Project::from_text(&file.to_string()).expect("a project with a held lane")
}

fn turn(project: &Project) -> model::Song {
    let song = project.song(48_000).expect("a playable song");
    let mut performance = Performance::new(&song);
    performance
        .turn(&song, 2, 0.75, q(1))
        .expect("a turn by hand");
    performance
        .take(&song, q(4))
        .expect("a four-quarter performance")
}

#[test]
fn a_future_point_and_its_fields_survive_on_the_lane_that_was_performed() {
    let mut project = sweep();
    let take = turn(&project);
    project.apply(&Edit::Lane {
        control: project.controls[2].id,
        edit: LaneEdit::Change {
            step: 1,
            at: q(10),
            value: 0.5,
        },
    });
    let captured = project.try_with_recorded(&take, &HashMap::new()).unwrap();
    let file: Value = serde_json::from_str(&captured.to_text()).unwrap();
    assert_eq!(
        file["controls"][2]["steps"],
        json!([
            {"at":"0","value":0.25},{"at":"1","value":0.75},
            {"at":"4","value":0.25},{"at":"10","value":0.5,"from":"unchanged"}
        ])
    );
}

#[test]
fn a_post_recording_edit_during_a_held_turn_is_a_conflict() {
    let mut project = sweep();
    let take = turn(&project);
    project.apply(&Edit::Lane {
        control: project.controls[2].id,
        edit: LaneEdit::Add(Step::new(q(2), 0.5)),
    });
    let problem = project
        .try_with_recorded(&take, &HashMap::new())
        .expect_err("two writes to this lane");
    assert!(problem.contains("Undo"));
}

#[test]
fn a_take_with_no_changes_does_not_resurrect_deleted_music() {
    let mut project = sweep();
    let song = project.song(48_000).unwrap();
    let take = Performance::new(&song).take(&song, q(4)).unwrap();
    assert_eq!(take, song);
    project.controls[2].steps.clear();
    project.tracks[1].placements.clear();
    let written = project.try_with_recorded(&take, &HashMap::new()).unwrap();
    assert_eq!(written.to_text(), project.to_text());
}

#[test]
fn a_later_edit_changes_only_the_resumed_part_of_the_sweep() {
    let mut project = sweep();
    project.controls[2].steps[0].line = true;
    let take = turn(&project);
    project.apply(&Edit::Lane {
        control: project.controls[2].id,
        edit: LaneEdit::Change {
            step: 1,
            at: q(10),
            value: 0.5,
        },
    });
    let captured = project.try_with_recorded(&take, &HashMap::new()).unwrap();
    captured
        .song(48_000)
        .expect("the resume goes to the edited point");
    assert_eq!(Project::from_text(&captured.to_text()).unwrap(), captured);
    let saved: Value = serde_json::from_str(&captured.to_text()).unwrap();
    assert_eq!(
        saved["controls"][2]["steps"],
        json!([
            {"at":"0","value":0.25,"line":true,"source_line":["0","8",0.25,1.0]},
            {"at":"1","value":0.34375},{"at":"1","value":0.75},
            {"at":"4","value":0.625,"line":true},{"at":"10","value":0.5,"from":"unchanged"}
        ])
    );
    assert_eq!(captured.controls[2].value_at(q(7)), Some(0.5625));
}
