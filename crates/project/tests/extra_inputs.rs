//! A ducker only listens to the input that is its key. Keep the rest for whoever wrote them.

use project::{Address, Chain, Device, Edit, Project, Settings};
use serde_json::{Value, json};

const FIRST: &str = "0000000000000011";
const SECOND: &str = "0000000000000022";
const THIRD: &str = "0000000000000033";

fn inputs() -> Value {
    let large: Value = serde_json::from_str("184467440737095516160").expect("a large number");
    json!([
        {"into":"key", "part":FIRST, "tap":"A"},
        {"part":SECOND, "tap":"B", "shape":{"curve":[null,large]}},
        {"part":THIRD, "tap":"C"},
        {"part":SECOND, "tap":"D"}
    ])
}

fn file() -> Value {
    json!({"format":"song","version":4,
        "tracks":[{"id": FIRST},{"id":SECOND},{"id":THIRD},
                  {"id":"0000000000000044","devices":[
                    {"id":"0000000000000055","kind":"ducker","inputs":inputs()}]}]})
}

fn written(p: &Project) -> Value {
    let saved: Value = serde_json::from_str(&p.to_text()).expect("a written song");
    saved["tracks"]
        .as_array()
        .expect("the tracks")
        .last()
        .expect("a ducker")["devices"][0]["inputs"]
        .clone()
}

/// What the input says decides, and not its place. Of two keys it is the first.
#[test]
fn the_key_can_be_anywhere_and_none_is_none() {
    let key = |part: &str, tap: &str| json!({"into":"key", "part":part, "tap":tap});
    let other = json!({"part":SECOND, "tap":"B"});
    let left = json!({"into":"left", "part":SECOND, "tap":"E"});
    for (inputs, heard) in [
        (json!([other, key(THIRD, "C")]), Some(2)),
        (
            json!([left, other, key(FIRST, "A"), key(THIRD, "C")]),
            Some(0),
        ),
        (json!([other, left]), None),
        (json!([]), None),
    ] {
        let mut song = file();
        song["tracks"][3]["devices"][0]["inputs"] = inputs.clone();
        let opened = Project::read(&song.to_string()).unwrap();
        assert_eq!(opened.mended, [""; 0]);
        let p = opened.project;
        assert_eq!(p.tracks[3].devices[0].listens_to(), heard, "{inputs}");
        let again = Project::from_text(&p.to_text()).unwrap();
        assert_eq!(again, p);
        assert_eq!(again.tracks[3].devices[0].listens_to(), heard, "{inputs}");
        let now = written(&p);
        let mut now = now.as_array().cloned().unwrap_or_default();
        for input in inputs.as_array().unwrap() {
            let place = now.iter().position(|now| now == input);
            now.remove(place.unwrap_or_else(|| panic!("{input} is lost")));
        }
        assert!(now.is_empty(), "{now:?}");
    }
}

#[test]
fn only_the_key_plays_and_every_other_input_keeps_its_address() {
    let mut input = file();
    input["tracks"].as_array_mut().unwrap().swap(0, 1);
    let mut p = Project::from_text(&input.to_string()).unwrap();
    assert_eq!(p.tracks[3].devices[0].listens_to(), Some(1));
    assert_eq!(written(&p), inputs());
    // Grouping inserts a track before the sound we listen to.
    p.apply(&Edit::Group(vec![0, 1]));
    assert_eq!(p.tracks[4].devices[0].listens_to(), Some(2));
    let again = Project::from_text(&p.to_text()).unwrap();
    assert_eq!(again.tracks[4].devices[0].listens_to(), Some(2));
    assert_eq!(written(&again), inputs());
}

#[test]
fn no_extra_input_takes_over_when_the_first_one_is_removed() {
    let mut p = Project::from_text(&file().to_string()).unwrap();
    p.apply(&Edit::RemoveTrack(0));
    let mut others = inputs();
    others.as_array_mut().unwrap().remove(0);
    assert_eq!(written(&p), others);
    let again = Project::from_text(&p.to_text()).unwrap();
    assert_eq!(again.tracks[2].devices[0].listens_to(), None);
}

#[test]
fn deleting_a_secondary_source_leaves_the_other_inputs_in_place() {
    let mut p = Project::from_text(&file().to_string()).unwrap();
    p.apply(&Edit::RemoveTrack(1));
    let again = Project::from_text(&p.to_text()).unwrap();
    assert_eq!(again.tracks[2].devices[0].listens_to(), Some(0));
    assert_eq!(
        written(&again),
        json!([{"into":"key","part":FIRST,"tap":"A"},{"part":THIRD,"tap":"C"}])
    );
}

#[test]
fn a_replacement_device_cannot_inherit_another_devices_inputs() {
    let mut p = Project::from_text(&file().to_string()).unwrap();
    let mut settings = Settings::new();
    settings.insert("by".into(), json!(2));
    let device = Device::new("ducker", settings);
    p.apply(&Edit::Chain {
        track: 3,
        change: Chain::Replace { at: 0, device },
    });
    let again = Project::from_text(&p.to_text()).unwrap();
    assert_eq!(again.tracks[3].devices[0].listens_to(), Some(2));
    assert_eq!(written(&again), json!([{"into":"key","part":THIRD}]));
}

/// The first input points to nothing, or can't even be read. Nothing takes its place, and
/// all of them are still there afterwards.
#[test]
fn a_lost_first_input_is_said_and_kept_without_promoting_a_later_one() {
    for lost in [json!("00000000000000fe"), json!(false), Value::Null] {
        let mut input = file();
        input["tracks"][3]["devices"][0]["inputs"][0]["part"] = lost;
        let opened = Project::read(&input.to_string()).unwrap();
        let said = ["what the ducker on track 4 listens to, which is kept"];
        assert_eq!(opened.mended, said);
        let mut p = opened.project;
        assert_eq!(p.tracks[3].devices[0].listens_to(), None);
        let kept = input["tracks"][3]["devices"][0]["inputs"].clone();
        assert_eq!(written(&p), kept);
        assert_eq!(Project::from_text(&p.to_text()).as_ref(), Ok(&p));
        // The good ones go with their tracks, and the lost one stays where it was.
        p.apply(&Edit::RemoveTrack(1));
        assert_eq!(written(&p), json!([kept[0], kept[2]]));
        // Somebody who chooses what it listens to has dealt with the lost one.
        let at = Address::new(p.tracks[2].devices[0].id, "by");
        for (value, now) in [(Some(json!(0)), true), (None, false)] {
            let at = at.clone();
            p.apply(&Edit::Set { at, value });
            let mut expected = vec![kept[2].clone()];
            if now {
                expected.insert(0, json!({"into":"key","part":FIRST}));
            }
            assert_eq!(written(&p), json!(expected));
        }
    }
}

#[test]
fn retargeting_the_same_device_changes_only_the_active_input() {
    let mut p = Project::from_text(&file().to_string()).unwrap();
    let at = Address::new(p.tracks[3].devices[0].id, "by");
    let by = |value| Edit::Set {
        at: at.clone(),
        value,
    };
    p.apply(&by(Some(json!(2))));
    let mut expected = inputs();
    expected[0]["part"] = THIRD.into();
    assert_eq!(written(&p), expected);
    p.apply(&by(None));
    expected.as_array_mut().unwrap().remove(0);
    assert_eq!(written(&p), expected);
}

#[test]
fn a_later_input_that_cannot_be_read_is_said_and_kept_in_its_place() {
    let mut input = file();
    input["tracks"][3]["devices"][0]["inputs"][2]["part"] = false.into();
    let opened = Project::read(&input.to_string()).unwrap();
    let said = ["an input of the ducker on track 4 that can't be read, which is kept"];
    assert_eq!(opened.mended, said);
    assert_eq!(opened.project.tracks[3].devices[0].listens_to(), Some(0));
    let stored: Value = serde_json::from_str(&opened.project.to_text()).unwrap();
    let device = &stored["tracks"][3]["devices"][0];
    assert_eq!(device["id"], "0000000000000055");
    assert_eq!(device["inputs"], input["tracks"][3]["devices"][0]["inputs"]);
}

#[test]
fn a_part_we_cannot_route_still_belongs_to_the_other_input() {
    // A future reader may know a source other than the end of a track.
    let mut input = file();
    input["tracks"][3]["devices"][0]["inputs"][1]["part"] = "00000000000000fe".into();
    let p = Project::from_text(&input.to_string()).unwrap();
    assert_eq!(p.tracks[3].devices[0].listens_to(), Some(0));
    assert_eq!(written(&p), input["tracks"][3]["devices"][0]["inputs"]);
}

#[test]
fn an_unreadable_port_is_preserved_without_promoting_the_next_key() {
    for port in [json!(3), json!("other"), Value::Null, json!({"left": 2})] {
        let mut input = file();
        let keys = json!([
            {"part":FIRST,"into":"key","port":port},
            {"part":SECOND,"into":"key"}
        ]);
        input["tracks"][3]["devices"][0]["inputs"] = keys.clone();
        let opened = Project::read(&input.to_string()).unwrap();
        assert_eq!(
            opened.mended,
            ["what the ducker on track 4 listens to, which is kept"]
        );
        let mut p = opened.project;
        assert_eq!(p.tracks[3].devices[0].listens_to(), None);
        assert_eq!(written(&p), keys);
        let mut deleted = p.clone();
        deleted.apply(&Edit::RemoveTrack(0));
        assert_eq!(written(&deleted), Value::Null);
        assert_eq!(Project::from_text(&p.to_text()).as_ref(), Ok(&p));
        let at = Address::new(p.tracks[3].devices[0].id, "by");
        p.apply(&Edit::Set {
            at,
            value: Some(json!(2)),
        });
        assert_eq!(written(&p), json!([{"into":"key", "part":THIRD}, keys[1]]));
    }
}
