//! Devices and routes that change while the song plays.

use project::{Address, Chain, Control, Device, Edit, What};
use studio::{Command, Gesture, Rehearsal, Studio};

use crate::{common::jam, peak, settle, studio, studio_on, wait};

/// Whatever else changes, a control stays the one it was, for a hand and for a take.
#[test]
fn a_device_and_its_control_come_and_go_while_the_song_plays() {
    let mut song = jam();
    let place = song.device_at(song.controls[0].turns.part);
    let (track, _) = place.expect("a drive");
    let echo = song.tracks[track].devices.len();
    let drive = Device::new("drive", serde_json::Map::new());
    let turns = Address::new(drive.id, "");
    song.tracks[track].devices.push(drive);
    song.controls.insert(
        0,
        Control {
            name: "Other".into(),
            turns,
            ..Control::default()
        },
    );
    let (mut studio, room) = studio_on(song);
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    let turn = |control, value| Command::Perform(Gesture::Turn { control, value });
    studio.act(turn(1, 1.0));
    settle(&mut studio, &room);
    let now = |studio: &Studio| studio.now().unwrap().controls.clone();
    assert_eq!(now(&studio), [Some(0.0), Some(1.0)]);
    let change = Chain::Remove(echo);
    studio.act(Command::Edit(Edit::Chain { track, change }));
    settle(&mut studio, &room);
    assert_eq!(studio.problem(), None);
    assert_eq!(now(&studio), [Some(1.0)], "it has another place now");
    studio.act(turn(0, 0.25));
    settle(&mut studio, &room);
    assert_eq!(now(&studio), [Some(0.25)]);
    studio.act(Command::Undo);
    settle(&mut studio, &room);
    assert_eq!(now(&studio), [Some(0.0), Some(0.25)]);
    assert_eq!(studio.problem(), None);
    studio.act(Command::Capture);
    settle(&mut studio, &room);
    let lanes = &studio.project().controls;
    let values = |control: usize| -> Vec<_> {
        let steps = lanes[control].steps.iter();
        steps.map(|step| step.value).collect()
    };
    // After what was played the lane goes on as it was, at 0.
    assert_eq!((values(0), values(1)), (vec![], vec![1.0, 0.25, 0.0]));
}

/// Put a device on the end of a track.
fn add(track: usize, kind: &str, setting: Option<(&str, u32)>) -> Command {
    let known = studio::KNOWN.iter().find(|known| known.kind == kind);
    let mut device = known.expect("there is one").device();
    let setting = setting.map(|(name, value)| (name.to_owned(), value.into()));
    device.settings.extend(setting);
    let change = Chain::Add {
        at: 10,
        device,
        control: None,
    };
    Command::Edit(Edit::Chain { track, change })
}

#[test]
fn devices_come_and_go_while_the_song_plays() {
    let (mut studio, room) = studio();
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    studio.act(add(0, "echo", None));
    for _ in 0..200 {
        wait(&mut studio, &room, 480);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(studio.now().unwrap().changes, 1);
    let names: Vec<_> = studio.names()[0].iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["Kick", "Echo"]);
    // It comes in with everything else, so it is one step to be rid of.
    studio.act(Command::Undo);
    assert_eq!(studio.names()[0].len(), 1);
    assert_eq!(studio.problem(), None);
}

#[test]
fn a_track_goes_somewhere_else_while_the_song_plays() {
    let mut song = jam();
    song.apply(&Edit::AddTrack);
    song.tracks[2].devices.clear();
    song.tracks[2].mix.muted = true;
    let room = Rehearsal::default();
    let mut studio = Studio::new(song, Box::new(room.clone()));
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    assert!(peak(&room) > 0.0);
    for track in [0, 1] {
        let into = Some(2);
        studio.act(Command::Edit(Edit::Into { track, into }));
        assert_eq!(studio.problem(), None);
    }
    for _ in 0..400 {
        wait(&mut studio, &room, 480);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(!studio.now().unwrap().changing);
    drop(room.heard());
    wait(&mut studio, &room, 48_000);
    assert_eq!(
        peak(&room),
        0.0,
        "everything goes into a track that is muted"
    );
    // Not into itself, whichever way round.
    let into = Some(1);
    studio.act(Command::Edit(Edit::Into { track: 2, into }));
    assert_eq!(studio.project().tracks[2].into, None);
}

#[test]
fn tracks_that_would_listen_to_each_other_are_not_allowed_to() {
    let (mut studio, _room) = studio();
    studio.act(add(1, "ducker", Some(("by", 0))));
    assert_eq!(studio.problem(), None);
    let before = studio.project().clone();
    for playing in [false, true] {
        if playing {
            studio.act(Command::Play);
        }
        studio.act(add(0, "ducker", Some(("by", 1))));
        let refused = "Tracks can't listen to each other in a circle";
        assert_eq!(studio.problem(), Some(refused));
        assert_eq!(studio.project(), &before);
    }
}

#[test]
fn a_song_that_cannot_play_can_still_be_mended() {
    let mut broken = jam();
    broken.tracks[1].devices.swap(0, 1);
    broken.controls.clear();
    let mut studio = Studio::new(broken, Box::new(Rehearsal::default()));
    let change = Chain::Move { from: 1, to: 0 };
    studio.act(add(0, "echo", None));
    studio.act(Command::Edit(Edit::Chain { track: 1, change }));
    assert_eq!(studio.problem(), None);
    studio.act(Command::Play);
    assert!(studio.is_playing());
}

/// Two changes of the devices, and the mix is turned while the second waits for
/// the first.
#[test]
fn devices_that_had_to_wait_come_in_with_the_mix_as_it_is_now() {
    let (mut studio, room) = studio();
    studio.act(Command::Play);
    wait(&mut studio, &room, 9_600);
    studio.act(add(0, "echo", None));
    wait(&mut studio, &room, 480);
    studio.act(add(1, "echo", None));
    wait(&mut studio, &room, 480);
    assert!(studio.now().unwrap().changing);
    let whole = studio.project().master.id;
    studio.act(Command::Edit(Edit::set(whole, What::MUTED, true)));
    for _ in 0..400 {
        wait(&mut studio, &room, 480);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let now = studio.now().unwrap();
    assert_eq!((now.changes, now.changing), (2, false));
    drop(room.heard());
    wait(&mut studio, &room, 48_000);
    assert_eq!(peak(&room), 0.0);
}

#[test]
fn trying_a_device_setting_is_audible_and_undo_begins_at_release() {
    let mut song = jam();
    let clipper = Device::new("soft clipper", project::Settings::new());
    let drive = |value: f64| Edit::set(clipper.id, "drive", value);
    song.master.devices.push(clipper.clone());
    let (mut studio, room) = studio_on(song);
    studio.act(Command::Play);
    let hear = |studio: &mut Studio| {
        wait(studio, &room, 4_800);
        drop(room.heard());
        wait(studio, &room, 24_000);
        assert!(!studio.now().unwrap().changing);
        peak(&room)
    };
    assert!(hear(&mut studio) > 0.1);
    for change in [0.5, 0.0] {
        studio.act(Command::Try(drive(change)));
    }
    assert_eq!(hear(&mut studio), 0.0);
    assert_eq!(studio.undo_name(), None);
    let saved = studio.project().to_text();
    studio.act(Command::Try(drive(1.0)));
    assert!(hear(&mut studio) > 0.1);
    assert_eq!(studio.project().to_text(), saved);
    studio.act(Command::Try(drive(0.25)));
    studio.act(Command::Edit(drive(0.0)));
    assert_eq!(hear(&mut studio), 0.0);
    assert_eq!(studio.undo_name(), Some("Device setting"));
    studio.act(Command::Undo);
    assert_eq!(studio.undo_name(), None);
    assert!(hear(&mut studio) > 0.1);
    assert_eq!(studio.project().to_text(), saved);
    assert_eq!(studio.problem(), None);
}
