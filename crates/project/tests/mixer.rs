//! A mixer lane follows the part, not where it was in a list.

use project::{Address, Edit, Id, Project, Send, Step, Track};
use timing::Quarters;

fn routed() -> Project {
    let mut track = Track::default();
    track.mix.volume = -2.0;
    track.mix.pan = -0.5;
    for volume in [-6.0, -18.0] {
        track.sends.push(Send {
            to: 1,
            volume,
            ..Send::default()
        });
    }
    let mut song = Project {
        tracks: vec![track, Track::default()].into(),
        ..Project::default()
    };
    song.master.mix.muted = true;
    song
}

fn write(song: &mut Project, part: Id, key: &str, value: f64) {
    song.apply(&Edit::Automate {
        at: Address::new(part, key),
        name: key.to_owned(),
        value,
        line: false,
    });
}

#[test]
fn lanes_on_the_mixer_keep_their_own_bases_and_destinations() {
    let mut song = routed();
    let (track, master) = (song.tracks[0].id, song.master.id);
    let first = song.tracks[0].sends[0].id;
    let second = song.tracks[0].sends[1].id;
    let controls = [
        (track, "volume", -2.0),
        (track, "pan", -0.5),
        (master, "muted", 1.0),
        (first, "volume", -6.0),
        (second, "volume", -18.0),
        (master, "pan", 0.0),
        (master, "volume", 0.0),
        (track, "muted", 0.0),
    ];
    for (id, key, _) in controls {
        write(&mut song, id, key, 0.25);
    }
    write(&mut song, track, "soloed", 1.0);
    write(&mut song, track, "pan", 1.0);
    write(&mut song, first, "pan", -0.25);
    assert_eq!(song.controls.len(), 8);
    for lane in &mut song.controls {
        assert_eq!(lane.base, None);
        lane.steps = vec![Step::new(Quarters::whole(1), 0.25)];
    }
    song.tracks[0].sends.swap(0, 1);
    let text = song.to_text();
    assert!(text.contains("mixer-lanes"));
    let opened = Project::read(&text).unwrap();
    assert!(opened.mended.is_empty(), "{:?}", opened.mended);
    let song = opened.project;
    let playing = song.song(48_000).unwrap();
    for (i, (part, key, base)) in controls.into_iter().enumerate() {
        let lane = &song.controls[i];
        assert_eq!(lane.turns, Address::new(part, key));
        assert_eq!(song.control_at(lane, Quarters::ZERO), Some(base));
        assert_eq!(playing.value_at(i, Quarters::ZERO), Some(base));
        assert_eq!(playing.value_at(i, Quarters::whole(1)), Some(0.25));
    }
}

#[test]
fn taking_out_a_return_forgets_its_lane_and_the_shares_it_took() {
    let mut song = routed();
    let (track, bus) = (song.tracks[0].id, song.tracks[1].id);
    let share = song.tracks[0].sends[1].id;
    write(&mut song, bus, "pan", -1.0);
    write(&mut song, share, "volume", -6.0);
    write(&mut song, track, "volume", -4.0);
    assert_eq!(song.controls.len(), 3);
    let mut without = song.clone();
    without.apply(&Edit::Send {
        track: 0,
        to: 1,
        volume: None,
        before_volume: false,
    });
    assert_eq!(without.controls.len(), 2);
    song.apply(&Edit::RemoveTrack(1));
    assert_eq!(song.controls.len(), 1);
    assert_eq!(song.controls[0].turns.part, track);
    let reopened = Project::read(&song.to_text()).unwrap();
    assert_eq!(reopened.mended, [] as [String; 0]);
}

#[test]
fn the_spare_copy_of_a_take_also_keeps_new_faders() {
    let mut before = routed();
    let mut now = before.clone();
    let track = now.tracks[0].id;
    let master = now.master.id;
    let added = Send {
        to: 1,
        volume: -3.0,
        ..Send::default()
    };
    now.tracks[0].sends.push(added);
    write(&mut now, added.id, "volume", -4.0);
    write(&mut now, track, "pan", 0.3);
    write(&mut now, master, "muted", 0.0);
    before.include_destinations(&now);
    before.include_destinations(&now);
    assert!(before.keeps_destinations(&now));
    assert_eq!(before.tracks[0].sends.len(), 3);
    assert_eq!(before.tracks[0].sends[2].id, added.id);
    assert_eq!(before.controls, now.controls);
    let opened = Project::read(&before.to_text()).unwrap();
    assert_eq!(opened.mended, [] as [String; 0]);
    assert_eq!(opened.project.controls, now.controls);
}

#[test]
fn duplicate_knobs_keep_their_own_fields_and_never_take_over() {
    use project::{Does, Mapping, Trigger};
    use serde_json::{Value, json};

    let mut song = routed();
    let trigger = Trigger::Control {
        channel: 0,
        number: 20,
    };
    song.learn(Mapping {
        trigger,
        does: Does::Pan(None),
    });
    let mut file: Value = serde_json::from_str(&song.to_text()).unwrap();
    let mut first = file["mappings"][0].clone();
    first["sensitivity"] = json!(1);
    first["does"]["turn"]["future"] = json!("one");
    let mut second = first.clone();
    second["sensitivity"] = json!(2);
    second["does"]["turn"]["future"] = json!("two");
    second["does"]["turn"]["what"] = json!("volume");
    file["mappings"] = json!([first, second]);
    let opened = Project::read(&file.to_string()).unwrap();
    let saved: Value = serde_json::from_str(&opened.project.to_text()).unwrap();
    assert_eq!(saved["mappings"][0], first);
    assert_eq!(saved["mappings"][1]["duplicate"], second);
    assert_eq!(opened.project.mappings, song.mappings);
    assert_eq!(
        opened.mended,
        ["a second mapping for the same pad or knob, which is kept"]
    );
    let mut reopened = Project::from_text(&saved.to_string()).unwrap();
    reopened.mappings.clear();
    let again = Project::from_text(&reopened.to_text()).unwrap();
    assert_eq!(again.mappings.len(), 0);
    let kept: Value = serde_json::from_str(&again.to_text()).unwrap();
    assert_eq!(kept["mappings"][0]["duplicate"], second);
}
