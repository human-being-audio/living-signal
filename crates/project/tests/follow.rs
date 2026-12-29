//! Arrangement gestures that also carry the selected parts of their controls.

use std::path::Path;

use project::{
    Address, Clip, Control, Cut, Device, Edit, Format, History, Id, Note, Placement, Project,
    Reading, Sound, Step, Track, What,
};
use serde_json::{Value, json};
use timing::Quarters;

type Placed = (usize, Placement);

fn q(n: u32) -> Quarters {
    Quarters::whole(n)
}

fn song() -> Project {
    let sound = Sound::new(Path::new("Room.wav"), "33".repeat(32), (48_000, 96_000, 2));
    let notes = Clip {
        length: q(2),
        notes: vec![Note {
            key: 60,
            length: q(1),
            ..Note::default()
        }],
        ..Clip::default()
    };
    let audio = Clip {
        length: q(2),
        sounds: vec![Cut {
            reading: Reading::new(sound.id, 12_345),
            ..Cut::default()
        }],
        ..Clip::default()
    };
    let track = |clip| Track {
        placements: vec![Placement {
            clip,
            at: q(1),
            length: q(2),
            ..Placement::default()
        }],
        devices: vec![Device::plugin(Format::Clap, "test.filter", "Filter", false)],
        ..Track::default()
    };
    let tracks = vec![track(0), track(1), track(0)];
    let ramp = |track: &Track| Control {
        turns: Address::new(track.devices[0].id, 14),
        steps: vec![
            Step::line(q(0), 0.0),
            Step::new(q(4), 1.0),
            Step::new(q(4), 0.125),
        ],
        ..Control::default()
    };
    Project {
        clips: vec![notes, audio].into(),
        sounds: vec![sound].into(),
        controls: tracks.iter().map(ramp).collect(),
        tracks: tracks.into(),
        ..Project::default()
    }
}

fn pair(song: &Project) -> Vec<Placed> {
    vec![
        (0, song.tracks[0].placements[0]),
        (1, song.tracks[1].placements[0]),
    ]
}

fn moved(pieces: &[Placed], at: u32) -> Vec<Placed> {
    pieces
        .iter()
        .map(|&(t, p)| (t, Placement { at: q(at), ..p }))
        .collect()
}

fn shift(song: &Project, at: u32) -> Result<Edit, &'static str> {
    let remove = pair(song);
    let add = moved(&remove, at);
    song.follow(Edit::Place { remove, add })
}

/// A surviving part of the original four-beat sweep.
fn piece(at: u32, value: f64, offset: u32) -> Step {
    let original = model::SourceLine {
        offset: q(offset),
        length: q(4),
        from: 0.0,
        to: 1.0,
    };
    Step {
        source_line: Some(original.into()),
        ..Step::line(q(at), value)
    }
}

#[test]
fn a_move_carries_two_ramps_without_interior_points_in_one_undo() {
    let original = song();
    let mut history = History::new(original.clone());
    let edit = shift(&original, 5).expect("same tracks");
    history.edit(edit.name(), |song| song.apply(&edit));
    assert_eq!(history.undo_name(), Some("Move clips"));
    let after = history.now().clone();
    for (t, old) in pair(&original) {
        assert_eq!(after.tracks[t].placements[0].id, old.id);
        assert_eq!(after.tracks[t].placements[0].at, q(5));
        assert_eq!(
            after.controls[t].steps,
            [
                piece(0, 0.0, 0),
                Step::new(q(1), 0.25),
                piece(3, 0.75, 3),
                Step::new(q(4), 1.0),
                Step::new(q(4), 0.125),
                piece(5, 0.25, 1),
                Step::new(q(7), 0.75),
                Step::new(q(7), 0.125),
            ]
        );
    }
    assert_eq!(after.clips, original.clips);
    assert_eq!(after.sounds, original.sounds);
    assert_eq!(after.tracks[2], original.tracks[2]);
    assert_eq!(after.controls[2], original.controls[2]);
    let reopened = Project::from_text(&after.to_text()).unwrap();
    assert_eq!(reopened.controls, after.controls);
    reopened.song(48_000).expect("still playable");
    assert!(history.undo());
    assert_eq!(history.now(), &original);
    assert!(!history.undo());
    assert!(history.redo());
    assert_eq!(history.now(), &after);
}

#[test]
fn the_destination_wins_even_over_its_own_source() {
    let mut project = song();
    let edit = shift(&project, 2).unwrap();
    project.apply(&edit);
    assert_eq!(
        project.controls[0].steps,
        [
            piece(0, 0.0, 0),
            Step::new(q(1), 0.25),
            piece(2, 0.25, 1),
            Step::new(q(4), 0.75),
            Step::new(q(4), 1.0),
            Step::new(q(4), 0.125),
        ]
    );
}

#[test]
fn duplication_keeps_the_arrival_and_departure_fields_of_a_jump_separate() {
    let mut file: Value = serde_json::from_str(&song().to_text()).unwrap();
    file["controls"][0]["steps"] = json!([
        {"at":"0","value":0.0,"line":true},
        {"at":"1","value":0.25,"tag":"land"},
        {"at":"1","value":0.75,"tag":"leave"},
        {"at":"4","value":0.3,"tag":"covered"},
        {"at":"6","value":0.6,"tag":"later"}
    ]);
    let mut song = Project::from_text(&file.to_string()).unwrap();
    let edit = song.follow(song.duplicate(&pair(&song)).unwrap()).unwrap();
    song.apply(&edit);
    let text = song.to_text();
    let written: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        written["controls"][0]["steps"],
        json!([
            {"at":"0","value":0.0,"line":true},
            {"at":"1","value":0.25,"tag":"land"},
            {"at":"1","value":0.75,"tag":"leave"},
            {"at":"3","value":0.25,"tag":"land"},
            {"at":"3","value":0.75,"tag":"leave"},
            {"at":"5","value":0.3},
            {"at":"6","value":0.6,"tag":"later"}
        ])
    );
    let mut reopened = Project::from_text(&text).unwrap();
    let edit = reopened
        .follow(Edit::Place {
            remove: pair(&reopened),
            add: vec![],
        })
        .unwrap();
    reopened.apply(&edit);
    let written: Value = serde_json::from_str(&reopened.to_text()).unwrap();
    assert_eq!(
        written["controls"][0]["steps"][1],
        json!({"at":"1","value":0.25})
    );
    assert_eq!(written["controls"][0]["steps"][2]["tag"], "land");
}

#[test]
fn a_cut_pastes_the_original_lane_back_at_the_same_beat_even_after_another_edit() {
    let mut project = song();
    let selected = pair(&project);
    let copied = project.copy_lanes(&selected).unwrap();
    let cut = project
        .follow(Edit::Place {
            remove: selected.clone(),
            add: vec![],
        })
        .unwrap();
    project.apply(&cut);
    assert_eq!(project.controls[0].steps[1], Step::new(q(1), 0.25));
    project.controls[0].steps = vec![Step::new(q(0), 0.625)];
    let paste = project.paste_lanes(selected, &copied).unwrap();
    project.apply(&paste);
    assert_eq!(
        project.controls[0].steps,
        [
            Step::new(q(0), 0.625),
            piece(1, 0.25, 1),
            Step::new(q(3), 0.75),
            Step::new(q(3), 0.625)
        ]
    );
    assert_eq!(project.controls[1].steps[1], piece(1, 0.25, 1));
}

#[test]
fn a_paste_after_track_and_lane_reordering_still_addresses_the_same_controls() {
    let mut project = song();
    let mut selected = pair(&project);
    let copied = project.copy_lanes(&selected).unwrap();
    let track = project.tracks.remove(0);
    project.tracks.push(track);
    project.controls.swap(0, 1);
    project.controls[0].steps = vec![Step::new(q(0), 0.875)];
    selected[0].0 = 2;
    selected[1].0 = 0;
    let paste = project.paste_lanes(moved(&selected, 5), &copied).unwrap();
    project.apply(&paste);
    assert_eq!(
        project.controls[0].steps,
        [
            Step::new(q(0), 0.875),
            piece(5, 0.25, 1),
            Step::new(q(7), 0.75),
            Step::new(q(7), 0.875)
        ]
    );
    assert_eq!(project.controls[1].steps[3], piece(5, 0.25, 1));
    assert_eq!(project.tracks[1].placements.len(), 1);
    assert_eq!(project.controls[2].steps.len(), 3);
}

#[test]
fn a_missing_target_or_unknown_plugin_setting_refuses_the_whole_group() {
    let mut project = song();
    let before = pair(&project);
    let copy = project.copy_lanes(&before).unwrap();
    let mut add = moved(&before, 6);
    add[1].0 = 2;
    project
        .follow(Edit::Place {
            remove: before.clone(),
            add,
        })
        .expect_err("no route to another device");
    project.tracks[1].devices[0].id = Id::new();
    project
        .paste_lanes(moved(&before, 5), &copy)
        .expect_err("the device changed");
    project.controls[1].turns.part = project.tracks[1].devices[0].id;
    project.controls[1].steps = vec![Step::new(q(2), 0.75)];
    shift(&project, 5).expect_err("no initial plugin value");
    assert_eq!(pair(&project), before);
}

#[test]
fn a_stale_preview_never_moves_half_the_selection_or_overwrites_a_later_lane_edit() {
    let original = song();
    let edit = shift(&original, 5).unwrap();
    let check = |mut project: Project| {
        let before = project.to_text();
        project.apply(&edit);
        assert_eq!(project.to_text(), before);
    };
    let mut project = original.clone();
    project.tracks[0].placements[0].id = Id::new();
    check(project);
    let mut project = original.clone();
    project.controls[1].steps[0].value = -0.0;
    check(project);
    let mut project = original.clone();
    project.controls[1].turns.what = What::Number(15);
    check(project);
    let mut project = original;
    project.clips[1].id = Id::new();
    check(project);
}

#[test]
fn pasting_a_phrase_onto_itself_does_not_break_a_perfectly_good_ramp() {
    let mut song = song();
    let before = song.controls.clone();
    let selected = pair(&song);
    let copy = song.copy_lanes(&selected).unwrap();
    let edit = song.paste_lanes(selected, &copy).unwrap();
    song.apply(&edit);
    assert_eq!(song.controls, before);
}

#[test]
fn a_lane_added_between_preview_and_release_cannot_be_left_behind() {
    let mut song = song();
    let edit = shift(&song, 5).unwrap();
    song.controls.push(Control {
        turns: Address::new(song.tracks[1].devices[0].id, 5),
        steps: vec![Step::new(q(2), 0.75)],
        ..Control::default()
    });
    let before = song.to_text();
    song.apply(&edit);
    assert_eq!(song.to_text(), before);
}

#[test]
fn the_work_limit_counts_the_product_of_lanes_and_intervals() {
    let mut song = song();
    song.tracks[0].placements = (0..1024)
        .map(|i| Placement {
            at: q(i * 3),
            length: q(1),
            ..Placement::default()
        })
        .collect();
    let part = song.tracks[0].devices[0].id;
    song.controls = (0_u32..257)
        .map(|number| Control {
            turns: Address::new(part, number),
            steps: vec![Step::new(q(0), 0.5)],
            ..Control::default()
        })
        .collect();
    let selected: Vec<_> = song.tracks[0].placements.iter().map(|&p| (0, p)).collect();
    let edit = song.duplicate(&selected).expect("plain placements fit");
    let problem = song
        .follow(edit)
        .expect_err("a quarter of a million intervals across lanes");
    assert!(problem.contains("fewer"));
}

#[test]
fn a_cut_point_gets_its_fields_from_the_clipboard_not_its_new_neighbour() {
    let mut file: Value = serde_json::from_str(&song().to_text()).unwrap();
    file["controls"][0]["steps"] = json!([
        {"at":"0","value":0.0},
        {"at":"1","value":0.25,"tag":"first"},
        {"at":"1","value":0.5,"tag":"second"},
        {"at":"4","value":0.5,"line":true},
        {"at":"6","value":1.0,"tag":"overwritten"}
    ]);
    let mut song = Project::from_text(&file.to_string()).unwrap();
    let selected = pair(&song);
    let copied = song.copy_lanes(&selected).unwrap();
    let cut = song
        .follow(Edit::Place {
            remove: selected.clone(),
            add: vec![],
        })
        .unwrap();
    song.apply(&cut);
    let paste = song.paste_lanes(moved(&selected, 5), &copied).unwrap();
    song.apply(&paste);
    let written: Value = serde_json::from_str(&song.to_text()).unwrap();
    assert_eq!(
        written["controls"][0]["steps"],
        json!([
            {"at":"0","value":0.0},
            {"at":"3","value":0.5},
            {"at":"4","value":0.5,"line":true,"source_line":["0","2",0.5,1.0]},
            {"at":"5","value":0.75},
            {"at":"5","value":0.25,"tag":"first"},
            {"at":"5","value":0.5,"tag":"second"},
            {"at":"7","value":1.0}
        ])
    );
}
