//! Two versions of a song that somebody has merged without asking us.

use std::collections::{BTreeMap, BTreeSet};

use project::{Chain, Clip, Device, Edit, Opened, Project, Settings, What};
use serde_json::{Map, Value};
use timing::Quarters;

use crate::{Dice, EVERYTHING, read};

/// Take what either of two people has changed, as any program that merges text by its
/// structure would. Parts are the same if they have the same id.
fn merge(base: &Value, one: &Value, other: &Value) -> Value {
    if one == base {
        return other.clone();
    }
    if other == base || one == other {
        return one.clone();
    }
    match (base, one, other) {
        (Value::Object(base), Value::Object(one), Value::Object(other)) => {
            let mut all = Map::new();
            let names: BTreeSet<_> = one.keys().chain(other.keys()).collect();
            for name in names {
                match (base.get(name), one.get(name), other.get(name)) {
                    (was, Some(one), Some(other)) => {
                        let was = was.unwrap_or(&Value::Null);
                        all.insert(name.clone(), merge(was, one, other));
                    }
                    (None, one, other) => {
                        all.extend(one.or(other).map(|new| (name.clone(), new.clone())));
                    }
                    // Somebody has deleted it.
                    (Some(_), ..) => {}
                }
            }
            Value::Object(all)
        }
        (_, Value::Array(ones), Value::Array(others)) => {
            let id = |part: &Value| part.get("id").and_then(Value::as_str).map(str::to_owned);
            let known = |list: &Value| -> BTreeMap<String, Value> {
                let list = list.as_array().into_iter().flatten();
                list.filter_map(|part| Some((id(part)?, part.clone())))
                    .collect()
            };
            if ones.iter().chain(others).any(|part| id(part).is_none()) {
                return one.clone();
            }
            let (base, by_one, by_other) = (known(base), known(one), known(other));
            let mut all = vec![];
            for part in ones {
                let id = id(part).expect("all of them have one");
                match (base.get(&id), by_other.get(&id)) {
                    (Some(_), None) => {}
                    (was, Some(other)) => all.push(merge(was.unwrap_or(&Value::Null), part, other)),
                    (None, None) => all.push(part.clone()),
                }
            }
            let new = |part: &&Value| {
                let id = id(part).expect("all of them have one");
                !by_one.contains_key(&id) && !base.contains_key(&id)
            };
            all.extend(others.iter().filter(new).cloned());
            Value::Array(all)
        }
        _ => one.clone(),
    }
}

fn change(song: &mut Project, dice: &mut Dice) {
    let (tracks, clips) = (song.tracks.len(), song.clips.len());
    let track = dice.below(tracks);
    let edit = match dice.below(10) {
        0 => Edit::AddTrack,
        1 if tracks > 0 => Edit::RemoveTrack(track),
        2 => Edit::AddReturn,
        3 if tracks > 1 => Edit::Group(vec![track]),
        4 if tracks > 1 => Edit::Send {
            track,
            to: dice.below(tracks),
            volume: Some(-3.0),
            before_volume: false,
        },
        5 if tracks > 0 => Edit::Chain {
            track,
            change: Chain::Add {
                at: 9,
                device: Device::new("drive", Settings::new()),
                control: Some("Oversampling".into()),
            },
        },
        6 if tracks > 0 && !song.tracks[track].devices.is_empty() => Edit::Chain {
            track,
            change: Chain::Remove(0),
        },
        7 if tracks > 0 && clips > 0 => {
            let at = Quarters::whole(u32::try_from(dice.below(40)).expect("a few"));
            Edit::NewClipAt { track, at }
        }
        8 if !song.scenes.is_empty() => Edit::RemoveScene(dice.below(song.scenes.len())),
        _ if tracks > 0 => Edit::set(song.tracks[track].id, What::VOLUME, -9.0),
        _ => Edit::AddScene,
    };
    song.apply(&edit);
}

/// Two people work on copies of a song, and somebody merges them without asking us.
/// Whatever comes out opens, and has what each of them has made.
#[test]
fn two_versions_of_a_song_can_be_merged() {
    let base = Project::from_text(EVERYTHING).unwrap();
    let value = |song: &Project| -> Value { serde_json::from_str(&song.to_text()).unwrap() };
    let mut mended_ones = 0;
    for seed in 1..=400 {
        let mut dice = Dice(seed);
        let [mut one, mut other] = [base.clone(), base.clone()];
        for song in [&mut one, &mut other] {
            for _ in 0..=dice.below(5) {
                change(song, &mut dice);
            }
        }
        let merged = merge(&value(&base), &value(&one), &value(&other));
        let opened = Project::read(&merged.to_string());
        let Opened { project, mended } = opened.unwrap_or_else(|why| panic!("seed {seed}: {why}"));
        mended_ones += usize::from(!mended.is_empty());
        let ids = |song: &Project| -> BTreeSet<_> { song.tracks.iter().map(|on| on.id).collect() };
        let (was, is) = (ids(&base), ids(&project));
        for new in ids(&one).union(&ids(&other)).filter(|id| !was.contains(id)) {
            assert!(is.contains(new), "seed {seed}: a new track is missing");
        }
        assert_eq!(Project::from_text(&project.to_text()).unwrap(), project);
    }
    assert!(
        mended_ones > 10,
        "{mended_ones} had something that didn't fit"
    );

    // What doesn't get in each other's way is all there.
    let [mut one, mut other] = [base.clone(), base.clone()];
    let voice = base
        .tracks
        .iter()
        .position(|on| on.name == "Voice")
        .unwrap();
    one.tracks[voice].name = "Sub".into();
    one.tracks[voice].placements[0].length = Quarters::whole(3);
    other.tracks[voice].mix.pan = 0.5;
    other.tracks[voice].placements[0].offset = Quarters::whole(1);
    other.clips.push(Clip {
        name: "New".into(),
        ..base.clips[0].clone()
    });
    let merged = merge(&value(&base), &value(&one), &value(&other));
    let Opened { project, mended } = read(&merged);
    let on = &project.tracks[voice];
    let placed = on.placements[0];
    assert_eq!((on.name.as_str(), on.mix.pan), ("Sub", 0.5));
    assert_eq!(
        (placed.length, placed.offset),
        (Quarters::whole(3), Quarters::whole(1))
    );
    assert_eq!(project.clips.len(), base.clips.len() + 1);
    assert_eq!(mended, [""; 0]);
}
