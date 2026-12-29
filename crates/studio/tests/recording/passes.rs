//! Each pass of a loop by itself.
//!
//! The room hears another voice than the song, which never repeats itself. So each pass has
//! its own samples, and what they should be is known without asking any tape.

#[path = "lanes.rs"]
mod lanes;

use super::{
    BEAT, Command, Edit, Folder, Frame, Path, PathBuf, Project, Quarters, Region, Rehearsal,
    Studio, VOCALS, Vault, beats, noise, read,
    takes::{capture_by, ids, kept, kept_up_to, killed},
    until, vocals,
};
use project::Id;
use std::fs;
use studio::Pass;

/// Half a minute. The song's own noise has another seed.
pub(super) fn voice() -> Vec<Frame> {
    let mut state = 77_u32;
    let mut side = || {
        state = state.wrapping_mul(22_695_477).wrapping_add(1);
        f32::from(u16::try_from(state >> 16).expect("16 bits")) / 65_536.0 - 0.5
    };
    (0..60 * BEAT).map(|_| [side(), side()]).collect()
}

pub(super) fn repeat(studio: &mut Studio) {
    studio.act(Command::Edit(Edit::Loop(Region {
        at: beats(4),
        length: beats(4),
        on: true,
    })));
}

/// Sing the voice from the first beat on for so many tenths of a second. Returns which
/// frame of it was heard on the first of the song.
fn sing_along(studio: &mut Studio, room: &Rehearsal, folder: &Folder, tenths: usize) -> usize {
    // Whatever was heard before.
    drop(room.heard());
    let before = folder.files("vault", "tape");
    studio.act(Command::PlayFrom(beats(0)));
    for (n, block) in voice()
        .as_chunks::<4_800>()
        .0
        .iter()
        .take(tenths)
        .enumerate()
    {
        room.feed(block);
        studio.look();
        // The room is faster than whoever writes the tape.
        let written = 8 * (n * 4_800).saturating_sub(4_800) as u64;
        until(studio, |_| {
            let mut tapes = folder.files("vault", "tape").into_iter();
            let new = tapes.find(|tape| !before.contains(tape));
            new.is_some_and(|new| fs::metadata(new).expect("a tape").len() >= written)
        });
    }
    // The song itself says when it began, in what came out of the speakers. It fades in.
    let (heard, song) = (room.heard(), noise());
    let is_song = |from: &usize| heard[from + 64..from + 128] == song[64..128];
    let first = (0..heard.len() - 128).find(is_song);
    first.expect("it was heard")
}

/// To beat 8, then twice from 4 to 8, and a little of the next.
const TENTHS: usize = 17 * 5 + 3;

pub(super) fn looped(folder: &Folder) -> (Studio, Rehearsal, usize) {
    looped_up_to(folder, u64::MAX)
}

fn looped_up_to(folder: &Folder, most: u64) -> (Studio, Rehearsal, usize) {
    let (mut studio, room) = kept_up_to(folder, most);
    let first = loop_along(&mut studio, &room, folder);
    (studio, room, first)
}

/// Sing along with four passes, and stop.
pub(super) fn loop_along(studio: &mut Studio, room: &Rehearsal, folder: &Folder) -> usize {
    repeat(studio);
    let first = sing_along(studio, room, folder, TENTHS);
    studio.act(Command::Stop);
    super::wait(studio, room, BEAT);
    until(studio, |studio| !passes(studio).is_empty());
    first
}

pub(super) fn passes(studio: &Studio) -> Vec<Pass> {
    let list = studio.takes().list;
    list.first().map_or(vec![], |take| take.passes.clone())
}

fn numbers(studio: &Studio) -> Vec<u64> {
    passes(studio).iter().map(|pass| pass.number).collect()
}

/// From which beat of the run on each pass was heard, where in the song that is, how long
/// it is there, and how much of it was sung.
fn place(pass: u64) -> (usize, Quarters, Quarters, usize) {
    // The last one stops where the song did, after 88 tenths of a second. Its last blocks
    // can still be on their way then.
    let short = Quarters::from_ratio(8, 5).expect("a place");
    let all = [
        (0, beats(0), beats(8), 8 * BEAT),
        (8, beats(4), beats(4), 4 * BEAT),
        (12, beats(4), beats(4), 4 * BEAT),
        (16, beats(4), short, BEAT),
    ];
    all[usize::try_from(pass).expect("one of four")]
}

/// The clip has every frame that was sung in this pass, on its beat.
fn is_exact(studio: &Studio, folder: &Folder, first: usize, pass: u64) {
    let (heard, at, length, frames) = place(pass);
    let (begins, lasts, from, sound) = vocals(studio);
    assert_eq!((begins, lasts), (at, length), "pass {pass}");
    let files = ["vault", "next"].map(|vault| folder.files(vault, "wav"));
    let has_it = |path: &PathBuf| sound::hash(&fs::read(path).expect("a sound")) == sound.hash;
    let path = files.into_iter().flatten().find(has_it).expect("a file");
    let start = first + heard * BEAT;
    let (is, was) = (&read(&path)[from..][..frames], &voice()[start..][..frames]);
    let bits = |frame: &Frame| frame.map(f32::to_bits);
    let wrong = is.iter().zip(was).position(|(a, b)| bits(a) != bits(b));
    assert_eq!(wrong, None, "pass {pass}");
}

fn take(studio: &Studio) -> Id {
    ids(studio)[0]
}

/// Capture each pass by itself, and undo that again.
pub(super) fn each_is_exact(studio: &mut Studio, folder: &Folder, first: usize) {
    let id = take(studio);
    for number in [1, 0, 3, 2] {
        capture_by(
            studio,
            Command::CapturePass {
                take: id,
                pass: number,
            },
        );
        is_exact(studio, folder, first, number);
        assert!(studio.project().comps.is_empty(), "one numbered pass");
        assert_eq!(studio.undo_name(), Some("Capture"));
        studio.act(Command::Undo);
        assert_eq!(studio.project().tracks[VOCALS].placements.len(), 0);
    }
}

#[test]
fn each_pass_of_a_loop_can_be_captured_to_the_sample() {
    let folder = Folder::new("passes");
    let (mut studio, _room, first) = looped(&folder);
    let all = passes(&studio);
    // The newest first, like the takes.
    assert_eq!(numbers(&studio), [3, 2, 1, 0]);
    let are = |what: fn(&Pass) -> bool| all.iter().map(what).collect::<Vec<_>>();
    assert_eq!(are(|pass| pass.is_whole), [false, true, true, true]);
    assert_eq!(are(|pass| pass.is_own), [false, true, false, false]);
    assert_eq!(are(|pass| pass.is_in_song), [false; 4]);
    for pass in &all {
        assert_eq!(pass.length, place(pass.number).2);
        let lasts = [4_000, 2_000, 2_000, 800][usize::try_from(pass.number).unwrap()];
        assert_eq!(pass.lasts.as_millis(), lasts);
        assert_eq!(pass.tracks, ["Vocals"]);
    }
    each_is_exact(&mut studio, &folder, first);
}

#[test]
fn the_take_means_the_last_whole_pass_as_before() {
    let folder = Folder::new("passes-own");
    let (mut studio, _room, first) = looped(&folder);
    let id = take(&studio);
    for command in [Command::Capture, Command::CaptureTake(id)] {
        capture_by(&mut studio, command);
        is_exact(&studio, &folder, first, 2);
        // All of the take has left the list then.
        assert_eq!(ids(&studio), []);
        studio.act(Command::Undo);
        assert_eq!(ids(&studio), [id]);
        assert_eq!(numbers(&studio), [3, 2, 1, 0]);
    }
}

/// Nobody has said anything about the other passes.
#[test]
fn a_take_stays_when_one_of_its_passes_is_captured() {
    let folder = Folder::new("passes-stay");
    let (mut studio, _room, first) = looped(&folder);
    let id = take(&studio);
    let in_song = |studio: &Studio| {
        let all = passes(studio).into_iter();
        let all = all.filter(|pass| pass.is_in_song);
        all.map(|pass| pass.number).collect::<Vec<_>>()
    };
    capture_by(&mut studio, Command::CapturePass { take: id, pass: 1 });
    assert_eq!(ids(&studio), [id]);
    assert_eq!(in_song(&studio), [1]);
    studio.act(Command::Undo);
    assert_eq!(in_song(&studio), Vec::<u64>::new());
    studio.act(Command::Redo);
    assert_eq!(in_song(&studio), [1]);
    // The song is closed with one of them in it. The tape has the others.
    studio.close();
    drop(studio);
    let vault = Vault::open(&folder.at("vault")).unwrap();
    let lost = vault.lost().pop().expect("a record");
    let mut studio = Studio::new(Project::default(), Box::new(Rehearsal::default()));
    studio.resume(lost, vault);
    assert_eq!(studio.problem(), None);
    is_exact(&studio, &folder, first, 1);
    assert_eq!(ids(&studio), [id]);
    assert_eq!(in_song(&studio), [1]);
    let placed = studio.project().tracks[VOCALS].placements[0];
    studio.act(Command::Edit(Edit::Place {
        remove: vec![(VOCALS, placed)],
        add: vec![],
    }));
    each_is_exact(&mut studio, &folder, first);
    studio.act(Command::DiscardTake(id));
    studio.close();
    assert_eq!(folder.files("vault", "tape").len(), 0);
    assert_eq!(folder.files("vault", "take").len(), 0);
}

#[test]
fn passes_outlive_a_program_that_is_killed_after_the_run() {
    let folder = Folder::new("passes-killed");
    let (mut studio, _room, first) = looped(&folder);
    let (id, all) = (take(&studio), passes(&studio));
    assert!(studio.settle());
    let (mut next, _room) = killed(studio, &folder, "next");
    assert_eq!(take(&next), id);
    assert_eq!(passes(&next), all);
    assert!(next.can_capture());
    each_is_exact(&mut next, &folder, first);
    capture_by(&mut next, Command::Capture);
    is_exact(&next, &folder, first, 2);
}

/// The passes can all be captured until the program is gone. The take can be captured after
/// that as well, although nobody could write its passes down.
#[test]
fn a_take_outlives_passes_that_are_too_large() {
    // The same run again has files of the same size.
    let folder = Folder::new("passes-size");
    let (mut studio, _room, _) = looped(&folder);
    assert!(studio.settle());
    let files = folder.files("vault", "take");
    let text = fs::read_to_string(&files[0]).expect("a take");
    let (before, after) = text.split_once("\"passes\":").expect("the passes");
    let (passes_in_it, _) = after.split_once("\"take\":").expect("the take");
    let most = before.len() + after.len() - passes_in_it.len() / 2;
    drop((studio, folder));

    let folder = Folder::new("passes-too-large");
    let (mut studio, _room, first) = looped_up_to(&folder, most as u64);
    let id = take(&studio);
    assert!(studio.settle());
    until(&mut studio, |studio| studio.problem().is_some());
    let told = studio.problem().expect("it says so").to_owned();
    assert!(told.contains("without its passes"), "{told}");
    assert_eq!(numbers(&studio), [3, 2, 1, 0]);
    for pass in [1, 0, 3] {
        studio.act(Command::CapturePass { take: id, pass });
        until(&mut studio, |studio| {
            !studio.project().tracks[VOCALS].placements.is_empty()
        });
        is_exact(&studio, &folder, first, pass);
        studio.act(Command::Undo);
    }
    assert!(studio.settle());
    let (mut next, _room) = killed(studio, &folder, "next");
    assert_eq!((take(&next), numbers(&next)), (id, vec![]));
    capture_by(&mut next, Command::CaptureTake(id));
    is_exact(&next, &folder, first, 2);
}

/// It was written down before the next run began, and stays as it is.
#[test]
fn an_older_take_keeps_its_passes() {
    let folder = Folder::new("passes-older");
    let (mut studio, room, first) = looped(&folder);
    let id = take(&studio);
    // Stop on the first pass after that.
    sing_along(&mut studio, &room, &folder, 5 * 5);
    studio.act(Command::Stop);
    super::wait(&mut studio, &room, BEAT);
    until(&mut studio, |studio| {
        ids(studio).len() == 2 && !passes(studio).is_empty()
    });
    assert_eq!(numbers(&studio), [0]);
    let newest = take(&studio);
    studio.act(Command::DiscardTake(newest));
    assert_eq!(take(&studio), id);
    each_is_exact(&mut studio, &folder, first);
}

#[test]
fn a_run_without_a_loop_has_no_passes() {
    let folder = Folder::new("passes-none");
    let (mut studio, room) = kept(&folder);
    sing_along(&mut studio, &room, &folder, 5 * 5);
    studio.act(Command::Stop);
    super::wait(&mut studio, &room, BEAT);
    assert!(studio.settle());
    let list = studio.takes().list;
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].passes, []);
    let id = list[0].id;
    let before = studio.project().clone();
    studio.act(Command::CapturePass { take: id, pass: 0 });
    assert!(!studio.is_capturing() && *studio.project() == before);
}

/// As with whole takes. Undo of the first makes room for the second.
#[test]
fn a_pass_does_not_replace_another_that_was_captured() {
    let folder = Folder::new("passes-both");
    let (mut studio, room, first) = looped(&folder);
    let take = take(&studio);
    capture_by(&mut studio, Command::CapturePass { take, pass: 1 });
    studio.act(Command::CapturePass { take, pass: 2 });
    super::wait(&mut studio, &room, BEAT);
    until(&mut studio, |studio| !studio.is_capturing());
    let said = studio.problem().expect("it says why");
    assert!(said.contains("overlapping"), "{said}");
    is_exact(&studio, &folder, first, 1);
    studio.act(Command::Dismiss);
    studio.act(Command::Undo);
    capture_by(&mut studio, Command::CapturePass { take, pass: 2 });
    is_exact(&studio, &folder, first, 2);
}

/// Sing on without looking whether that is written down.
fn sing_on(studio: &mut Studio, room: &Rehearsal, from: usize, to: usize) {
    let voice = voice();
    for block in &voice.as_chunks::<4_800>().0[from..to] {
        room.feed(block);
        studio.look();
        // About as long as whoever writes the tape has to have.
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn passes_come_back_with_the_track_that_they_need() {
    for restart in [false, true] {
        let folder = Folder::new("passes-removed");
        let (mut studio, mut room) = kept(&folder);
        repeat(&mut studio);
        // The track goes in the middle of the last one.
        let first = sing_along(&mut studio, &room, &folder, 14 * 5);
        studio.act(Command::Edit(Edit::RemoveTrack(VOCALS)));
        sing_on(&mut studio, &room, 14 * 5, TENTHS);
        studio.act(Command::Stop);
        super::wait(&mut studio, &room, BEAT);
        until(&mut studio, |studio| !passes(studio).is_empty());
        if restart {
            assert!(studio.settle());
            (studio, room) = killed(studio, &folder, "next");
        }
        let (id, before) = (take(&studio), studio.project().clone());
        studio.act(Command::CapturePass { take: id, pass: 1 });
        super::wait(&mut studio, &room, BEAT);
        let said = studio.problem().expect("it says why");
        assert!(said.contains("Undo"), "{said}");
        assert_eq!(*studio.project(), before);
        studio.act(Command::Dismiss);
        studio.act(Command::Undo);
        for pass in [0, 1] {
            capture_by(&mut studio, Command::CapturePass { take: id, pass });
            is_exact(&studio, &folder, first, pass);
            studio.act(Command::Undo);
        }
    }
}

/// Another input makes another tape. The last whole pass has nothing of the first one.
#[test]
fn every_tape_of_the_run_stays_for_its_passes() {
    let folder = Folder::new("passes-tapes");
    let (mut studio, room, first) = {
        let (mut studio, room) = kept(&folder);
        repeat(&mut studio);
        let first = sing_along(&mut studio, &room, &folder, 11 * 5);
        let other = studio.choices()[5].clone();
        studio.act(Command::Listen {
            track: VOCALS,
            choice: Some(other),
        });
        sing_on(&mut studio, &room, 11 * 5, 22 * 5);
        (studio, room, first)
    };
    studio.act(Command::Stop);
    super::wait(&mut studio, &room, BEAT);
    until(&mut studio, |studio| !passes(studio).is_empty());
    let mut studio = {
        studio.close();
        drop(studio);
        let vault = Vault::open(Path::new(&folder.at("vault"))).unwrap();
        let lost = vault.lost().pop().expect("a record");
        let mut studio = Studio::new(Project::default(), Box::new(Rehearsal::default()));
        studio.resume(lost, vault);
        studio
    };
    assert_eq!(folder.files("vault", "tape").len(), 2);
    let id = take(&studio);
    capture_by(&mut studio, Command::CapturePass { take: id, pass: 0 });
    is_exact(&studio, &folder, first, 0);
}

/// Change the input during pass 1. From pass 2 on, only the
/// second microphone can be heard. Wait for each tape to catch up.
fn switched(studio: &mut Studio, room: &Rehearsal, folder: &Folder) -> (PathBuf, u64) {
    repeat(studio);
    let _first = sing_along(studio, room, folder, 55);
    let old = folder
        .files("vault", "tape")
        .pop()
        .expect("first input wrote a tape");
    let size = fs::metadata(&old).expect("a tape").len();
    assert!(size > 8 * BEAT as u64 * 8);
    let other = studio.choices()[5].clone();
    let bytes = if other.is_stereo { 8 } else { 4 };
    studio.act(Command::Listen {
        track: VOCALS,
        choice: Some(other),
    });
    for (i, block) in voice().as_chunks::<4_800>().0[55..110].iter().enumerate() {
        room.feed(block);
        studio.look();
        let written = bytes * (i * 4_800).saturating_sub(4_800) as u64;
        until(studio, |_| {
            let mut tapes = folder.files("vault", "tape").into_iter();
            let new = tapes.find(|tape| tape != &old);
            new.is_some_and(|path| fs::metadata(path).expect("second tape").len() >= written)
        });
    }
    assert_eq!(folder.files("vault", "tape").len(), 2);
    (old, size)
}

/// With the original recovery directory, so closing the song
/// actually retires unclaimed recordings.
fn recover_both(folder: &Folder, old: &Path, size: u64) -> Studio {
    let vault = Vault::open(&folder.at("vault")).expect("vault");
    let lost = vault.lost().pop().expect("a record");
    let mut studio = Studio::new(Project::default(), Box::new(Rehearsal::default()));
    studio.resume(lost, vault);
    assert_eq!(studio.problem(), None);
    assert_eq!(folder.files("vault", "tape").len(), 2);
    assert!(fs::metadata(old).expect("the first tape").len() >= size);
    studio
}

#[test]
fn the_first_input_survives_even_when_the_pass_list_fills_up() {
    let folder = Folder::new("passes-tapes-full");
    let room = Rehearsal::default();
    // A long but valid label fills the real allowance in just four passes.
    let mut song = Project {
        tracks: vec![project::Track::default(), project::Track::default()].into(),
        ..Project::default()
    };
    song.tracks[VOCALS].name = "x".repeat(4 * 1024 * 1024);
    let song = Project::from_text(&song.to_text()).unwrap();
    let mut studio = Studio::new(song, Box::new(room.clone()));
    studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
    super::sing(&mut studio, &folder);
    super::listen(&mut studio, VOCALS);
    let (old, size) = switched(&mut studio, &room, &folder);
    studio.act(Command::Stop);
    super::wait(&mut studio, &room, BEAT);
    until(&mut studio, |s| !passes(s).is_empty());
    assert_eq!(numbers(&studio), [4, 3, 2]);
    assert!(studio.settle());
    assert!(old.is_file(), "dropped the only tape from the first input");
    studio.close();
    drop(studio);
    let mut studio = recover_both(&folder, &old, size);
    assert_eq!(numbers(&studio), [4, 3, 2]);
    let id = take(&studio);
    studio.act(Command::DiscardTake(id));
    studio.act(Command::Undo);
    assert_eq!(ids(&studio), [id]);
    assert!(old.is_file());
    studio.act(Command::DiscardTake(id));
    studio.close();
    assert_eq!(folder.files("vault", "tape").len(), 0);
}

#[test]
fn the_first_input_survives_a_checkpoint_of_a_later_pass() {
    let folder = Folder::new("passes-checkpoint");
    let (mut studio, room) = kept(&folder);
    let (old, size) = switched(&mut studio, &room, &folder);
    assert!(studio.settle());
    drop(studio);
    let mut studio = recover_both(&folder, &old, size);
    // Only the default pass is in a running checkpoint.
    assert_eq!(passes(&studio).len(), 0);
    assert!(studio.can_capture());
    studio.close();
    drop(studio);
    assert!(
        old.is_file(),
        "the resumed take lost the first tape on close"
    );
    let mut studio = recover_both(&folder, &old, size);
    let id = take(&studio);
    studio.act(Command::DiscardTake(id));
    studio.close();
    assert_eq!(folder.files("vault", "tape").len(), 0);
}

#[test]
fn recording_alone_keeps_each_pass_of_a_variable_rhythm_with_the_right_tape() {
    let folder = Folder::new("chance-passes");
    let room = Rehearsal::default();
    let note = project::Note {
        at: beats(1),
        length: beats(1),
        key: 36,
        number: 17,
        chance: 600,
        ..project::Note::default()
    };
    let rhythm = project::Clip {
        length: beats(4),
        notes: vec![note],
        ..project::Clip::default()
    };
    let drums = project::Track {
        name: "Drums".into(),
        placements: vec![project::Placement {
            id: Id::numbered(42),
            at: beats(4),
            length: beats(4),
            ..project::Placement::default()
        }],
        devices: vec![project::Device::new("kick", project::Settings::new())],
        ..project::Track::default()
    };
    let project = Project {
        tracks: vec![project::Track::default(), project::Track::default(), drums].into(),
        clips: vec![rhythm].into(),
        ..Project::default()
    };
    let mut studio = Studio::new(project, Box::new(room.clone()));
    studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
    super::sing(&mut studio, &folder);
    super::listen(&mut studio, VOCALS);
    let first = loop_along(&mut studio, &room, &folder);
    let id = take(&studio);
    let hit = |s: &Studio| {
        let song = s.project();
        let p = song.tracks[2]
            .placements
            .iter()
            .find(|p| p.at <= beats(5) && p.at.plus(p.length).unwrap() > beats(5));
        p.and_then(|p| song.clips[p.clip as usize].notes.first())
            .map(|n| (n.key, n.chance))
    };
    // Visits 0, 1 and 2 draw 368, 766 and 562.
    for pass in [0, 1, 2] {
        capture_by(&mut studio, Command::CapturePass { take: id, pass });
        is_exact(&studio, &folder, first, pass);
        assert_eq!(hit(&studio), (pass != 1).then_some((36, 1000)));
        studio.act(Command::Undo);
        assert_eq!(hit(&studio), Some((36, 600)));
    }
    capture_by(&mut studio, Command::Capture);
    is_exact(&studio, &folder, first, 2);
    assert_eq!(hit(&studio), Some((36, 1000)));
    assert_eq!(studio.project().comps.len(), 1);
}
