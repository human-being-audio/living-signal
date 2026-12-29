//! The color of a track, which is a hue. How light it has to be is up to whoever draws it.

use project::{Edit, HUES, Opened, Project, Track};
use serde_json::{Value, json};

fn with(hues: &[Option<u16>]) -> Project {
    let track = |&hue| Track {
        hue,
        ..Track::default()
    };
    let mut project = Project {
        tracks: hues.iter().map(track).collect(),
        ..Project::default()
    };
    project.tell_apart();
    project
}

#[test]
fn a_song_from_before_has_colors_by_the_places_of_its_tracks() {
    let project = with(&[None; 13]);
    let hues: Vec<_> = (0..13).map(|track| project.hue(track)).collect();
    assert_eq!(hues[..11], HUES);
    assert_eq!(hues[11..], HUES[..2]);
    let text: Value = serde_json::from_str(&project.to_text()).unwrap();
    assert_eq!(text["tracks"][0].get("hue"), None, "nobody chose it");
}

#[test]
fn a_color_is_kept_with_the_song_and_can_be_given_back() {
    let mut project = with(&[None, None]);
    let hue = |hue| Edit::Hue { track: 1, hue };
    project.apply(&hue(Some(300)));
    assert_eq!((project.hue(0), project.hue(1)), (HUES[0], 300));
    let again = Project::from_text(&project.to_text()).unwrap();
    assert_eq!(again, project);
    // A circle has no end.
    project.apply(&hue(Some(365)));
    assert_eq!(project.hue(1), 5);
    project.apply(&hue(None));
    assert_eq!(project.hue(1), HUES[1]);
    project.apply(&Edit::Hue {
        track: 9,
        hue: Some(1),
    });
    assert_eq!(hue(None).name(), "Color");
}

/// Whoever adds a track sees at once that it is another one.
#[test]
fn a_new_track_gets_the_color_that_the_fewest_have() {
    let mut project = with(&[Some(HUES[0]), Some(HUES[2]), None]);
    // The third has the third color, by its place, so two have that.
    for (edit, hue) in [
        (Edit::AddTrack, HUES[1]),
        (Edit::AddReturn, HUES[3]),
        (Edit::AddTrack, HUES[4]),
    ] {
        project.apply(&edit);
        let last = project.tracks.len() - 1;
        assert_eq!(project.tracks[last].hue, Some(hue));
    }
    // Six that nobody has yet, and then it begins again.
    for _ in 0..8 {
        project.apply(&Edit::AddTrack);
    }
    let last = project.tracks.len() - 1;
    assert_eq!(project.hue(last), HUES[1]);
}

/// Nothing that others do changes the color of a track that somebody has chosen, and a
/// track that is moved takes along what it looked like.
#[test]
fn a_track_keeps_its_color_when_others_come_and_go() {
    let mut project = with(&[None, None, None, None]);
    let looks = |project: &Project| -> Vec<_> {
        let tracks = project.tracks.iter().enumerate();
        tracks
            .map(|(at, track)| (track.id, project.hue(at)))
            .collect()
    };
    let before = looks(&project);
    project.apply(&Edit::RemoveTrack(1));
    assert_eq!(looks(&project), [before[0], before[2], before[3]]);
    project.apply(&Edit::Group(vec![0, 1]));
    assert_eq!(looks(&project)[1..], [before[0], before[2], before[3]]);
}

#[test]
fn a_color_that_is_none_is_left_out_and_said() {
    let project = with(&[Some(10)]);
    let mut text: Value = serde_json::from_str(&project.to_text()).unwrap();
    assert_eq!(text["tracks"][0]["hue"], 10);
    for bad in [json!("red"), json!(-3), json!(70_000)] {
        text["tracks"][0]["hue"] = bad;
        let Opened { project, mended } = Project::read(&text.to_string()).unwrap();
        assert_eq!((project.tracks[0].hue, mended.len()), (None, 1));
    }
    text["tracks"][0]["hue"] = json!(400);
    assert_eq!(Project::read(&text.to_string()).unwrap().project.hue(0), 40);
}
