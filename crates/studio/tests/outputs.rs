//! Choose where the sound leaves the computer, between performances. The
//! room has made-up outputs, and nothing real is ever asked.
#![cfg(not(target_family = "wasm"))]

mod common;
#[path = "common/computer.rs"]
mod computer;

use common::{jam, q};
use computer::Computer;
use project::{Project, Track};
use studio::{
    AudioHealth, Buffer, Command, Destination, Gesture, Output, Rehearsal, Studio, Venue,
};

fn output(id: &str, name: &str, channels: u16) -> Output {
    Output {
        id: id.into(),
        name: name.into(),
        channels,
        is_system: id == "speakers",
    }
}

fn some() -> Vec<Output> {
    vec![
        output("speakers", "Speakers", 2),
        output("desk", "Interface", 4),
    ]
}

/// The pair of channels with this name.
#[track_caller]
fn called(name: &str, outputs: &[Output]) -> Destination {
    let mut all = outputs.iter().flat_map(Output::pairs);
    all.find(|to| to.name() == name).expect(name)
}

fn studio_in(room: impl Venue + 'static, song: Project) -> Studio {
    let mut studio = Studio::new(song, Box::new(room));
    studio.look();
    studio
}

fn at_rest() -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    room.has_outputs(some());
    let studio = studio_in(room.clone(), jam());
    room.wait(4_800);
    (studio, room)
}

fn wait(studio: &mut Studio, room: &Rehearsal, frames: usize) {
    room.wait(frames);
    studio.look();
}

#[test]
fn an_output_is_chosen_by_pairs_of_its_channels() {
    let pairs = |channels| {
        let pairs = output("desk", "Interface", channels).pairs().into_iter();
        let pairs = pairs.map(|to| (to.name(), to.pair().expect("no system").first));
        pairs.collect::<Vec<_>>()
    };
    let expected = |pairs: &[(&str, u16)]| {
        let pairs = pairs.iter().map(|&(name, first)| (name.to_owned(), first));
        pairs.collect::<Vec<_>>()
    };
    assert_eq!(pairs(0), []);
    assert_eq!(pairs(1), expected(&[("Interface", 0)]));
    assert_eq!(pairs(2), expected(&[("Interface", 0)]));
    let odd = expected(&[("Interface 1 and 2", 0), ("Interface 3", 2)]);
    assert_eq!(pairs(3), odd);
    let six = [
        ("Interface 1 and 2", 0),
        ("Interface 3 and 4", 2),
        ("Interface 5 and 6", 4),
    ];
    assert_eq!(pairs(6), expected(&six));
    assert_eq!(pairs(u16::MAX).len(), 32_768);
    assert_eq!(Destination::default().name(), "System output");
}

#[test]
fn a_choice_is_found_again_by_what_tells_it_apart_and_not_by_its_name() {
    let chosen = called("Interface 3 and 4", &some());
    let renamed = [output("desk", "Stage box", 4)];
    let found = chosen.among(&renamed).expect("it is the same output");
    assert_eq!(found, chosen);
    assert_eq!(found.name(), "Stage box 3 and 4");
    // Another one with the same name is another one.
    assert_eq!(chosen.among(&[output("other", "Interface", 4)]), None);
    // It has fewer channels now.
    assert_eq!(chosen.among(&[output("desk", "Interface", 2)]), None);
    assert_eq!(chosen.among(&[]), None);
    assert_eq!(Destination::System.among(&[]), Some(Destination::System));
}

#[test]
fn choosing_an_output_changes_nothing_about_the_song_or_where_it_is() {
    let (mut studio, room) = at_rest();
    studio.act(Command::StartAt(q(8, 1)));
    let song = studio.project().clone();
    assert_eq!(studio.output(), Destination::System);
    assert_eq!(studio.outputs(), some());
    room.faults(3, 1);
    // What is chosen already isn't opened again.
    studio.act(Command::Output(Destination::System));
    assert_eq!(studio.audio_health().missed, 3);
    let to = called("Interface 3 and 4", &some());
    studio.act(Command::Output(to.clone()));
    assert_eq!(studio.audio_health(), AudioHealth::default());
    wait(&mut studio, &room, 4_800);
    assert_eq!(studio.output(), to);
    assert_eq!(studio.goes_to(), to);
    assert!(room.is_on());
    assert_eq!(studio.buffer(), Buffer::default());
    assert_eq!(studio.position(), q(8, 1));
    assert_eq!(studio.project(), &song);
    assert!(!studio.is_unsaved());
    assert!(studio.undo_name().is_none());
    assert_eq!(studio.problem(), None);
}

#[test]
fn the_same_inputs_are_open_after_it_and_a_song_that_plays_is_left_alone() {
    let (mut studio, room) = at_rest();
    let stereo = studio.choices()[2].clone();
    studio.act(Command::Listen {
        track: 1,
        choice: Some(stereo.clone()),
    });
    studio.act(Command::Monitor { track: 1, on: true });
    wait(&mut studio, &room, 4_800);
    let to = called("Interface 1 and 2", &some());
    studio.act(Command::Output(to.clone()));
    wait(&mut studio, &room, 4_800);
    assert_eq!(room.open_inputs(), 1);
    assert_eq!(studio.listens_to(1), Some(&stereo));
    assert!(studio.is_monitoring(1));
    studio.act(Command::Monitor {
        track: 1,
        on: false,
    });
    studio.act(Command::Listen {
        track: 1,
        choice: None,
    });
    studio.act(Command::Play);
    wait(&mut studio, &room, 4_800);
    studio.act(Command::Output(Destination::System));
    assert!(studio.is_playing());
    assert_eq!(studio.output(), to);
}

/// What was played and not captured yet is the same take after a change, even at
/// another sample rate.
#[test]
fn a_take_outlives_a_change_of_output() {
    let captured = |name: Option<&str>| {
        let computer = Computer::new(some());
        let room = computer.room.clone();
        let mut studio = studio_in(computer, jam());
        wait(&mut studio, &room, 4_800);
        studio.act(Command::Play);
        wait(&mut studio, &room, 48_000);
        studio.act(Command::Perform(Gesture::LaunchScene(0)));
        wait(&mut studio, &room, 192_000);
        studio.act(Command::Stop);
        wait(&mut studio, &room, 48_000);
        assert!(studio.can_capture());
        if let Some(name) = name {
            let to = called(name, &studio.outputs());
            studio.act(Command::Output(to.clone()));
            wait(&mut studio, &room, 4_800);
            assert_eq!(studio.goes_to(), to);
        }
        studio.act(Command::Capture);
        wait(&mut studio, &room, 4_800);
        assert_eq!(studio.problem(), None);
        let tracks = studio.project().tracks.iter();
        let placed = tracks.map(|track| {
            let placed = track.placements.iter();
            let placed = placed.map(|placed| (placed.clip, placed.at, placed.length));
            placed.collect::<Vec<_>>()
        });
        placed.collect::<Vec<_>>()
    };
    let without = captured(None);
    assert!(without[0].len() > 1, "the launch is in it");
    for name in ["Interface 3 and 4", Computer::SLOW] {
        assert_eq!(captured(Some(name)), without, "{name}");
    }
}

#[test]
fn an_output_that_does_not_start_gives_way_to_the_one_before() {
    let computer = Computer::new(some());
    let room = computer.room.clone();
    let outputs = room.outputs();
    let mut studio = studio_in(computer, jam());
    let before = called("Interface 3 and 4", &outputs);
    studio.act(Command::Output(before.clone()));
    wait(&mut studio, &room, 4_800);
    studio.act(Command::Output(called(Computer::BROKEN, &outputs)));
    studio.look();
    wait(&mut studio, &room, 4_800);
    assert_eq!(studio.output(), before);
    assert_eq!(studio.goes_to(), before);
    assert!(room.is_on());
    assert_eq!(
        studio.problem(),
        Some("It is in use. Trying Interface 3 and 4 again")
    );
    assert!(studio.can_change_buffer());
}

#[test]
fn one_that_has_gone_since_it_was_listed_is_not_changed_to() {
    let (mut studio, room) = at_rest();
    let gone = called("Interface 1 and 2", &some());
    room.has_outputs(some()[..1].to_vec());
    room.faults(3, 1);
    studio.act(Command::Output(gone));
    assert_eq!(studio.output(), Destination::System);
    assert_eq!(studio.audio_health().missed, 3, "it was left alone");
    assert_eq!(studio.problem(), Some("Can't find Interface 1 and 2"));
}

#[test]
fn an_output_with_another_sample_rate_plays_the_song_at_that_rate() {
    let heard = |starts_there: bool| {
        let mut computer = Computer::new(some());
        let room = computer.room.clone();
        let slow = called(Computer::SLOW, &room.outputs());
        if starts_there {
            computer.set_output(slow.clone());
        }
        let mut studio = studio_in(computer, jam());
        if !starts_there {
            wait(&mut studio, &room, 9_600);
            assert_eq!(studio.sample_rate(), 48_000);
            studio.act(Command::Output(slow));
        }
        wait(&mut studio, &room, 96_000);
        assert_eq!(studio.sample_rate(), 44_100);
        assert_eq!(studio.problem(), None);
        drop(room.heard());
        studio.act(Command::Play);
        room.wait(96_000);
        room.heard()
    };
    let (changed, always) = (heard(false), heard(true));
    assert!(always.iter().any(|frame| frame[0].abs() > 0.1));
    assert!(changed == always, "it sounds different after a change");
}

#[test]
fn an_output_that_is_pulled_out_stops_the_song_and_the_next_start_uses_the_systems() {
    let (mut studio, room) = at_rest();
    let to = called("Interface 3 and 4", &some());
    studio.act(Command::Output(to.clone()));
    wait(&mut studio, &room, 4_800);
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    wait(&mut studio, &room, 192_000);
    room.has_outputs(some()[..1].to_vec());
    room.pull_out("Interface isn't there any more");
    studio.look();
    assert!(!studio.is_playing());
    assert!(!room.is_on(), "nothing starts to sound somewhere else");
    assert_eq!(studio.problem(), Some("Interface isn't there any more"));
    assert!(studio.can_capture(), "what was played is still there");
    assert_eq!(studio.output(), to, "it is still what was asked for");

    let missing = "Can't find Interface 3 and 4. Using System output";
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    assert!(studio.is_playing() && room.is_on());
    assert_eq!(studio.goes_to(), Destination::System);
    assert_eq!(studio.output(), to);
    assert_eq!(studio.problems().collect::<Vec<_>>(), [missing]);
    studio.act(Command::Stop);
    wait(&mut studio, &room, 48_000);

    // It is back. Nothing moves by itself, but it can be chosen again.
    room.has_outputs(some());
    studio.act(Command::Output(to.clone()));
    wait(&mut studio, &room, 4_800);
    assert_eq!(studio.goes_to(), to);
    assert_eq!(studio.problem(), None);
}

/// The musician has seen that it is gone, and has already dealt with it.
#[test]
fn choosing_another_output_ends_what_was_said_about_the_one_that_is_gone() {
    let (mut studio, room) = at_rest();
    studio.act(Command::Output(called("Interface 3 and 4", &some())));
    wait(&mut studio, &room, 4_800);
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    room.has_outputs(some()[..1].to_vec());
    room.pull_out("Interface isn't there any more");
    studio.look();
    assert_eq!(studio.problem(), Some("Interface isn't there any more"));
    studio.act(Command::Output(Destination::System));
    wait(&mut studio, &room, 4_800);
    assert_eq!(studio.output(), Destination::System);
    assert!(room.is_on());
    assert_eq!(studio.problem(), None);
}

#[test]
fn a_remembered_output_that_is_missing_is_named_and_can_be_let_go() {
    let mut room = Rehearsal::default();
    let to = called("Interface 3 and 4", &some());
    room.has_outputs(some()[..1].to_vec());
    room.set_output(to.clone());
    let song = Project {
        tracks: vec![Track::default()].into(),
        ..Project::default()
    };
    let mut studio = studio_in(room.clone(), song);
    let missing = "Can't find Interface 3 and 4. Using System output";
    assert_eq!(studio.problem(), Some(missing));
    assert_eq!(studio.output(), to);
    assert_eq!(studio.goes_to(), Destination::System);
    wait(&mut studio, &room, 4_800);
    studio.act(Command::Output(Destination::System));
    wait(&mut studio, &room, 4_800);
    assert_eq!(studio.output(), Destination::System);
    assert_eq!(studio.problem(), None);
}
