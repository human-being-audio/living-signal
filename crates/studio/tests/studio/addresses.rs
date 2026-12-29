//! What is turned while the tracks and devices around it come and go.

use project::{Address, Chain, Does, Edit, What};
use studio::{Command, Midi, Studio};

use crate::{studio, touching::map};

fn knob(value: u8) -> Midi {
    Midi::Control {
        channel: 0,
        number: 20,
        value,
    }
}

fn turn(studio: &mut Studio, value: u8) {
    studio.controller().say(knob(value));
    studio.look();
}

/// A step of a knob is 66 dB in 127 parts.
fn volume_of(studio: &Studio, track: usize) -> f64 {
    f64::from(studio.project().tracks[track].mix.volume)
}

#[test]
fn a_hand_on_a_fader_stays_on_it_while_its_track_moves() {
    let (mut studio, _room) = studio();
    map(&mut studio, Does::Volume(Some(1)), knob(0));
    turn(&mut studio, 115);
    turn(&mut studio, 100);
    let bass = studio.project().tracks[1].id;
    studio.act(Command::Edit(Edit::Group(vec![0])));
    assert_eq!(studio.project().tracks[2].id, bass, "a group came before");
    turn(&mut studio, 90);
    turn(&mut studio, 80);
    let down = volume_of(&studio, 2);
    assert!((down + 18.425).abs() < 0.001, "{down}");
    assert_eq!([0, 1].map(|track| volume_of(&studio, track)), [0.0; 2]);

    // The two turns after the group are one step, and those before it another.
    assert_eq!(studio.undo_name(), Some("Volume"));
    studio.act(Command::Undo);
    let before = volume_of(&studio, 2);
    assert!((before + 8.031).abs() < 0.001, "{before}");
    assert_eq!(studio.undo_name(), Some("Group"));
    studio.act(Command::Undo);
    assert_eq!(studio.undo_name(), Some("Volume"));
    studio.act(Command::Undo);
    assert_eq!(volume_of(&studio, 1), 0.0);
    assert_eq!(studio.undo_name(), Some("Map"));

    // Once the track is gone there is nothing in its place to turn.
    turn(&mut studio, 115);
    studio.act(Command::Edit(Edit::RemoveTrack(1)));
    studio.act(Command::Edit(Edit::AddTrack));
    turn(&mut studio, 60);
    assert_eq!(volume_of(&studio, 1), 0.0, "this is another track");
}

#[test]
fn a_hand_on_a_lane_stays_on_it_while_its_device_moves() {
    let (mut studio, _room) = studio();
    map(&mut studio, Does::Turn(0), knob(0));
    turn(&mut studio, 127);
    let on = studio.project().controls[0].turns.clone();
    assert_eq!(studio.project().device_at(on.part), Some((1, 1)));
    let change = Chain::Move { from: 1, to: 3 };
    studio.act(Command::Edit(Edit::Chain { track: 1, change }));
    turn(&mut studio, 0);
    assert_eq!(studio.problem(), None);
    let [lane] = &studio.project().controls[..] else {
        panic!("there is only one lane");
    };
    assert_eq!(lane.turns, on);
    assert_eq!(studio.project().device_at(on.part), Some((1, 3)));
    assert_eq!(lane.steps[0].value, 0.0);

    studio.act(Command::Edit(Edit::Chain {
        track: 1,
        change: Chain::Remove(3),
    }));
    turn(&mut studio, 127);
    assert_eq!(studio.project().controls, []);
    assert_eq!(studio.undo_name(), Some("Delete device"));
}

/// Somebody can still hold an address of what was deleted, or of another song.
#[test]
fn what_is_gone_can_be_turned_without_any_harm() {
    let (mut studio, _room) = studio();
    studio.act(Command::Edit(Edit::AddReturn));
    studio.act(Command::Edit(Edit::Send {
        track: 1,
        to: 2,
        volume: Some(-6.0),
        before_volume: false,
    }));
    let song = studio.project();
    let (bass, send) = (song.tracks[1].id, song.tracks[1].sends[0].id);
    let drive = song.controls[0].turns.part;
    let edits = [
        (Edit::set(bass, What::VOLUME, -9.0), "Volume"),
        (Edit::set(send, What::VOLUME, -9.0), "Send"),
        (Edit::set(drive, "amount", 2), "Device setting"),
    ];
    for (edit, name) in &edits {
        studio.act(Command::Edit(edit.clone()));
        assert_eq!(studio.undo_name(), Some(*name));
    }
    let lane = studio.project().controls[0].id;
    studio.act(Command::Edit(Edit::RemoveTrack(1)));
    let left = studio.project().clone();
    let forget = Edit::Set {
        at: Address::new(drive, "amount"),
        value: None,
    };
    let edits = edits.into_iter().map(|(edit, _)| edit);
    for edit in edits.chain([forget, Edit::RemoveControl(lane)]) {
        studio.act(Command::Try(edit.clone()));
        studio.act(Command::Edit(edit));
        assert_eq!(studio.problem(), None);
        assert_eq!(studio.project(), &left);
        assert_eq!(studio.undo_name(), Some("Delete track"));
    }
}
