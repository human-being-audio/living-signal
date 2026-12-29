//! Turn the mixer from hardware while the window has other work to do.

use project::{Address, Does, Edit, Send, Track, What};
use studio::{Command, Rehearsal, Studio};

use super::{automate_mix, jam, knob, map, studio, wait};
use crate::studio_on;

fn to_room() -> (Studio, Rehearsal, usize) {
    let mut song = jam();
    let to = u32::try_from(song.tracks.len()).expect("a small song");
    song.tracks.push(Track::default());
    let send = Send {
        to,
        volume: -18.0,
        ..Send::default()
    };
    song.tracks[0].sends.push(send);
    let index = song.controls.len();
    song.apply(&Edit::Automate {
        at: Address::new(send.id, What::VOLUME),
        value: -18.0,
        name: "Room".into(),
        line: false,
    });
    let (mut studio, room) = studio_on(song);
    let control = u32::try_from(index).expect("a few knobs");
    map(&mut studio, Does::Turn(control), knob(20));
    (studio, room, index)
}

#[test]
fn a_knob_must_reach_a_send_before_it_takes_it_at_rest() {
    let (mut studio, _, lane) = to_room();
    let input = studio.controller();
    input.say(knob(127));
    studio.look();
    assert_eq!(studio.control_value(lane), Some(-18.0));
    input.say(knob(80));
    input.say(knob(15));
    input.say(knob(0));
    studio.look();
    assert_eq!(studio.control_value(lane), Some(-60.0));
    studio.act(Command::Undo);
    assert_eq!(studio.control_value(lane), Some(-18.0));
}

#[test]
fn a_knob_must_reach_a_playing_send_too() {
    let (mut studio, room, lane) = to_room();
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    let input = studio.controller();
    input.say(knob(127));
    wait(&mut studio, &room, 24_000);
    assert_eq!(studio.control_value(lane), Some(-18.0));
    input.say(knob(80));
    input.say(knob(0));
    wait(&mut studio, &room, 24_000);
    assert_eq!(studio.control_value(lane), Some(-60.0));
}

#[test]
fn a_mapped_track_follows_a_fast_turn_while_the_window_is_busy() {
    let (mut studio, room) = studio();
    let lane = automate_mix(&mut studio, "volume", 0.0);
    map(&mut studio, Does::Volume(None), knob(10));
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    let input = studio.controller();
    for v in [115, 120, 127] {
        input.say(knob(v));
    }
    room.wait(24_000);
    studio.look();
    assert_eq!(studio.control_value(lane), Some(6.0));
}
