//! A player can move a control inside a plug-in without a dirty notification.

#[path = "../common/computer.rs"]
mod computer;

use super::*;
use computer::Computer;
use studio::{Destination, Output, Venue};

fn fast() -> Output {
    Output {
        id: "fast".into(),
        name: "Fast".into(),
        channels: 2,
        is_system: true,
    }
}

fn wanted(name: &str, room: &Rehearsal) -> Destination {
    room.outputs()
        .iter()
        .flat_map(Output::pairs)
        .find(|choice| choice.name() == name)
        .expect("listed")
}

fn setup() -> (Studio, Rehearsal, Pretend, u64) {
    let computer = Computer::new(vec![fast()]);
    let room = computer.room.clone();
    let rack = Pretend::default();
    let mut song = Studio::new(bass(), Box::new(computer)).with(Box::new(rack.clone()));
    let mut device = half();
    device.settings.insert("state".into(), "YWJj".into());
    song.act(add(device));
    let number = rack.wanted()[0];
    rack.start(number, 0);
    song.look();
    wait(&mut song, &room, 4_800);
    assert_eq!(song.sample_rate(), 48_000);
    assert_eq!(rack.inside().wanted[0].memory, Some(Memory::of(b"abc")));
    assert_eq!(rack.inside().asked, [Duration::ZERO; 0]);
    (song, room, rack, number)
}

#[test]
fn a_change_in_rate_gets_the_last_edit_in_both_directions_and_on_disk() {
    let (mut song, room, rack, number) = setup();
    song.act(Command::Output(wanted("Fast", &room)));
    wait(&mut song, &room, 4_800);
    assert!(
        rack.inside().asked.is_empty(),
        "the same rate keeps the worker"
    );
    for (destination, rate, state) in [
        (
            wanted(Computer::SLOW, &room),
            44_100,
            Memory::of(b"first turn"),
        ),
        (Destination::System, 48_000, Memory::of(b"second turn")),
    ] {
        rack.inside().remembers.insert(number, state.clone());
        song.act(Command::Output(destination.clone()));
        assert_eq!(song.sample_rate(), rate);
        assert_eq!(song.output(), destination);
        assert_eq!(rack.inside().wanted[0].rate, rate);
        assert_eq!(rack.inside().wanted[0].memory, Some(state));
        rack.inside().remembers.clear();
        wait(&mut song, &room, 4_800);
        assert_eq!(song.problem(), None);
    }
    assert_eq!(rack.inside().asked, vec![Duration::from_millis(500); 2]);
    let dir = Folder::new("switched-rate");
    let file = dir.0.join("track.song");
    song.act(Command::SaveAs(file.clone()));
    assert!(!song.is_unsaved());
    song.act(Command::Open(file));
    assert_eq!(
        rack.inside().wanted[0].memory,
        Some(Memory::of(b"second turn"))
    );
}

#[test]
fn an_unanswered_request_restores_the_old_output_until_a_real_retry_succeeds() {
    let (mut song, room, rack, number) = setup();
    let slow = wanted(Computer::SLOW, &room);
    rack.inside().silent.push(number);
    for _ in 0..2 {
        song.act(Command::Output(slow.clone()));
        assert_eq!(song.sample_rate(), 48_000);
        assert_eq!(song.output(), Destination::System);
        assert_eq!(rack.inside().wanted[0].rate, 48_000);
        assert!(!rack.inside().rates.contains(&44_100));
        assert!(
            song.problems()
                .any(|why| why.contains("Half") && why.contains("settings"))
        );
        wait(&mut song, &room, 4_800);
        assert!(song.can_change_buffer());
    }
    rack.inside().silent.clear();
    rack.inside()
        .remembers
        .insert(number, Memory::of(b"newest"));
    song.act(Command::Output(slow));
    wait(&mut song, &room, 4_800);
    assert_eq!(song.sample_rate(), 44_100);
    assert_eq!(rack.inside().wanted[0].memory, Some(Memory::of(b"newest")));
    assert_eq!(song.problem(), None);
}

#[test]
fn losing_the_old_output_while_a_worker_is_silent_never_discards_the_edit() {
    let (mut song, room, rack, number) = setup();
    song.act(Command::Output(wanted(Computer::SLOW, &room)));
    wait(&mut song, &room, 4_800);
    assert_eq!(song.sample_rate(), 44_100);
    rack.inside().silent.push(number);
    rack.inside().rates.clear();
    room.has_outputs(vec![fast()]);
    room.pull_out("Slow has disconnected");
    song.look();
    assert!(!room.is_on());
    song.act(Command::Play);
    assert!(!song.is_playing());
    assert!(!room.is_on());
    assert_eq!(song.sample_rate(), 44_100);
    assert!(
        song.problems()
            .any(|why| why.contains("Half") && why.contains("settings"))
    );
    assert!(song.problems().any(|why| why.contains("Slow")));
    let queries = rack.inside().asked.len();
    song.look();
    song.look();
    assert_eq!(
        rack.inside().asked.len(),
        queries,
        "no retry on every frame"
    );
    song.act(Command::Tempo(common::q(132, 1)));
    song.act(Command::Undo);
    assert!(!rack.inside().rates.contains(&48_000));
    rack.inside().silent.clear();
    rack.inside()
        .remembers
        .insert(number, Memory::of(b"after unplug"));
    song.act(Command::Play);
    wait(&mut song, &room, 4_800);
    assert!(song.is_playing());
    assert_eq!(song.sample_rate(), 48_000);
    assert_eq!(
        rack.inside().wanted[0].memory,
        Some(Memory::of(b"after unplug"))
    );
    assert!(!song.problems().any(|why| why.contains("settings")));
}

#[test]
fn an_edit_that_reaches_the_song_during_a_rate_change_needs_saving() {
    let (mut song, room, rack, number) = setup();
    let dir = Folder::new("after-change");
    let file = dir.0.join("track.song");
    song.act(Command::SaveAs(file.clone()));
    assert!(!song.is_unsaved());

    // The window hasn't seen the notification yet.
    let first = Memory::of(b"waiting");
    rack.say(Heard::Remembers(number, first.clone()));
    song.act(Command::Output(wanted(Computer::SLOW, &room)));
    assert_eq!(rack.inside().wanted[0].memory, Some(first));
    assert!(song.is_unsaved());
    wait(&mut song, &room, 4_800);
    song.act(Command::Save);
    assert!(!song.is_unsaved());

    // A fresh answer is later still. The next frame can't undo it.
    rack.say(Heard::Remembers(number, Memory::of(b"older")));
    let last = Memory::of(b"newest");
    rack.inside().remembers.insert(number, last.clone());
    song.act(Command::Output(Destination::System));
    rack.inside().remembers.clear();
    wait(&mut song, &room, 4_800);
    assert!(song.is_unsaved());
    song.act(Command::Save);
    song.act(Command::Open(file));
    assert_eq!(rack.inside().wanted[0].memory, Some(last));
}

#[test]
fn one_silent_plugin_holds_back_the_entire_switch_but_keeps_other_answers() {
    let (mut song, room, rack, first) = setup();
    song.act(add(Device::plugin(
        Format::Clap,
        "test.soft",
        "Soft",
        false,
    )));
    let second = rack.wanted()[1];
    rack.start(second, 0);
    wait(&mut song, &room, 4_800);
    rack.inside().silent.push(second);
    let last = Memory::of(b"first answered");
    rack.inside().remembers.insert(first, last.clone());
    let slow = wanted(Computer::SLOW, &room);
    song.act(Command::Output(slow.clone()));
    assert!(
        song.problems()
            .any(|why| why.contains("Soft") && !why.contains("Half"))
    );
    assert!(rack.inside().rates.iter().all(|rate| *rate == 48_000));
    rack.inside().remembers.clear();
    rack.inside().silent.clear();
    wait(&mut song, &room, 4_800);
    let other = Memory::of(b"second answered");
    rack.inside().remembers.insert(second, other.clone());
    song.act(Command::Output(slow));
    assert_eq!(song.sample_rate(), 44_100);
    let inside = rack.inside();
    assert_eq!(inside.wanted[0].memory, Some(last));
    assert_eq!(inside.wanted[1].memory, Some(other));
}
