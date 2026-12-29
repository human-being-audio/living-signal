//! What a window has to know about the takes that wait, without asking the disk.

mod common;

use common::jam;
use project::{Edit, Id};
use studio::{Command, Gesture, Rehearsal, Studio};

fn wait(studio: &mut Studio, room: &Rehearsal, frames: usize) {
    room.wait(frames);
    studio.look();
}

/// Launch a scene, hear some of it, and stop.
fn run(studio: &mut Studio, room: &Rehearsal, scene: usize) {
    studio.act(Command::Perform(Gesture::LaunchScene(scene)));
    wait(studio, room, 192_000);
    studio.act(Command::Stop);
    wait(studio, room, 48_000);
}

fn waiting(studio: &Studio) -> (Vec<Id>, Vec<bool>) {
    studio.waiting_takes().unzip()
}

#[test]
fn the_takes_that_wait_are_told_apart_without_asking_the_disk() {
    let room = Rehearsal::default();
    let mut studio = Studio::new(jam(), Box::new(room.clone()));
    wait(&mut studio, &room, 4_800);
    assert_eq!(waiting(&studio), (vec![], vec![]));
    run(&mut studio, &room, 0);
    let (first, newest) = waiting(&studio);
    assert_eq!((first.len(), newest), (1, vec![true]));
    run(&mut studio, &room, 1);
    let (both, newest) = waiting(&studio);
    assert_eq!((both.len(), newest), (2, vec![true, false]));
    assert_eq!(both[1], first[0], "the newest comes first");
    let told = studio.takes().list;
    assert_eq!(told.iter().map(|take| take.id).collect::<Vec<_>>(), both);

    studio.act(Command::DiscardTake(both[0]));
    assert_eq!(waiting(&studio), (first.clone(), vec![false]));
    studio.act(Command::Undo);
    assert_eq!(waiting(&studio), (both, vec![true, false]));
}

/// The song has a full Arrangement, and a scene that is launched takes the place of the
/// rest of it.
#[test]
fn a_take_says_how_long_the_song_was_played_for_it() {
    let room = Rehearsal::default();
    let mut studio = Studio::new(jam(), Box::new(room.clone()));
    wait(&mut studio, &room, 4_800);
    run(&mut studio, &room, 0);
    let take = &studio.takes().list[0];
    // Four seconds of sound. The devices keep back the first 129 ms.
    let ran = take.ran.expect("it was played just now").as_millis();
    assert!((3_860..=3_872).contains(&ran), "{ran}");
    assert!(take.lasts.as_secs() > 120, "{:?}", take.lasts);
}

#[test]
fn a_capture_that_was_refused_says_why_until_another_one_works() {
    let room = Rehearsal::default();
    let mut studio = Studio::new(jam(), Box::new(room.clone()));
    wait(&mut studio, &room, 4_800);
    run(&mut studio, &room, 0);
    let take = waiting(&studio).0[0];
    assert_eq!(studio.refused_capture(), None);
    // The take needs the track.
    studio.act(Command::Edit(Edit::RemoveTrack(0)));
    studio.act(Command::CaptureTake(take));
    let why = studio.refused_capture().map(str::to_owned);
    assert!(why.is_some(), "the take can't be without its track");
    assert_eq!(why.as_deref(), studio.problem());
    assert_eq!(studio.take_on_its_way(), None, "it isn't on its way");
    studio.act(Command::Undo);
    studio.act(Command::CaptureTake(take));
    assert_eq!(waiting(&studio), (vec![], vec![]));
    assert_eq!(studio.refused_capture(), None);
}
