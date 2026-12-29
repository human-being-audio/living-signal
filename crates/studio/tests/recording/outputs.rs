//! A recording belongs to the song, whatever it is heard on next.

use super::{
    BEAT, Command, Folder, RIGHT, Studio, VOCALS, Venue, beats, capture, listen,
    lost::{is_marked, knows, missing, torn, whole},
    passes::{each_is_exact, loop_along, looped},
    read, singing_in,
    takes::{STARTS, capture_by, each_can_be_captured, kept_in, killed_before, three},
    until, vocals, wait, wrong,
};
use crate::computer::Computer;

/// The interface from yesterday isn't there, and the output of today goes at 44.1 kHz.
fn slow() -> Computer {
    let mut computer = Computer::new(vec![]);
    let slow = computer.outputs()[0].pairs()[0].clone();
    computer.set_output(slow);
    computer.look_again();
    assert_eq!(computer.sample_rate(), 44_100);
    computer
}

/// The file has the rate of the output that was heard while it was recorded.
#[test]
fn changing_the_output_cannot_interrupt_or_discard_a_recording() {
    let folder = Folder::new("output");
    let computer = Computer::new(vec![]);
    let room = computer.room.clone();
    let mut studio = singing_in(&folder, computer);
    listen(&mut studio, VOCALS);
    let before = studio.output();
    let slow = studio.outputs()[0].pairs()[0].clone();
    assert_eq!(slow.name(), Computer::SLOW);
    let change = Command::Output(slow.clone());
    studio.act(Command::Play);
    wait(&mut studio, &room, 5 * BEAT);
    studio.act(change.clone());
    assert!(studio.is_recorded(VOCALS));
    studio.act(Command::Stop);
    studio.act(change.clone());
    wait(&mut studio, &room, BEAT);
    // The writer still needs the last of the input.
    studio.act(change.clone());
    assert_eq!(studio.output(), before);
    until(&mut studio, Studio::can_change_buffer);
    studio.act(change);
    room.wait(4_800);
    studio.look();
    assert_eq!(studio.goes_to(), slow);
    assert_eq!(studio.sample_rate(), 44_100);
    assert_eq!(room.open_inputs(), 1);
    assert!(studio.can_capture());
    capture(&mut studio, &room);
    let (at, length, from, sound) = vocals(&studio);
    assert_eq!((at, length), (beats(0), beats(8)));
    studio.act(Command::SaveAs(folder.at("Take.song")));
    until(&mut studio, |studio| !studio.is_unsaved());
    let heard = read(&folder.at("Sounds").join(&sound.file));
    assert_eq!(wrong(&heard, from + 64, 64..4 * BEAT), RIGHT);
}

/// The room hears 48,000 frames in a second all the time, so every frame that was sung is
/// still the same one in the file.
#[test]
fn takes_are_what_was_heard_although_the_next_output_goes_at_another_rate() {
    let folder = Folder::new("output-takes");
    let (mut studio, _room) = three(&folder);
    assert!(studio.settle());
    let mut next = killed_before(studio, &folder, "next", slow());
    assert_eq!(next.sample_rate(), 44_100);
    each_can_be_captured(&mut next, &folder, &STARTS);
}

#[test]
fn passes_are_what_was_heard_although_the_next_output_goes_at_another_rate() {
    let folder = Folder::new("output-passes");
    let (mut studio, _room, first) = looped(&folder);
    assert!(studio.settle());
    let mut next = killed_before(studio, &folder, "next", slow());
    each_is_exact(&mut next, &folder, first);
}

/// The same while the program goes on. A pass is made of the songs that were written down,
/// and they are asked again at every Capture.
#[test]
fn passes_are_what_was_heard_after_the_output_has_changed() {
    let folder = Folder::new("output-pass");
    let computer = Computer::new(vec![]);
    let room = computer.room.clone();
    let mut studio = kept_in(&folder, u64::MAX, computer);
    let first = loop_along(&mut studio, &room, &folder);
    until(&mut studio, Studio::can_change_buffer);
    let slow = studio.outputs()[0].pairs()[0].clone();
    studio.act(Command::Output(slow));
    room.wait(4_800);
    studio.look();
    assert_eq!(studio.sample_rate(), 44_100);
    each_is_exact(&mut studio, &folder, first);
}

#[test]
fn a_take_still_says_where_nothing_arrived_on_an_output_with_another_rate() {
    let folder = Folder::new("output-lost");
    let (mut studio, _room, torn) = torn(&folder);
    until(&mut studio, knows);
    assert!(studio.settle());
    let mut next = killed_before(studio, &folder, "next", slow());
    until(&mut next, knows);
    let lost = Some(whole(2, 960 + 480, torn[0].start));
    assert_eq!(missing(&next), [lost]);
    capture_by(&mut next, Command::Capture);
    is_marked(&next, &folder, &torn);
}
