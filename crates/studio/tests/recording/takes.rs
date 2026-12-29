//! Every finished take is kept until somebody captures or discards it.
//!
//! What should be heard comes from the noise that the room was given, never from a tape.

use super::{
    BEAT, Command, Duration, Edit, Folder, Path, Project, RIGHT, Rehearsal, SONG, Studio, Track,
    VOCALS, Vault, Venue, beats, fs, listen, read, silent, sing, until, vocals, wait, wrong,
};
use project::{Id, KeptTake, Unsaved};
use studio::Takes;

/// Where each of three runs starts. Five beats later it stops.
pub(super) const STARTS: [u32; 3] = [4, 8, 12];

pub(super) fn run(studio: &mut Studio, room: &Rehearsal, folder: &Folder, from: u32) {
    begin(studio, room, folder, from, 5);
    studio.act(Command::Stop);
    wait(studio, room, BEAT);
}

/// Sing for some beats. The room is faster than whoever writes the tape, who looks at the
/// clock on the wall and has only so much room for what comes in meanwhile. An earlier tape
/// goes on for a moment, so ask the disk about this one.
pub(super) fn begin(
    studio: &mut Studio,
    room: &Rehearsal,
    folder: &Folder,
    from: u32,
    length: usize,
) {
    let before = folder.files("vault", "tape");
    studio.act(Command::PlayFrom(beats(from)));
    let tape = std::cell::OnceCell::new();
    until(studio, |_| {
        let mut tapes = folder.files("vault", "tape").into_iter();
        let new = tapes.find(|tape| !before.contains(tape));
        new.is_some_and(|new| tape.set(new).is_ok())
    });
    let tape = tape.get().expect("a new one");
    for beat in 1..=length {
        wait(studio, room, BEAT);
        // Two channels of four bytes. The last block can still be on its way.
        let written = 8 * (beat * BEAT - 4_800) as u64;
        until(studio, |_| {
            fs::metadata(tape).expect("a tape").len() >= written
        });
    }
}

/// Ready to record. As in the program, there is somewhere to keep things before anything
/// is opened.
pub(super) fn kept(folder: &Folder) -> (Studio, Rehearsal) {
    kept_up_to(folder, u64::MAX)
}

/// The same with no file larger than this in the recovery folder.
pub(super) fn kept_up_to(folder: &Folder, most: u64) -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    (kept_in(folder, most, room.clone()), room)
}

pub(super) fn kept_in(folder: &Folder, most: u64, venue: impl Venue + 'static) -> Studio {
    let mut studio = silent(venue);
    let vault = Vault::open(&folder.at("vault")).expect("a recovery folder");
    studio.keep_in(vault.with_files_up_to(most));
    sing(&mut studio, folder);
    listen(&mut studio, VOCALS);
    studio
}

/// Three runs, and nobody has captured any.
pub(super) fn three(folder: &Folder) -> (Studio, Rehearsal) {
    let (mut studio, room) = kept(folder);
    for from in STARTS {
        run(&mut studio, &room, folder, from);
    }
    (studio, room)
}

pub(super) fn ids(studio: &Studio) -> Vec<Id> {
    studio.takes().list.iter().map(|take| take.id).collect()
}

/// Give a command that captures something, and wait until it is in the song.
pub(super) fn capture_by(studio: &mut Studio, command: Command) {
    let before = studio.project().clone();
    studio.act(command);
    until(studio, |studio| {
        assert_eq!(studio.problem(), None);
        *studio.project() != before
    });
}

/// The beats from here on are what the room played then. The first 64 frames fade in, and
/// the last block can still be on its way when the song stops.
pub(super) fn is_exact(studio: &Studio, folder: &Folder, from: u32) {
    let (at, _, first, sound) = vocals(studio);
    assert_eq!(at, beats(from));
    // After a restart new files go beside the new record, and Save puts them beside the song.
    let files = ["vault", "next", "Sounds"].map(|place| folder.files(place, "wav"));
    let is_it =
        |path: &std::path::PathBuf| sound::hash(&fs::read(path).expect("a sound")) == sound.hash;
    let path = files
        .into_iter()
        .flatten()
        .find(is_it)
        .expect("a file for it");
    let from = from as usize * BEAT;
    let heard = read(&path);
    let frames = from + 64..from + 5 * BEAT - 4_800;
    assert_eq!(wrong(&heard, first + 64, frames), RIGHT);
}

/// Capture each of the takes that began here, the newest first, and undo that again. They
/// are all there afterwards.
pub(super) fn each_can_be_captured(studio: &mut Studio, folder: &Folder, starts: &[u32]) {
    let ids = ids(studio);
    assert_eq!(ids.len(), starts.len());
    for (id, &from) in ids.into_iter().zip(starts.iter().rev()) {
        capture_by(studio, Command::CaptureTake(id));
        is_exact(studio, folder, from);
        assert_eq!(studio.undo_name(), Some("Capture"));
        // It is one step.
        studio.act(Command::Undo);
        assert_eq!(studio.project().tracks[VOCALS].placements.len(), 0);
    }
    assert_eq!(
        self::ids(studio).len(),
        starts.len(),
        "nobody has discarded any"
    );
}

/// Start again with the record that is on disk at this moment, as if the program had been
/// killed. It gets no chance to tidy up or to write another. The room is faster than the
/// clock on the wall, so only the tapes get the time that they would have had.
pub(super) fn killed(studio: Studio, folder: &Folder, name: &str) -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    let studio = killed_before(studio, folder, name, room.clone());
    (studio, room)
}

/// The same on a computer that can have another output by then.
pub(super) fn killed_before(
    studio: Studio,
    folder: &Folder,
    name: &str,
    venue: impl Venue + 'static,
) -> Studio {
    let vault = snapshot(folder, name);
    drop(studio);
    let lost = vault.lost().pop().expect("a record");
    let mut studio = Studio::new(Project::default(), Box::new(venue));
    studio.resume(lost, vault);
    assert_eq!(studio.problem(), None);
    studio
}

/// A copy of what is kept. The recordings stay where they are. A record is replaced in one
/// step, so whatever it names has to be there after it was read.
fn snapshot(folder: &Folder, name: &str) -> Vault {
    let to = folder.at(name);
    fs::create_dir_all(&to).expect("there is room");
    for ending in ["kept", "take"] {
        for path in folder.files("vault", ending) {
            let name = path.file_name().expect("a file");
            fs::copy(&path, to.join(name)).expect("still there");
        }
    }
    Vault::open(&to).expect("a recovery folder")
}

#[test]
fn three_runs_leave_three_takes_and_each_can_be_captured() {
    let folder = Folder::new("three");
    let clock = || {
        let now = std::time::SystemTime::now();
        now.duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    };
    let began = clock();
    let (mut studio, _room) = three(&folder);
    // At least two channels of four bytes for five beats, once they have been written.
    let is_whole = |bytes| bytes >= 8 * 5 * BEAT as u64;
    until(&mut studio, |studio| {
        studio.takes().list.iter().all(|take| is_whole(take.bytes))
    });
    let Takes { list, bytes } = studio.takes();
    assert_eq!(list.len(), 3);
    assert!(list[0].is_newest && !list[1].is_newest && !list[2].is_newest);
    let played: Vec<_> = list.iter().map(|take| u128::from(take.played)).collect();
    assert!(played.is_sorted_by(|a, b| a >= b), "{played:?}");
    assert!(played[2] >= began && played[0] <= clock());
    for take in &list {
        // Recordings fill whole bars.
        assert_eq!(take.length, beats(8));
        assert_eq!(take.lasts, Duration::from_secs(4));
        assert_eq!(take.tracks, ["Vocals"]);
        assert!(is_whole(take.bytes), "{take:?}");
    }
    assert_eq!(bytes, list.iter().map(|take| take.bytes).sum::<u64>());
    assert_eq!(folder.files("vault", "tape").len(), 3);
    each_can_be_captured(&mut studio, &folder, &STARTS);
    // They go when nobody wants them.
    studio.act(Command::DiscardTakes);
    studio.close();
    assert_eq!(folder.files("vault", "tape").len(), 0);
    assert_eq!(folder.files("vault", "take").len(), 0);
}

#[test]
fn capture_still_means_the_newest_and_only_that_one() {
    let folder = Folder::new("newest");
    let (mut studio, room) = three(&folder);
    let all = ids(&studio);
    capture_by(&mut studio, Command::Capture);
    is_exact(&studio, &folder, STARTS[2]);
    // Somebody who never looks at the list presses it twice, and nothing else comes in.
    assert!(!studio.can_capture());
    let song = studio.project().clone();
    studio.act(Command::Capture);
    wait(&mut studio, &room, BEAT);
    assert_eq!(*studio.project(), song);
    assert_eq!(ids(&studio), all[1..]);
    // A run in which nobody plays or sings anything changes nothing about them.
    studio.act(Command::Listen {
        track: VOCALS,
        choice: None,
    });
    studio.act(Command::Play);
    wait(&mut studio, &room, 5 * BEAT);
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    assert_eq!(ids(&studio), all[1..]);
}

#[test]
fn takes_outlive_a_program_that_is_killed_between_runs() {
    let folder = Folder::new("between");
    let (mut studio, _room) = three(&folder);
    assert!(studio.settle());
    let before = studio.takes().list;
    let (mut next, room) = killed(studio, &folder, "next");
    let mut after = next.takes().list;
    assert_eq!(room.open_inputs(), 0, "nobody has asked for that again");
    assert!(next.can_capture());
    // Only the files that they are in can have changed.
    for (after, before) in after.iter_mut().zip(&before) {
        after.bytes = before.bytes;
    }
    assert_eq!(after, before);
    each_can_be_captured(&mut next, &folder, &STARTS);
}

#[test]
fn takes_outlive_a_program_that_is_killed_during_a_run() {
    let folder = Folder::new("during");
    let (mut studio, room) = three(&folder);
    let before = ids(&studio);
    // The show tells what it has after each four beats.
    begin(&mut studio, &room, &folder, 0, 6);
    assert!(studio.settle());
    let (mut next, _room) = killed(studio, &folder, "next");
    let after = ids(&next);
    assert_eq!(after[1..], before);
    assert!(next.can_capture());
    capture_by(&mut next, Command::Capture);
    assert_eq!(vocals(&next).0, beats(0));
    next.act(Command::Undo);
    assert_eq!(ids(&next), after);
    next.act(Command::DiscardTake(after[0]));
    each_can_be_captured(&mut next, &folder, &STARTS);
}

/// The takes that a record names, and whether there is one in the record itself.
fn named(record: &Path) -> (Vec<String>, bool) {
    let text = fs::read_to_string(record).expect("it is replaced in one step");
    let record: serde_json::Value = serde_json::from_str(&text).expect("it is never half");
    let takes = record["takes"].as_array().into_iter().flatten();
    let ids = takes.map(|take| take["id"].as_str().expect("an id").to_owned());
    (ids.collect(), !record["take"].is_null())
}

/// Look at the disk all the time, while takes come and one is captured. The program could
/// be killed at any of these moments.
#[test]
fn a_finished_take_is_on_disk_at_every_moment() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

    let folder = Folder::new("moments");
    let (mut studio, room) = kept(&folder);
    run(&mut studio, &room, &folder, 0);
    assert!(studio.settle());
    let record = folder.files("vault", "kept").pop().unwrap();
    let (least, is_over) = (AtomicUsize::new(1), AtomicBool::new(false));
    std::thread::scope(|scope| {
        let looks = scope.spawn(|| {
            let mut looks = 0;
            while !is_over.load(SeqCst) {
                let expected = least.load(SeqCst);
                let (ids, has_own) = named(&record);
                assert!(ids.len() + usize::from(has_own) >= expected);
                for id in ids {
                    let file = folder.at("vault").join(format!("{id}.take"));
                    if let Ok(text) = fs::read_to_string(file) {
                        let take: serde_json::Value = serde_json::from_str(&text).unwrap();
                        assert_eq!(take["id"], id);
                    } else {
                        // Only a newer record can have let it go.
                        assert!(!named(&record).0.contains(&id), "{id} is lost");
                    }
                }
                looks += 1;
            }
            looks
        });
        for (count, from) in (2..).zip(STARTS) {
            run(&mut studio, &room, &folder, from);
            assert!(studio.settle());
            least.store(count, SeqCst);
        }
        least.store(3, SeqCst);
        let oldest = ids(&studio)[3];
        capture_by(&mut studio, Command::CaptureTake(oldest));
        assert!(studio.settle());
        is_over.store(true, SeqCst);
        assert!(looks.join().expect("every look was fine") > 3);
    });
}

#[test]
fn a_discarded_take_comes_back_with_undo_until_the_song_is_closed() {
    let folder = Folder::new("discard");
    let (mut studio, _room) = three(&folder);
    let all = ids(&studio);
    let song = studio.project().clone();
    studio.act(Command::DiscardTake(all[1]));
    assert_eq!(ids(&studio), [all[0], all[2]]);
    assert_eq!(studio.undo_name(), Some("Discard take"));
    assert_eq!(*studio.project(), song);
    studio.act(Command::Undo);
    assert_eq!(ids(&studio), all);
    studio.act(Command::Redo);
    assert_eq!(ids(&studio), [all[0], all[2]]);
    // `Capture` doesn't go on to an older one.
    studio.act(Command::DiscardTake(all[0]));
    assert!(!studio.can_capture());
    studio.act(Command::Undo);
    assert!(studio.can_capture());
    // All of them are one step.
    studio.act(Command::DiscardTakes);
    assert_eq!(studio.undo_name(), Some("Discard takes"));
    assert_eq!(ids(&studio), []);
    studio.act(Command::Undo);
    assert_eq!(ids(&studio), [all[0], all[2]]);
    studio.act(Command::Redo);
    // They still take room, and are still there after a crash.
    assert!(studio.settle());
    assert_eq!(folder.files("vault", "tape").len(), 3);
    assert!(studio.takes().bytes > 0);
    let left = snapshot(&folder, "next").lost().pop().unwrap();
    let left = left.read().unwrap();
    assert_eq!(left.taken.map(|taken| taken.id), Some(all[0]));
    let older: Vec<_> = left.takes.iter().map(|take| take.label.id).collect();
    assert_eq!(older, all[1..]);
    studio.close();
    for ending in ["tape", "moments", "take"] {
        assert_eq!(folder.files("vault", ending).len(), 0, "{ending}");
    }
}

#[test]
fn a_step_that_was_undone_does_not_discard_anything_later() {
    let folder = Folder::new("undone");
    let (mut studio, _room) = three(&folder);
    let all = ids(&studio);
    studio.act(Command::DiscardTakes);
    studio.act(Command::Undo);
    // This ends what could be done again.
    studio.act(Command::Edit(Edit::AddTrack));
    studio.act(Command::Redo);
    assert_eq!(ids(&studio), all);
    // And what can no longer be undone stays discarded.
    studio.act(Command::DiscardTake(all[2]));
    for at in 0..=project::History::STEPS {
        let microseconds = i64::try_from(at + 1).unwrap();
        studio.act(Command::Nudge {
            track: SONG,
            microseconds,
        });
    }
    for _ in 0..=project::History::STEPS {
        studio.act(Command::Undo);
    }
    assert_eq!(ids(&studio), all[..2]);
    studio.close();
    assert_eq!(folder.files("vault", "tape").len(), 2);
}

/// What one run leaves on disk, made into two takes with one tape.
pub(super) fn sharing(folder: &Folder) -> (Studio, [Id; 2]) {
    let (mut studio, room) = kept(folder);
    run(&mut studio, &room, folder, STARTS[0]);
    studio.close();
    drop(studio);
    let vault = Vault::open(&folder.at("vault")).expect("a recovery folder");
    let lost = vault.lost().pop().expect("a record");
    let work = lost.read().expect("a good one");
    let (take, taken) = (
        work.take.clone().expect("a take"),
        work.taken.expect("its id"),
    );
    let shared = [Id::new(), Id::new()].map(|id| {
        vault
            .keep_take(id, &work.project, &take)
            .expect("there is room");
        let label = project::Label {
            id,
            played: taken.played,
            ran: taken.ran,
            length: beats(8),
            milliseconds: 4_000,
            tracks: vec![],
            tapes: work.tapes.keys().map(|&tape| Id::numbered(tape)).collect(),
            borrowed: [].into(),
            lost: None,
            refused: None,
            captured: None,
            passes: vec![],
        };
        vault.kept_take(label)
    });
    let both = shared.clone().map(|take: KeptTake| take.label.id);
    lost.discard();
    let room = Rehearsal::default();
    let mut studio = Studio::new(Project::default(), Box::new(room));
    studio
        .recover(Unsaved {
            take: None,
            taken: None,
            takes: shared.to_vec(),
            ..work
        })
        .expect("fresh studio");
    studio.keep_in(vault);
    assert_eq!(folder.files("vault", "tape").len(), 1);
    (studio, both)
}

#[test]
fn a_tape_that_two_takes_share_stays_while_either_needs_it() {
    for discard_first in [false, true] {
        let folder = Folder::new("shared");
        let (mut studio, [one, other]) = sharing(&folder);
        let Takes { list, bytes } = studio.takes();
        // It is on disk once.
        assert!(bytes < list[0].bytes + list[1].bytes);
        if discard_first {
            studio.act(Command::DiscardTake(one));
        }
        capture_by(&mut studio, Command::CaptureTake(other));
        is_exact(&studio, &folder, STARTS[0]);
        studio.act(Command::Undo);
        studio.settle();
        assert_eq!(folder.files("vault", "tape").len(), 1);
        if discard_first {
            studio.act(Command::Redo);
        } else {
            capture_by(&mut studio, Command::CaptureTake(one));
            // Both have the same sound, and only one of them is in the song.
            assert_eq!(ids(&studio), [other]);
            studio.act(Command::DiscardTake(other));
        }
        is_exact(&studio, &folder, STARTS[0]);
        studio.settle();
        // Either can still want it, if that takes an Undo.
        assert_eq!(folder.files("vault", "tape").len(), 1);
        studio.close();
        assert_eq!(folder.files("vault", "tape").len(), 0);
        assert_eq!(folder.files("vault", "take").len(), 0);
    }
}

/// An older take was played on an older version of the song.
#[test]
fn a_take_that_no_longer_fits_says_why_and_stays() {
    for restart in [false, true] {
        let folder = Folder::new("fits");
        let (mut studio, mut room) = three(&folder);
        let all = ids(&studio);
        // The newest goes in, and lies over the end of the one before it.
        capture_by(&mut studio, Command::Capture);
        if restart {
            assert!(studio.settle());
            (studio, room) = killed(studio, &folder, "next");
        }
        studio.act(Command::CaptureTake(all[1]));
        wait(&mut studio, &room, BEAT);
        until(&mut studio, |studio| !studio.is_capturing());
        let said = studio.problem().expect("it says why");
        assert!(said.contains("overlapping"), "{said}");
        assert_eq!(ids(&studio), all[1..]);
        is_exact(&studio, &folder, STARTS[2]);
        // The one before that is out of its way.
        studio.act(Command::Dismiss);
        // Undo leads back to a song that it fits.
        studio.act(Command::Undo);
        assert_eq!(studio.project().tracks[VOCALS].placements.len(), 0);
        capture_by(&mut studio, Command::CaptureTake(all[1]));
        is_exact(&studio, &folder, STARTS[1]);
        assert_eq!(ids(&studio), [all[0], all[2]]);
    }
}

#[test]
fn an_older_take_comes_back_with_the_track_that_it_needs() {
    for restart in [false, true] {
        let folder = Folder::new("removed-older");
        let (mut studio, mut room) = three(&folder);
        let all = ids(&studio);
        studio.act(Command::Edit(Edit::RemoveTrack(VOCALS)));
        if restart {
            assert!(studio.settle());
            (studio, room) = killed(studio, &folder, "next");
        }
        studio.act(Command::CaptureTake(all[2]));
        wait(&mut studio, &room, BEAT);
        let said = studio.problem().expect("it says why");
        assert!(said.contains("Undo"), "{said}");
        assert_eq!(ids(&studio), all);
        studio.act(Command::Dismiss);
        studio.act(Command::Undo);
        capture_by(&mut studio, Command::CaptureTake(all[2]));
        is_exact(&studio, &folder, STARTS[0]);
    }
}

/// Nothing new can go into this folder until this is gone, just as if the disk were full.
#[cfg(unix)]
struct Full(std::path::PathBuf);

#[cfg(unix)]
impl Full {
    fn allow(folder: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;

        let mode = fs::Permissions::from_mode(mode);
        fs::set_permissions(folder, mode).expect("its own folder");
    }

    fn new(folder: std::path::PathBuf) -> Self {
        Self::allow(&folder, 0o500);
        Self(folder)
    }
}

#[cfg(unix)]
impl Drop for Full {
    fn drop(&mut self) {
        Self::allow(&self.0, 0o700);
    }
}

#[cfg(unix)]
#[test]
fn no_take_goes_when_nothing_can_be_written() {
    let folder = Folder::new("full");
    let (mut studio, room) = three(&folder);
    assert!(studio.settle());
    let all = ids(&studio);
    let full = Full::new(folder.at("vault"));
    studio.act(Command::CaptureTake(all[2]));
    until(&mut studio, |studio| !studio.is_capturing());
    studio.act(Command::DiscardTake(all[1]));
    assert!(!studio.settle());
    assert!(studio.problems().any(|why| why.contains("kept")));
    wait(&mut studio, &room, BEAT);
    assert_eq!(ids(&studio), [all[0], all[2]]);
    assert_eq!(folder.files("vault", "tape").len(), 3);
    drop(full);
    let (mut next, _room) = killed(studio, &folder, "next");
    each_can_be_captured(&mut next, &folder, &STARTS);
}

#[test]
fn older_takes_stay_with_their_song_when_another_is_opened() {
    let folder = Folder::new("leaving");
    let other = folder.at("Other.song");
    let another = Project {
        tracks: vec![Track::default()].into(),
        ..Project::default()
    };
    project::save(&other, &another).unwrap();
    are_left(&folder, &Command::Open(other.clone()), Some(&other));
}

#[test]
fn older_takes_stay_with_their_song_when_a_new_one_begins() {
    are_left(&Folder::new("beginning"), &Command::New, None);
}

/// Go on with another song while two older takes wait.
fn are_left(folder: &Folder, leave: &Command, to: Option<&Path>) {
    let (mut studio, _room) = three(folder);
    let path = folder.at("Sung.song");
    let all = ids(&studio);
    studio.act(leave.clone());
    assert_eq!(studio.problem(), Some("Capture your take first"));
    studio.act(Command::Dismiss);
    capture_by(&mut studio, Command::Capture);
    studio.act(Command::SaveAs(path.clone()));
    until(&mut studio, |studio| !studio.is_unsaved());
    studio.act(leave.clone());
    assert_eq!(studio.path(), to, "{:?}", studio.problem());
    assert_eq!(ids(&studio), []);
    assert_eq!(studio.takes().bytes, 0);
    studio.act(Command::Edit(Edit::AddTrack));
    studio.close();
    drop(studio);
    // Its own record is still there, with what it needs.
    let vault = Vault::open(&folder.at("vault")).expect("it is there");
    let mut lost = vault.lost();
    lost.retain(|lost| lost.read().expect("it is whole").path.as_ref() == Some(&path));
    let mut next = Studio::new(Project::default(), Box::new(Rehearsal::default()));
    next.resume(lost.pop().expect("it was left behind"), vault);
    assert_eq!(next.path(), Some(path.as_path()));
    assert_eq!(ids(&next), all[1..]);
    capture_by(&mut next, Command::CaptureTake(all[2]));
}
