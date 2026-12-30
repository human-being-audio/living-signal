//! Sounds that are too long to be in memory, from real files.

use std::{
    fs::{self, File},
    path::Path,
    time::{Duration, Instant, SystemTime},
};

use headless::Frame;
use project::Onto;
use sound::{Patience, Sound};
use studio::{Command, Gesture, Reading, Rehearsal, Studio, Venue};

use super::{Folder, RATE, START, add, empty, find, q, second, studio};

/// Twenty-four seconds, and 21.8 are the most that is kept in memory.
const LONG: usize = 24 * RATE as usize;

/// A song that has nothing but a long sound, and what is in that.
fn long(folder: &Folder) -> (Studio, Rehearsal, Vec<Frame>) {
    let (path, noise) = folder.noise("Long.wav", 41, LONG);
    let (mut studio, room) = studio(empty());
    add(&mut studio, &path, START);
    assert_eq!(studio.problem(), None);
    assert!(ready(&studio).whole().is_none());
    (studio, room, noise)
}

fn ready(studio: &Studio) -> Sound {
    ready_in(studio, 0)
}

fn ready_in(studio: &Studio, clip: usize) -> Sound {
    let cut = &studio.project().clips[clip].sounds[0];
    match studio.reading(cut) {
        Some(Reading::Ready(sound)) => sound.clone(),
        other => unreachable!("{other:?}"),
    }
}

/// These songs play far faster than anybody hears them, and a busy computer can be slower
/// than that. So give the disk the time that it has in earnest.
fn wait_for(sound: &Sound, from: usize) {
    let began = Instant::now();
    while !sound.has(from..(from + 2 * RATE as usize).min(LONG)) {
        assert!(began.elapsed() < Duration::from_secs(20), "it never came");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The same file with something else in it, which takes just as much room.
fn change(path: &Path, frames: &[Frame], seconds: u64) {
    fs::write(path, sound::write(RATE, frames)).expect("there is room");
    let later = SystemTime::now() + Duration::from_secs(seconds);
    let file = File::options().write(true).open(path).expect("a file");
    file.set_modified(later).expect("its own file");
}

#[test]
fn a_long_sound_is_heard_as_it_is_from_anywhere_in_it() {
    let folder = Folder::new("long");
    let (mut studio, room, noise) = long(&folder);
    let sound = ready(&studio);
    // Beat 40 is 20 seconds in, where nobody has been so far.
    for (beat, from) in [(0, 0), (40, 20 * RATE as usize)] {
        wait_for(&sound, from);
        drop(room.heard());
        studio.act(Command::PlayFrom(q(beat, 1)));
        for passed in 0..3 {
            wait_for(&sound, from + passed * RATE as usize);
            second(&mut studio, &room);
        }
        let heard = room.heard();
        let end = from + 2 * RATE as usize;
        // What starts part way comes in over 64 frames.
        assert!(find(&heard, &noise[from + 64..end]).is_some(), "{beat}");
        studio.act(Command::Stop);
        second(&mut studio, &room);
    }
    assert_eq!((sound.missed(), studio.problem()), (0, None));
}

#[test]
fn a_file_that_changes_is_silent_from_then_on_and_named_until_it_is_back() {
    let folder = Folder::new("long-changed");
    let (mut studio, room, noise) = long(&folder);
    let path = folder.0.join("Long.wav");
    let other: Vec<_> = noise.iter().map(|&[left, right]| [right, left]).collect();
    // Finish the two opening pages before replacing the file. A read
    // failure already known at Play would make this Play a retry.
    until_ready(&ready(&studio), 0, &noise);
    change(&path, &other, 10);
    // Its beginning is in memory. Twenty seconds in nobody has been.
    studio.act(Command::PlayFrom(q(40, 1)));
    let began = Instant::now();
    while studio.problem().is_none() {
        second(&mut studio, &room);
        assert!(began.elapsed() < Duration::from_secs(20), "nobody says it");
    }
    let words = "Sounds are missing: Long: the file has changed since";
    assert_eq!(studio.problem(), Some(words));
    let from = 20 * RATE as usize;
    let heard = room.heard();
    let of_other = &other[from + 64..from + 200];
    assert_eq!(find(&heard, of_other), None, "that isn't the sound");
    studio.act(Command::Stop);

    // It has to be the right one, and not just any.
    studio.act(Command::Play);
    super::read(&mut studio);
    second(&mut studio, &room);
    let words = "Sounds are missing: Long: the file has something else in it now";
    assert_eq!(studio.problem(), Some(words));
    studio.act(Command::Stop);
    second(&mut studio, &room);
    change(&path, &noise, 20);
    studio.act(Command::Play);
    super::read(&mut studio);
    let sound = ready(&studio);
    wait_for(&sound, from);
    drop(room.heard());
    studio.act(Command::PlayFrom(q(40, 1)));
    second(&mut studio, &room);
    second(&mut studio, &room);
    assert_eq!(studio.problem(), None);
    let some = &noise[from + 64..from + RATE as usize];
    assert!(find(&room.heard(), some).is_some());
}

/// If the reader got there before the next Play, that Play is already
/// the retry. The studio has had no turn yet to report the first failure.
#[test]
fn a_replacement_noticed_before_play_is_checked_again_and_stays_silent() {
    let folder = Folder::new("long-before-play");
    let (mut studio, room, noise) = long(&folder);
    let original = ready(&studio);
    until_ready(&original, 0, &noise);
    let other: Vec<_> = noise.iter().map(|&[left, right]| [right, left]).collect();
    change(&folder.0.join("Long.wav"), &other, 10);
    original.want_now(20 * RATE as usize, false);
    let began = Instant::now();
    while original.trouble().is_none() {
        assert!(began.elapsed() < Duration::from_secs(20), "no read failure");
        std::thread::yield_now();
    }
    assert_eq!(
        original.trouble(),
        Some(sound::SoundError::Unreadable(
            std::io::ErrorKind::InvalidData
        ))
    );
    assert_eq!(studio.problem(), None);
    studio.act(Command::PlayFrom(q(40, 1)));
    super::read(&mut studio);
    second(&mut studio, &room);
    let words = "Sounds are missing: Long: the file has something else in it now";
    assert_eq!(studio.problem(), Some(words));
    let heard = room.heard();
    assert_eq!(heard.len(), 48_000);
    for frame in heard {
        assert_eq!(frame, [0.; 2]);
    }
}

#[test]
fn a_disk_that_was_too_slow_is_named_until_the_song_starts_again() {
    let folder = Folder::new("long-late");
    let (mut studio, room, _) = long(&folder);
    wait_for(&ready(&studio), 0);
    studio.act(Command::Play);
    second(&mut studio, &room);
    assert_eq!(studio.problem(), None);
    // As if the audio thread had come here, where nothing is in memory.
    let hears = |from| ready(&studio).read(from, &mut [[0.0; 2]; 100], Patience::None);
    hears(15 * RATE as usize);
    studio.look();
    let words = "The disk was too slow, so there were gaps in: Long";
    assert_eq!(studio.problem(), Some(words));
    // Once somebody has seen it, it isn't said again for every gap.
    studio.act(Command::Dismiss);
    ready(&studio).read(17 * RATE as usize, &mut [[0.0; 2]; 100], Patience::None);
    studio.look();
    assert_eq!(studio.problem(), None);
    studio.act(Command::Stop);
    second(&mut studio, &room);
    wait_for(&ready(&studio), 0);
    studio.act(Command::Play);
    second(&mut studio, &room);
    assert_eq!(studio.problem(), None);
    ready(&studio).read(19 * RATE as usize, &mut [[0.0; 2]; 100], Patience::None);
    studio.look();
    assert_eq!(studio.problem(), Some(words));
}

fn export(studio: &mut Studio, into: &Path) {
    studio.act(Command::Export(into.to_owned()));
    let began = Instant::now();
    while studio.exporting().is_some() {
        assert!(began.elapsed() < Duration::from_secs(60), "it never ends");
        std::thread::sleep(Duration::from_millis(5));
        studio.look();
    }
}

#[test]
fn an_export_has_all_of_a_long_sound() {
    let folder = Folder::new("long-export");
    let (mut studio, _room, noise) = long(&folder);
    let into = folder.0.join("Exports");
    fs::create_dir(&into).expect("a folder");
    export(&mut studio, &into);
    let mix = fs::read(into.join("Empty").join("Mix.wav")).expect("the mix");
    let mix = sound::Recording::read(&mix).expect("a real file").frames;
    assert_eq!(&mix[..LONG], &noise);
}

#[test]
fn an_export_ends_when_a_long_sound_changes_after_it_was_opened() {
    let folder = Folder::new("long-export-changed");
    let (mut studio, _room, noise) = long(&folder);
    let into = folder.0.join("Exports");
    fs::create_dir(&into).expect("a folder");
    let path = folder.0.join("Long.wav");
    change(&path, &noise[..LONG], 10);
    export(&mut studio, &into);
    let words = studio.problem().expect("it has to be said").to_owned();
    assert!(
        words.contains("Long: the file has changed since"),
        "{words}"
    );
    let left: Vec<_> = fs::read_dir(&into).expect("a folder").flatten().collect();
    assert!(left.is_empty(), "half an export is of no use: {left:?}");
}

/// Nobody knows when a slot is launched, so there is no time to ask the disk.
#[test]
fn a_long_sound_in_a_slot_is_ready_before_it_is_launched() {
    let folder = Folder::new("long-slot");
    let (path, noise) = folder.noise("Long.wav", 43, LONG);
    let (mut studio, room) = studio(empty());
    studio.act(Command::Play);
    second(&mut studio, &room);
    add(&mut studio, &path, Onto::Slot { track: 1, row: 0 });
    second(&mut studio, &room);
    let sound = ready(&studio);
    let missed = wait_for_begin(&sound);
    drop(room.heard());
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    for passed in 0..3 {
        // What comes after the beginning, which the disk has a third of a second for.
        wait_for(&sound, passed * RATE as usize);
        second(&mut studio, &room);
    }
    assert!(find(&room.heard(), &noise[..RATE as usize]).is_some());
    assert_eq!(sound.missed(), missed);
}

#[test]
fn a_disk_message_that_somebody_has_seen_is_not_said_again_with_the_next_one() {
    let folder = Folder::new("long-two");
    let (mut studio, _room, _) = long(&folder);
    let (path, _) = folder.noise("Other.wav", 43, LONG);
    let at = q(100, 1);
    add(&mut studio, &path, Onto::At { track: 0, at });
    let sounds: Vec<_> = studio.project().heard_sounds().cloned().collect();
    let names: Vec<_> = sounds.iter().map(|sound| sound.name.as_str()).collect();
    assert_eq!(names, ["Long", "Other"]);
    let readings: Vec<_> = (0..2).map(|clip| ready_in(&studio, clip)).collect();
    let lacks = |which: usize, second: usize| {
        let from = second * RATE as usize;
        readings[which].read(from, &mut [[0.0; 2]; 100], Patience::None);
    };
    let words = "The disk was too slow, so there were gaps in: ";
    lacks(0, 15);
    studio.look();
    assert_eq!(studio.problem(), Some(&*format!("{words}Long")));
    studio.act(Command::Dismiss);
    // Both go on having gaps.
    lacks(0, 17);
    lacks(1, 15);
    studio.look();
    assert_eq!(studio.problem(), Some(&*format!("{words}Other")));
}

/// Look until the beginning is there, without asking for it. Returns how many frames were
/// missed by looking.
fn wait_for_begin(sound: &Sound) -> u64 {
    let started = Instant::now();
    let mut begin = vec![[0.0; 2]; 8_192];
    loop {
        let before = sound.missed();
        sound.read(0, &mut begin, Patience::None);
        if sound.missed() == before {
            return before;
        }
        let is_early = started.elapsed() < Duration::from_secs(20);
        assert!(is_early, "nobody brings it");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Glance never asks for a page. Looking with `has()` here would make
/// the test repair the very gap it is trying to detect.
fn until_ready(file: &Sound, from: usize, expected: &[Frame]) {
    let began = Instant::now();
    let mut block = vec![[0.0; 2]; 9_600];
    loop {
        file.read(from, &mut block, Patience::Glance);
        if block == expected[from..from + block.len()] {
            return;
        }
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "not ready at {from}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn an_edit_of_tempo_alone_moves_the_first_page_of_a_slot() {
    let folder = Folder::new("long-offset");
    let (path, noise) = folder.noise("Long.wav", 812, LONG);
    let (mut first, _) = studio(empty());
    add(&mut first, &path, Onto::Slot { track: 1, row: 0 });
    let saved = folder.0.join("Offset.song");
    first.act(Command::SaveAs(saved.clone()));
    super::read(&mut first);
    let mut score = first.project().clone();
    score.clips[0].sounds[0].offset = q(6, 1);
    project::save(&saved, &score).unwrap();
    drop(first);

    let mut room = Rehearsal::default();
    room.set_buffer(studio::Buffer::Frames256);
    let mut live = Studio::new(empty(), Box::new(room.clone()));
    live.act(Command::Open(saved));
    super::read(&mut live);
    assert_eq!(live.problem(), None);
    let file = ready(&live);
    until_ready(&file, 144_000, &noise);
    live.act(Command::Tempo(q(60, 1)));
    until_ready(&file, 288_000, &noise);
    live.act(Command::Undo);
    live.act(Command::Play);
    for _ in 0..40 {
        room.wait(256);
        live.look();
        if live.now().is_some() {
            break;
        }
    }
    assert!(live.now().is_some(), "{:?}", live.problem());
    let slower = project::TempoPoint {
        at: q(2, 1),
        speed: q(60, 1),
        ramp: false,
    };
    live.act(Command::Edit(project::Edit::Tempo(
        project::TempoEdit::Add(slower),
    )));
    for _ in 0..8 {
        room.wait(256);
        live.look();
    }
    assert_eq!(live.problem(), None);
    until_ready(&file, 192_000, &noise);
    live.act(Command::Perform(Gesture::LaunchSlot { track: 1, row: 0 }));
    for _ in 0..600 {
        room.wait(256);
        live.look();
    }
    assert_eq!(live.problem(), None);
    assert_eq!(file.missed(), 0);
    let heard = room.heard();
    assert!(find(&heard, &noise[192_064..195_000]).is_some());
}
