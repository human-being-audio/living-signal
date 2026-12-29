//! Where tracks go: into the master, into each other, and a share of them
//! somewhere else.

use project::{
    Address, Chain, Device, Does, Edit, OpenError, Project, Send, Settings, Slot, Track, What,
};

/// Tracks that go into others, or into the master.
fn tracks(into: &[Option<u32>]) -> Project {
    let named = |(number, &into): (usize, &Option<u32>)| Track {
        name: format!("T{number}"),
        into,
        ..Track::default()
    };
    Project {
        tracks: into.iter().enumerate().map(named).collect(),
        ..Project::default()
    }
}

fn send(to: u32) -> Send {
    Send {
        to,
        ..Send::default()
    }
}

fn after(project: &Project, edit: &Edit) -> Project {
    let mut edited = project.clone();
    edited.apply(edit);
    let text = edited.to_text();
    assert_eq!(Project::from_text(&text).as_ref(), Ok(&edited), "{edit:?}");
    edited
}

fn into(project: &Project) -> Vec<Option<u32>> {
    project.tracks.iter().map(|track| track.into).collect()
}

/// The track and the place there of what the first control turns.
fn turned(project: &Project) -> Option<(usize, usize)> {
    project.device_at(project.controls[0].turns.part)
}

/// Whether each track, the master, and then each send can be heard.
fn heard(project: &Project) -> String {
    let gains = project.gains();
    let sounds = |gain: &[f32; 2]| if gain[0] > 0.0 { 'x' } else { '.' };
    gains.iter().map(sounds).collect()
}

fn solo(project: &Project, which: &[usize]) -> Project {
    let mut project = project.clone();
    for &track in which {
        project.apply(&Edit::Solo { track, on: true });
    }
    project
}

#[test]
fn a_file_says_where_a_track_goes_by_id() {
    let mut project = tracks(&[None, Some(0), Some(0)]);
    project.tracks[1].sends = vec![Send {
        volume: -6.5,
        before_volume: true,
        ..send(2)
    }];
    project.master.devices = vec![Device::new("drive", Settings::new())];
    let text = project.to_text();
    assert_eq!(Project::from_text(&text).unwrap(), project);
    let id = project.tracks[0].id.to_string();
    assert_eq!(text.matches(&id).count(), 3, "itself and the two in it");

    // Whoever reads it finds the same tracks wherever they are.
    let mut file: serde_json::Value = serde_json::from_str(&text).unwrap();
    file["tracks"].as_array_mut().unwrap().reverse();
    let turned = Project::from_text(&file.to_string()).unwrap();
    assert_eq!(into(&turned), [Some(2), Some(2), None]);
    assert_eq!(turned.tracks[1].sends[0].to, 0);
}

#[test]
fn a_way_round_in_a_circle_is_refused() {
    let refused = |project: &Project| {
        let read = Project::from_text(&project.to_text());
        let Err(OpenError::Broken(why)) = read else {
            panic!("it was accepted");
        };
        assert!(why.contains("circle") || why.contains("where T"), "{why}");
    };
    refused(&tracks(&[Some(0)]));
    refused(&tracks(&[Some(1), Some(2), Some(0)]));
    refused(&tracks(&[Some(7)]));
    let mut around = tracks(&[None, Some(0)]);
    around.tracks[0].sends = vec![send(1)];
    refused(&around);
    // The same by an edit changes nothing.
    let project = tracks(&[None, Some(0), Some(1), None]);
    for (track, to) in [(0, 0), (0, 1), (0, 2), (1, 2), (3, 9)] {
        let edit = Edit::Into {
            track,
            into: Some(to),
        };
        assert_eq!(after(&project, &edit), project, "{edit:?}");
        let edit = Edit::Send {
            track,
            to,
            volume: Some(0.0),
            before_volume: false,
        };
        assert_eq!(after(&project, &edit), project, "{edit:?}");
    }
}

#[test]
fn tracks_are_put_into_a_group_and_come_out_when_it_goes() {
    let mut project = tracks(&[None, None, None]);
    let drive = Device::new("drive", Settings::new());
    project.controls = vec![project::Control {
        turns: Address::new(drive.id, What::OVERSAMPLING),
        ..project::Control::default()
    }];
    project.master.devices = vec![drive];
    project.scenes = vec![project::Row {
        slots: vec![Slot::Empty, Slot::Stop],
        ..project::Row::default()
    }]
    .into();
    project.mappings = vec![project::Mapping {
        trigger: project::Trigger::Note { channel: 0, key: 1 },
        does: Does::Solo(1),
    }];
    let grouped = after(&project, &Edit::Group(vec![1, 2]));
    let names = |project: &Project| -> Vec<String> {
        project.tracks.iter().map(|on| on.name.clone()).collect()
    };
    assert_eq!(names(&grouped), ["T0", "Group 1", "T1", "T2"]);
    assert_eq!(into(&grouped), [None, None, Some(1), Some(1)]);
    assert_eq!(
        grouped.scenes[0].slots[..],
        [Slot::Empty, Slot::Empty, Slot::Stop]
    );
    assert_eq!(grouped.mappings[0].does, Does::Solo(2));
    assert_eq!(turned(&grouped), Some((4, 0)), "the master is still last");

    // A group in a group.
    let deeper = after(&grouped, &Edit::Group(vec![3]));
    assert_eq!(names(&deeper), ["T0", "Group 1", "T1", "Group 2", "T2"]);
    assert_eq!(into(&deeper), [None, None, Some(1), Some(1), Some(3)]);
    // Whatever was in a group goes where the group went.
    let without = after(&deeper, &Edit::RemoveTrack(3));
    assert_eq!(into(&without), [None, None, Some(1), Some(1)]);
    let without = after(&without, &Edit::RemoveTrack(1));
    assert_eq!(into(&without), [None; 3]);
    assert_eq!(names(&without), ["T0", "T1", "T2"]);
    assert_eq!(turned(&without), Some((3, 0)));
    assert_eq!(after(&project, &Edit::Group(vec![])), project);
    assert_eq!(after(&project, &Edit::Group(vec![9])), project);
}

#[test]
fn a_send_is_set_changed_and_taken_away() {
    let project = tracks(&[None, None]);
    let set = |volume, before_volume| Edit::Send {
        track: 0,
        to: 1,
        volume,
        before_volume,
    };
    let first = after(&project, &set(Some(-6.0), false));
    assert_eq!(
        first.tracks[0].sends[0].volume.to_bits(),
        (-6.0_f32).to_bits()
    );
    let changed = after(&first, &set(Some(99.0), true));
    assert_eq!(changed.tracks[0].sends.len(), 1);
    assert_eq!(
        changed.tracks[0].sends[0].volume.to_bits(),
        6.0_f32.to_bits()
    );
    assert!(changed.tracks[0].sends[0].before_volume);
    assert_eq!(after(&changed, &set(None, false)), project);
    // What was sent to a track that is gone goes nowhere.
    let gone = after(&changed, &Edit::RemoveTrack(1));
    assert_eq!(gone.tracks[0].sends, []);
}

#[test]
fn a_return_is_a_track_that_is_there_for_others() {
    let mut project = tracks(&[None, Some(0), None, None]);
    for playing in [1, 2, 3] {
        project.tracks[playing].devices = vec![Device::new("bass", Settings::new())];
    }
    assert_eq!(project.returns(), [0; 0], "a group is none");
    let project = after(&project, &Edit::AddReturn);
    assert_eq!(project.tracks[4].name, "Return 1");
    assert_eq!(project.tracks[4].devices, []);
    assert_eq!(project.returns(), [4]);
    // Any track that is given something is one, whatever else it does.
    let mut given = project.clone();
    given.tracks[2].sends = vec![send(3)];
    assert_eq!(given.returns(), [3, 4]);
    assert_eq!(given.send(2, 3), Some(send(3)));
    assert_eq!(given.send(2, 4), None);
}

#[test]
fn the_master_has_devices_like_any_track() {
    let project = tracks(&[None]);
    let add = |track| Edit::Chain {
        track,
        change: Chain::Add {
            at: 0,
            device: Device::new("drive", Settings::new()),
            control: Some("Oversampling".into()),
        },
    };
    let after_master = after(&project, &add(1));
    assert_eq!(after_master.master.devices[0].kind, "drive");
    assert_eq!(turned(&after_master), Some((1, 0)));
    // It stays with the master when a track comes.
    let more = after(&after_master, &Edit::AddTrack);
    assert_eq!(turned(&more), Some((2, 0)));
    let less = after(&more, &Edit::RemoveTrack(0));
    assert_eq!(turned(&less), Some((1, 0)));
    assert_eq!(less.master.devices.len(), 1);
    assert_eq!(after(&project, &add(2)), project, "there is no such track");
}

#[test]
fn a_mix_that_nobody_touched_changes_nothing() {
    let mut project = tracks(&[None, Some(0)]);
    project.tracks[1].sends = vec![send(0)];
    assert_eq!(project.gains(), [[1.0; 2]; 4]);
    project.tracks[1].mix.muted = true;
    assert_eq!(heard(&project), "x.x.");
}

#[test]
fn solo_leaves_everything_that_leads_there_and_comes_from_there() {
    // T0 is a group of T1 and T2, T3 is alone and T4 gets a share of T1 and T3.
    let mut project = tracks(&[None, Some(0), Some(0), None, None]);
    project.tracks[1].sends = vec![send(4)];
    project.tracks[3].sends = vec![send(4)];
    //                            01234M13, tracks, the master, and the two sends
    assert_eq!(heard(&project), "xxxxxxxx");
    // One in the group is heard through it, and through the return.
    assert_eq!(heard(&solo(&project, &[1])), "xx..xxx.");
    assert_eq!(heard(&solo(&project, &[2])), "x.x..x..");
    // A group is what is in it, with its share in the return.
    assert_eq!(heard(&solo(&project, &[0])), "xxx.xxx.");
    // A return alone is what is sent to it, and nothing else of those tracks.
    assert_eq!(heard(&solo(&project, &[4])), "....xxxx");
    assert_eq!(heard(&solo(&project, &[3])), "...xxx.x");
    // Mute wins.
    let mut muted = solo(&project, &[1]);
    muted.tracks[1].mix.muted = true;
    assert_eq!(heard(&muted), "x...xx..");
}

#[test]
fn a_share_is_taken_after_the_volume_or_before_it() {
    let mut project = tracks(&[None, None]);
    project.tracks[0].mix.volume = -6.0;
    project.tracks[0].mix.pan = 1.0;
    let half = libm::powf(10.0, -0.3);
    for (before_volume, expected) in [(false, [0.0, half * half]), (true, [half; 2])] {
        project.tracks[0].sends = vec![Send {
            volume: -6.0,
            before_volume,
            ..send(1)
        }];
        let sent = project.gains()[3];
        for (is, expected) in sent.iter().zip(expected) {
            assert!((is - expected).abs() < 1e-6, "{sent:?}");
        }
    }
}

/// Which tracks lead to which is worked out here from one step after another.
#[test]
fn whom_a_track_reaches_is_the_same_all_at_once_and_one_by_one() {
    let mut state = 9_u64;
    let mut dice = |sides: u64| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) % sides
    };
    for _ in 0..200 {
        let count = usize::try_from(dice(9) + 1).unwrap();
        let mut project = Project {
            tracks: (0..count).map(|_| Track::default()).collect(),
            ..Project::default()
        };
        let mut leads = vec![vec![false; count]; count];
        for from in 0..count {
            leads[from][from] = true;
            // Only backwards, so that nothing goes round in a circle.
            for to in 0..from {
                match dice(6) {
                    0 => project.tracks[from].into = Some(u32::try_from(to).unwrap()),
                    1 => project.tracks[from].sends.push(Send {
                        to: u32::try_from(to).unwrap(),
                        ..Send::default()
                    }),
                    _ => {}
                }
            }
            let track = &project.tracks[from];
            let ways = track
                .into
                .into_iter()
                .chain(track.sends.iter().map(|send| send.to));
            for to in ways.collect::<Vec<_>>() {
                for further in 0..count {
                    leads[from][further] |= leads[to as usize][further];
                }
            }
        }
        for (from, leads) in leads.iter().enumerate() {
            assert_eq!(
                project.reached_from(from),
                *leads,
                "from {from} of {project:?}"
            );
            let one_by_one: Vec<_> = (0..count).map(|to| project.reaches(from, to)).collect();
            assert_eq!(one_by_one, *leads);
        }
        for to in 0..count {
            let sources: Vec<_> = leads.iter().map(|row| row[to]).collect();
            assert_eq!(project.feeding(to), sources);
        }
        let given = |to: &usize| {
            let mut sends = project.tracks.iter().flat_map(|track| &track.sends);
            sends.any(|send| send.to as usize == *to)
        };
        let group = |to: &usize| {
            project
                .tracks
                .iter()
                .any(|track| track.into == u32::try_from(*to).ok())
        };
        // None of them has anything of its own to play.
        let returns = (0..count).filter(|to| given(to) || !group(to));
        assert_eq!(project.returns(), returns.collect::<Vec<_>>());
    }
    assert_eq!(Project::default().reached_from(3), [false; 0]);
}

fn listening(by: u32) -> Device {
    Device::new("ducker", [("by".into(), by.into())].into_iter().collect())
}

fn strict_circle(song: &Project) {
    let read = Project::from_text(&song.to_text());
    assert!(
        matches!(read,Err(OpenError::Broken(why)) if why.contains("circle")),
        "strict reading must notice the key"
    );
}

#[test]
fn one_or_two_duckers_are_checked_before_open_and_each_change() {
    // All combinations, including listening to oneself and one valid key
    // beside another that would close a circle.
    for count in 1..=2 {
        for first in 0..=count {
            for second in 0..=if count == 2 { 2 } else { 0 } {
                let mut song = tracks(&vec![None; count]);
                let mut expected = vec![None; count];
                let mut lost = 0;
                for (at, from) in [first, second].into_iter().take(count).enumerate() {
                    let device = if from < count {
                        let by = u32::try_from(from).unwrap();
                        if from == at || (at == 1 && from == 0 && first == 1) {
                            lost += 1;
                        } else {
                            expected[at] = Some(by);
                        }
                        listening(by)
                    } else {
                        Device::new("ducker", Settings::new())
                    };
                    song.tracks[at].devices.push(device);
                }
                if lost == 0 {
                    assert_eq!(Project::from_text(&song.to_text()), Ok(song.clone()));
                } else {
                    strict_circle(&song);
                }
                let opened = Project::read(&song.to_text()).unwrap();
                assert_eq!(opened.mended.len(), lost);
                let actual = |p: &Project| {
                    p.tracks
                        .iter()
                        .map(|t| t.devices[0].listens_to())
                        .collect::<Vec<_>>()
                };
                assert_eq!(actual(&opened.project), expected);
                let repaired = Project::from_text(&opened.project.to_text()).unwrap();
                assert_eq!(actual(&repaired), expected);
            }
        }
    }
}

#[test]
fn no_edit_can_put_a_ducker_back_through_a_group_and_a_send() {
    let mut song = tracks(&[Some(1), None, None]);
    song.tracks[1].sends.push(send(2));
    song.tracks[0]
        .devices
        .push(Device::new("ducker", Settings::new()));
    let id = song.tracks[0].devices[0].id;
    let change = |change| Edit::Chain { track: 0, change };
    let original = song.clone();
    for edit in [
        Edit::set(id, "by", 2),
        change(Chain::Add {
            at: 0,
            device: listening(2),
            control: None,
        }),
        change(Chain::Replace {
            at: 0,
            device: listening(2),
        }),
    ] {
        assert!(song.try_apply(&edit).is_err(), "{edit:?}");
        assert_eq!(song, original);
    }
    song.tracks[0].devices[0] = listening(2);
    strict_circle(&song);
    let opened = Project::read(&song.to_text()).unwrap();
    assert_eq!(opened.project.tracks[0].devices[0].listens_to(), None);
    assert_eq!(opened.project.tracks[0].into, Some(1));
    assert_eq!(opened.project.tracks[1].sends, song.tracks[1].sends);
    assert_eq!(opened.mended.len(), 1);
    assert!(opened.mended[0].contains("T0"));
}

#[test]
fn a_repaired_ducker_keeps_unknown_fields_and_stays_disconnected_when_the_circle_goes() {
    let mut song = tracks(&[None, None, None]);
    song.tracks[0].devices.push(listening(1));
    song.tracks[1].devices.push(listening(0));
    song.master.devices.push(listening(0));
    let mut text: serde_json::Value = serde_json::from_str(&song.to_text()).unwrap();
    let key = serde_json::json!({"into":"key","part":song.tracks[0].id,"future":["still here",7]});
    let other = serde_json::json!({"into":"key","part":song.tracks[2].id});
    text["tracks"][1]["devices"][0]["inputs"] = serde_json::json!([key, other]);
    let o = Project::read(&text.to_string()).unwrap();
    assert_eq!(o.mended.len(), 1);
    let mut repaired = o.project;
    assert_eq!(repaired.tracks[0].devices[0].listens_to(), Some(1));
    assert_eq!(repaired.tracks[1].devices[0].listens_to(), None);
    assert_eq!(repaired.master.devices[0].listens_to(), Some(0));
    repaired.apply(&Edit::Chain {
        track: 0,
        change: Chain::Remove(0),
    });
    let raw: serde_json::Value = serde_json::from_str(&repaired.to_text()).unwrap();
    let mut kept = key;
    kept["port"] = serde_json::Value::Null;
    assert_eq!(
        raw["tracks"][1]["devices"][0]["inputs"],
        serde_json::json!([kept, other])
    );
    let mut again = Project::from_text(&raw.to_string()).unwrap();
    assert_eq!(again.tracks[1].devices[0].listens_to(), None);
    let id = again.tracks[1].devices[0].id;
    again.try_apply(&Edit::set(id, "by", 0)).unwrap();
    let fresh = Project::from_text(&again.to_text()).unwrap();
    assert_eq!(fresh.tracks[1].devices[0].listens_to(), Some(0));
}

/// Every pair in topological order can carry an output, a send,
/// both or neither. Try all three keys and no key on every track.
/// A shortest circle here has length at most three.
fn closes(edges: &[[bool; 3]; 3]) -> bool {
    (0..3).any(|a| {
        (0..3).any(|b| {
            (0..3)
                .any(|c| edges[a][a] || edges[a][b] && (edges[b][a] || edges[b][c] && edges[c][a]))
        })
    })
}

fn ordered(code: usize) -> Option<(Project, [[bool; 3]; 3])> {
    let mut song = tracks(&[None; 3]);
    let mut paths = [[false; 3]; 3];
    for (index, (i, j)) in [(0, 1), (0, 2), (1, 2)].into_iter().enumerate() {
        let route = (code >> (2 * index)) & 3;
        let to = u32::try_from(j).ok()?;
        let track = &mut song.tracks[i];
        if route & 1 != 0 && track.into.replace(to).is_some() {
            return None;
        }
        if route & 2 != 0 {
            track.sends.push(send(to));
        }
        paths[i][j] = route != 0;
    }
    for track in song.tracks.iter_mut() {
        track.devices.push(Device::new("ducker", Settings::new()));
    }
    Some((song, paths))
}

#[test]
fn three_tracks_with_groups_sends_and_keys_agree_in_a_file_and_by_edits() {
    let mut checked = 0;
    for (base, paths) in (0..64).filter_map(ordered) {
        for keys in 0..64_usize {
            let mut full = base.clone();
            let mut made = base.clone();
            let mut edges = paths;
            let mut rejected = 0;
            let mut heard = [None; 3];
            for (to, key) in heard.iter_mut().enumerate() {
                let from = (keys >> (2 * to)) & 3;
                if from == 3 {
                    continue;
                }
                let number = u32::try_from(from).unwrap();
                full.tracks[to].devices[0] = listening(number);
                let mut with = edges;
                with[from][to] = true;
                let writes = Edit::set(made.tracks[to].devices[0].id, "by", number);
                if closes(&with) {
                    rejected += 1;
                    assert!(made.try_apply(&writes).is_err());
                } else {
                    made.try_apply(&writes).unwrap();
                    edges = with;
                    *key = Some(number);
                }
            }
            let file = full.to_text();
            assert_eq!(Project::from_text(&file).is_ok(), rejected == 0);
            let open = Project::read(&file).unwrap();
            assert_eq!(open.mended.len(), rejected);
            for p in [&made, &open.project] {
                for (i, key) in heard.iter().enumerate() {
                    assert_eq!(p.tracks[i].devices[0].listens_to(), *key);
                    assert_eq!(p.tracks[i].into, base.tracks[i].into);
                    assert_eq!(p.tracks[i].sends, base.tracks[i].sends);
                }
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 3072);
}

#[test]
fn repairing_other_damage_cannot_give_a_key_priority_over_a_group() {
    let mut song = tracks(&[Some(1), Some(0), None]);
    song.tracks[0].devices.push(listening(1));
    song.tracks[2].devices.push(listening(0));
    let opened = Project::read(&song.to_text()).unwrap();
    assert_eq!(opened.mended.len(), 2);
    assert_eq!(into(&opened.project), [Some(1), None, None]);
    assert_eq!(opened.project.tracks[0].devices[0].listens_to(), None);
    assert_eq!(opened.project.tracks[2].devices[0].listens_to(), Some(0));
    assert_eq!(
        Project::from_text(&opened.project.to_text()),
        Ok(opened.project)
    );
}

/// For every forest of four tracks, remove each one. Follow the old path
/// by identity until the first surviving destination or the mix.
#[test]
fn removing_a_track_skips_only_that_track_on_each_group_path() {
    let mut checked = 0;
    for mut code in 0..625_u32 {
        let groups: [Option<u32>; 4] = std::array::from_fn(|_| {
            let parent = code % 5;
            code /= 5;
            (parent < 4).then_some(parent)
        });
        // A chain of four edges must end at the mix, or there is a cycle.
        let acyclic = groups.into_iter().all(|mut next| {
            for _ in 1..4 {
                next = next.and_then(|i| groups[i as usize]);
            }
            next.is_none()
        });
        if !acyclic {
            continue;
        }
        let before = tracks(&groups);
        for gone in 0..4 {
            let deleted = before.tracks[gone].id;
            let remaining = after(&before, &Edit::RemoveTrack(gone));
            for track in &remaining.tracks {
                let original = before.tracks.iter().find(|t| t.id == track.id).unwrap();
                let mut path = original.into;
                let parent = std::iter::from_fn(|| {
                    let on = &before.tracks[path? as usize];
                    path = on.into;
                    Some(on.id)
                })
                .find(|&id| id != deleted);
                let target = track.into.map(|at| remaining.tracks[at as usize].id);
                assert_eq!(target, parent, "{groups:?} without {gone}");
            }
            checked += 1;
        }
    }
    // Five named vertices including the mix, with any one track deleted.
    assert_eq!(checked, 125 * 4);
}

#[test]
fn deleting_an_earlier_track_keeps_the_group_send_and_key_by_identity() {
    let mut song = tracks(&[None, None, Some(3), None, None]);
    song.tracks[2].sends = vec![
        send(0),
        Send {
            volume: -6.5,
            before_volume: true,
            ..send(4)
        },
    ];
    song.tracks[2].devices.push(listening(1));
    song.tracks[3].devices.push(listening(0));
    song.master.devices.push(listening(2));
    let keep = song.tracks[2].sends[1];
    let left = after(&song, &Edit::RemoveTrack(0));
    assert_eq!(into(&left), [None, Some(2), None, None]);
    assert_eq!(left.tracks[1].sends, [Send { to: 3, ..keep }]);
    assert_eq!(left.tracks[1].devices[0].listens_to(), Some(0));
    assert_eq!(left.tracks[2].devices[0].listens_to(), None);
    assert_eq!(left.master.devices[0].listens_to(), Some(1));
}
