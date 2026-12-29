//! Groups, returns and the master, heard. Every expectation is a plain sum of
//! what single tracks sound like alone, so it owes nothing to the graph.

use engine::Frame;
use headless::{Player, Session, Setup, Which, build, export};
use project::{Clip, Device, Note, Placement, Project, Send, Settings, Strip, Track};
use serde_json::{Value, json};
use timing::Quarters;

const RATE: u32 = 48_000;
const FRAMES: usize = 96_000;

fn device(kind: &str, settings: &Value) -> Device {
    let settings = settings.as_object().cloned();
    Device::new(kind, settings.unwrap_or_else(Settings::new))
}

fn late(frames: u32) -> Device {
    device("lookahead", &json!({ "frames": frames }))
}

/// A track that plays a clip of its own on the first and third beat.
fn playing(clip: u32, kind: &str, others: Vec<Device>) -> Track {
    let mut devices = vec![device(kind, &json!({}))];
    devices.extend(others);
    Track {
        devices,
        placements: vec![Placement {
            clip,
            at: Quarters::ZERO,
            length: Quarters::whole(64),
            offset: Quarters::ZERO,
            ..Placement::default()
        }],
        ..Track::default()
    }
}

fn song(tracks: Vec<Track>) -> Project {
    let clip = |key| Clip {
        length: Quarters::whole(4),
        notes: [0, 2]
            .map(|at| Note {
                at: Quarters::whole(at),
                length: Quarters::whole(1),
                key,
                ..Note::default()
            })
            .to_vec(),
        ..Clip::default()
    };
    Project {
        clips: vec![clip(36), clip(41), clip(48)].into(),
        tracks: tracks.into(),
        ..Project::default()
    }
}

/// What reaches the speakers, without the wait that everything has.
fn heard(project: &Project) -> Vec<Frame> {
    let output = mixed(project, Setup::default(), 1_000);
    assert!(output.iter().flatten().any(|side| side.abs() > 0.1));
    output
}

fn mixed(project: &Project, setup: Setup, frames: u32) -> Vec<Frame> {
    let mut both = [Which::Live, Which::Reference].map(|engine| {
        let song = project.song(RATE).expect("it plays");
        let rig = build(project, RATE).expect("it plays").rig;
        let setup = Setup { engine, ..setup };
        let mut session = Session::new(song, rig, setup).expect("it fits");
        let wait = session.latency().get() as usize;
        while session.next().get() < i64::try_from(FRAMES + wait).expect("it is short") {
            session.render(frames).expect("nothing goes wrong");
        }
        let mut heard = session.heard().split_off(wait);
        heard.truncate(FRAMES);
        heard
    });
    let [live, reference] = &mut both;
    assert!(same(live, reference), "both engines agree");
    std::mem::take(live)
}

fn same(a: &[Frame], b: &[Frame]) -> bool {
    let bits = |sound: &[Frame]| -> Vec<[u32; 2]> {
        // Nothing is nothing, whatever its sign.
        let bits = |side: f32| (side + 0.0).to_bits();
        sound.iter().map(|frame| frame.map(bits)).collect()
    };
    bits(a) == bits(b)
}

fn sum(parts: &[&[Frame]]) -> Vec<Frame> {
    let add = |at: usize| {
        let sides = parts.iter().map(|part| part[at]);
        sides.fold([0.0; 2], |sum: Frame, frame| {
            [sum[0] + frame[0], sum[1] + frame[1]]
        })
    };
    (0..FRAMES).map(add).collect()
}

fn kick() -> Track {
    playing(0, "kick", vec![])
}

fn bass(others: Vec<Device>) -> Track {
    playing(1, "bass", others)
}

fn into(group: u32, track: Track) -> Track {
    Track {
        into: Some(group),
        ..track
    }
}

fn sending(to: u32, before_volume: bool, track: Track) -> Track {
    let send = Send {
        to,
        volume: 0.0,
        before_volume,
        ..Send::default()
    };
    Track {
        sends: vec![send],
        ..track
    }
}

#[test]
fn a_route_must_name_an_existing_track_even_for_an_unsaved_project() {
    for to in [1, u32::MAX] {
        for track in [into(to, kick()), sending(to, false, kick())] {
            let error = build(&song(vec![track]), RATE).unwrap_err();
            assert_eq!(error.track, 0);
            assert!(error.reason.contains("track"));
        }
    }
}

#[test]
fn a_mix_is_the_sum_of_its_tracks_and_nothing_else() {
    let [a, b] = [kick(), bass(vec![])].map(|track| heard(&song(vec![track])));
    let both = heard(&song(vec![kick(), bass(vec![])]));
    assert!(same(&both, &sum(&[&a, &b])));
}

#[test]
fn a_group_adds_up_what_is_in_it_before_its_own_devices() {
    let group = |devices| Track {
        devices,
        ..Track::default()
    };
    let flat = heard(&song(vec![kick(), bass(vec![late(700)])]));
    let grouped = song(vec![
        group(vec![]),
        into(0, kick()),
        into(0, bass(vec![late(700)])),
    ]);
    assert!(same(&heard(&grouped), &flat), "wherever it is delayed");
    // Distorting a sum is not the sum of what is distorted.
    let driven = song(vec![
        group(vec![device("drive", &json!({}))]),
        into(0, kick()),
        into(0, bass(vec![late(700)])),
    ]);
    let mut master = song(vec![kick(), bass(vec![late(700)])]);
    master.master.devices = vec![device("drive", &json!({}))];
    let driven = heard(&driven);
    assert!(same(&driven, &heard(&master)));
    assert!(!same(&driven, &flat));
}

#[test]
fn removing_a_track_never_bypasses_an_unrelated_muted_group() {
    let mut project = song(vec![
        Track::default(),
        into(0, bass(vec![])),
        Track::default(),
    ]);
    let setup = Setup {
        ahead: RATE / 20,
        warm_up: Some(RATE * 10),
        ..Setup::default()
    };
    let loud = |p: &Project| {
        assert!(mixed(p, setup, 256).iter().flatten().any(|v| v.abs() > 0.1));
    };
    let quiet = |p: &Project, frames| {
        let output = mixed(p, setup, frames);
        assert_eq!(output.len(), FRAMES);
        assert!(
            output.iter().flatten().all(|&v| v == 0.0),
            "{frames} frames"
        );
    };
    loud(&project);
    project.tracks[0].mix.muted = true;
    let mut history = project::History::new(project);
    quiet(history.now(), 256);
    history.edit("Delete track", |p| p.apply(&project::Edit::RemoveTrack(2)));
    assert_eq!(history.now().tracks.len(), 2);
    for frames in [32, 64, 128, 256, 512, 1024] {
        quiet(history.now(), frames);
    }
    assert!(history.undo());
    assert_eq!(history.now().tracks.len(), 3);
    quiet(history.now(), 256);
    assert!(history.redo());
    let mut reopened = Project::from_text(&history.now().to_text()).unwrap();
    assert_eq!(reopened.tracks.len(), 2);
    quiet(&reopened, 256);
    reopened.tracks[0].mix.muted = false;
    loud(&reopened);
}

#[test]
fn groups_can_be_in_groups_in_any_order() {
    let flat = heard(&song(vec![kick(), bass(vec![])]));
    let nested = song(vec![
        into(3, bass(vec![])),
        into(3, Track::default()),
        into(1, kick()),
        Track::default(),
    ]);
    // Both sums have two parts, and adding is the same either way round.
    assert!(same(&heard(&nested), &flat));
}

#[test]
fn a_share_comes_back_in_time_however_long_its_way_is() {
    let alone = heard(&song(vec![bass(vec![])]));
    for wait in [0, 1, 5_000] {
        let back = Track {
            devices: vec![late(wait)],
            ..Track::default()
        };
        let sent = heard(&song(vec![sending(1, false, bass(vec![])), back]));
        assert!(same(&sent, &sum(&[&alone, &alone])), "{wait} frames");
    }
}

#[test]
fn a_share_from_before_the_volume_is_there_without_the_track() {
    let alone = heard(&song(vec![bass(vec![])]));
    let mut quiet = bass(vec![]);
    quiet.mix.volume = project::Mix::QUIETEST;
    let sent = song(vec![sending(1, true, quiet.clone()), Track::default()]);
    assert!(same(&heard(&sent), &alone));
    let sent = song(vec![sending(1, false, quiet), Track::default(), kick()]);
    assert!(same(&heard(&sent), &heard(&song(vec![kick()]))));
}

#[test]
fn an_instrument_on_a_group_is_heard_with_what_is_in_it() {
    let both = song(vec![bass(vec![]), into(0, kick())]);
    let [a, b] = [bass(vec![]), kick()].map(|track| heard(&song(vec![track])));
    assert!(same(&heard(&both), &sum(&[&a, &b])));
}

#[test]
fn a_nudged_track_stays_nudged_in_its_group() {
    let nudged = |track| Track {
        nudge_microseconds: 10_000,
        ..track
    };
    let flat = song(vec![kick(), nudged(bass(vec![]))]);
    let grouped = song(vec![
        Track::default(),
        into(0, kick()),
        into(0, nudged(bass(vec![]))),
    ]);
    assert!(same(&heard(&grouped), &heard(&flat)));
}

#[test]
fn stems_are_what_goes_into_the_master_and_add_up_to_it() {
    let project = song(vec![
        Track::default(),
        into(0, kick()),
        sending(3, false, bass(vec![late(300)])),
        Track::default(),
    ]);
    let rig = build(&project, RATE).unwrap().rig;
    let song = project.song(RATE).unwrap();
    let made = export(&song, rig, Quarters::whole(4)).unwrap();
    assert_eq!(made.stems.len(), 3, "a group is one stem");
    let mut added = made.mix.clone();
    for (at, frame) in added.iter_mut().enumerate() {
        *frame = made.stems.iter().fold([0.0; 2], |sum, stem| {
            [sum[0] + stem[at][0], sum[1] + stem[at][1]]
        });
    }
    assert!(same(&added, &made.mix));
}

/// While new devices warm up, the ones that still play hear about the new mix. Every
/// strip is known by its name, so it can't be taken for another.
#[test]
fn a_mix_for_other_sends_finds_those_that_play() {
    let mut project = song(vec![
        sending(1, false, bass(vec![])),
        Track::default(),
        sending(1, false, kick()),
    ]);
    project.tracks[0].sends[0].volume = project::Mix::QUIETEST;
    let play = |gains: Option<Vec<(Strip, Frame)>>| {
        let rig = build(&project, RATE).expect("it plays").rig;
        let song = project.song(RATE).expect("it plays");
        let ahead = 2_400;
        let setup = Setup {
            ahead,
            ..Setup::default()
        };
        let (mut player, mut stage) = Player::live(song, rig, setup).expect("it fits");
        if let Some(gains) = gains {
            player.mix(&gains);
        }
        let mut heard = vec![[0.0; 2]; 24_000];
        for block in heard.chunks_mut(480) {
            player.keep_up().expect("nothing goes wrong");
            stage.play(block);
        }
        heard
    };
    let usual = play(None);
    assert!(usual.iter().flatten().any(|side| side.abs() > 0.1));
    // The first send is gone, and nobody ever heard it.
    let mut fewer = project.clone();
    fewer.tracks[0].sends.clear();
    assert!(same(&play(Some(fewer.mixed())), &usual));
    // The second one is gone as well, and that was heard.
    fewer.tracks[2].sends.clear();
    let gone = play(Some(fewer.mixed()));
    assert!(!same(&gone, &usual));
    // As if it had never been there, after the 5 ms that it takes to turn it down.
    let mut plain = project.clone();
    plain.tracks[2].sends[0].volume = project::Mix::QUIETEST;
    assert!(same(&gone[1_000..], &play(Some(plain.mixed()))[1_000..]));
}

#[test]
fn an_effect_alone_on_a_track_is_silent_and_does_no_harm() {
    let project = song(vec![
        Track {
            devices: vec![device("echo", &json!({"beats": "1/2"}))],
            ..Track::default()
        },
        kick(),
    ]);
    assert!(same(&heard(&project), &heard(&song(vec![kick()]))));
}

/// The window colors a track by these ways. See `paints.rs` in desktop.
#[test]
fn a_share_is_heard_past_a_muted_group_until_its_own_way_is_closed() {
    let [low, high] = [kick(), bass(vec![])].map(|track| heard(&song(vec![track])));
    let muted = |mut track: Track| {
        track.mix.muted = true;
        track
    };
    let shut = || muted(Track::default());
    // Bass is always there, so what is left without the kick is known.
    let mix = |from: Track, group: Track, back: Track, more: Track| {
        heard(&song(vec![from, bass(vec![]), back, more, group]))
    };
    let shared = || into(4, sending(2, false, kick()));
    let all = sum(&[&low, &high]);
    let plain = Track::default;
    assert!(same(&mix(shared(), shut(), plain(), plain()), &all));
    assert!(same(&mix(shared(), shut(), shut(), plain()), &high));
    assert!(same(&mix(muted(shared()), shut(), plain(), plain()), &high));
    assert!(same(&mix(into(4, kick()), shut(), plain(), plain()), &high));
    // From one return into the next, with the first one down.
    let mut first = sending(3, true, plain());
    first.mix.volume = project::Mix::QUIETEST;
    assert!(same(&mix(shared(), shut(), first.clone(), plain()), &all));
    assert!(same(&mix(shared(), shut(), first, shut()), &high));
    let mut solo = plain();
    solo.mix.soloed = true;
    assert!(same(&mix(shared(), shut(), solo, plain()), &low));
}
