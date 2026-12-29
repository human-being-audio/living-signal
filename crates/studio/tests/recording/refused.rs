//! A valid song that cannot be turned into a take.

use super::{
    BEAT, Command, Edit, Folder, Project, Quarters, Rehearsal, SONG, Studio, Track, VOCALS, Vault,
    beats, capture, fs, listen, read, until, vocals, wait,
};
use studio::{Buffer, Gesture, Venue};

fn recording(folder: &Folder) -> (Studio, Rehearsal) {
    started(folder, play)
}

fn started(folder: &Folder, start: fn(&mut Studio)) -> (Studio, Rehearsal) {
    let mut room = Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let project = Project {
        tracks: vec![Track::default(), Track::default()].into(),
        ..Project::default()
    };
    let mut studio = Studio::new(project, Box::new(room.clone()));
    studio.keep_in(Vault::open(&folder.at("vault")).expect("a recovery folder"));
    listen(&mut studio, VOCALS);
    start(&mut studio);
    until(&mut studio, |_| !folder.files("vault", "tape").is_empty());
    room.feed(&vec![[0.125, -0.25]; 450 * 256]);
    studio.look();
    assert_eq!(studio.audio_health().frames, 256);
    assert!(studio.can_capture());
    assert!(studio.settle());
    (studio, room)
}

/// Starting a third of a beat in puts the four-quarter checkpoints between
/// whole beats. The vocals keep recording while the other track is stopped.
fn play(studio: &mut Studio) {
    let third = Quarters::new(1, 3).expect("a third");
    studio.act(Command::PlayFrom(third));
    studio.act(Command::Perform(Gesture::StopTrack(SONG)));
}

/// Capture must put the stopped track back into the Arrangement at the
/// take's end. At 457/75 and 3001/375 quarters its offset into this clip
/// needs a denominator of 75 or 375 times 2^123, even in lowest terms.
fn later(studio: &mut Studio, room: &Rehearsal) {
    const UNIT: i128 = 1 << 123;
    let at = Quarters::from_ratio(5 * UNIT + 1, UNIT).expect("a positive denominator");
    studio.act(Command::Edit(Edit::NewClipAt { track: SONG, at }));
    wait(studio, room, BEAT);
    assert_eq!(studio.problem(), None);
    assert!(studio.is_playing());
    assert_eq!(
        studio.project().tracks[SONG]
            .placements
            .last()
            .expect("the later clip")
            .at,
        at
    );
}

#[test]
fn capture_says_why_and_plays_on() {
    let folder = Folder::new("refused-capture");
    let (mut studio, room) = recording(&folder);
    later(&mut studio, &room);
    studio.act(Command::Capture);
    wait(&mut studio, &room, BEAT);
    assert!(studio.is_playing());
    assert!(
        studio
            .problem()
            .is_some_and(|why| why.contains("captur") && why.contains("supported range")),
        "{:?}",
        studio.problem()
    );
    assert_eq!(studio.project().tracks[VOCALS].placements.len(), 0);
    assert!(!studio.settle());
    // Fix the edit and try again before the next four-quarter checkpoint.
    studio.act(Command::Undo);
    room.wait(8 * 256);
    studio.look();
    studio.act(Command::Capture);
    room.wait(8 * 256);
    studio.look();
    until(&mut studio, |studio| !studio.is_capturing());
    assert!(studio.settle(), "{:?}", studio.problem());
    assert_eq!(studio.problem(), None);
    assert_eq!(studio.project().tracks[VOCALS].placements.len(), 1);
}

#[test]
fn stop_keeps_the_previous_take_and_both_its_files() {
    let folder = Folder::new("refused-stop");
    let (mut studio, room) = recording(&folder);
    later(&mut studio, &room);
    assert!(studio.settle(), "{:?}", studio.problem());
    let tape = folder.files("vault", "tape").pop().unwrap();
    let moments = tape.with_extension("tape.moments");
    let journal = folder.files("vault", "kept").pop().unwrap();
    let bytes = fs::read(&journal).unwrap();
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    assert!(!studio.is_playing());
    let kept = studio.settle();
    let warned = studio.problems().any(|why| why.contains("captur"));
    studio.close();
    assert!(tape.is_file() && moments.is_file(), "lost the recordings");
    assert!(!kept, "a failed take cannot replace the last one");
    assert!(warned, "a failed take must be visible");
    assert!(fs::read(journal).is_ok_and(|current| current == bytes));
    let vault = Vault::open(&folder.at("vault")).unwrap();
    let lost = vault.lost().pop().unwrap();
    let previous = lost.read().unwrap();
    assert!(previous.take.is_some());
    assert!(previous.tapes.values().any(|path| *path == tape));
    let mut restored = Studio::new(Project::default(), Box::new(room.clone()));
    restored.resume(lost, vault);
    assert!(restored.can_capture());
    capture(&mut restored, &room);
    let (at, _, from, _) = vocals(&restored);
    assert_eq!(at, beats(0));
    let saved = read(&folder.files("vault", "wav").pop().unwrap());
    assert_eq!(saved[from + BEAT], [0.125, -0.25]);
}

#[test]
fn a_failed_periodic_take_does_not_publish_a_stale_one() {
    let folder = Folder::new("refused-playing");
    let (mut studio, room) = recording(&folder);
    later(&mut studio, &room);
    assert!(studio.settle(), "{:?}", studio.problem());
    let journal = folder.files("vault", "kept").pop().unwrap();
    let bytes = fs::read(&journal).unwrap();
    wait(&mut studio, &room, 4 * BEAT);
    assert!(studio.is_playing());
    assert!(!studio.settle());
    assert!(studio.problem().is_some_and(|why| why.contains("kept")));
    assert!(fs::read(journal).is_ok_and(|current| current == bytes));
    studio.act(Command::Undo);
    wait(&mut studio, &room, 4 * BEAT);
    assert!(studio.settle());
    assert_eq!(studio.problem(), None);
    assert!(studio.is_playing());
}

#[test]
fn a_failed_stop_cannot_offer_the_earlier_run_as_the_new_take() {
    let folder = Folder::new("refused-stale");
    let (mut studio, room) = recording(&folder);
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    assert!(studio.can_capture());
    assert!(studio.settle());
    play(&mut studio);
    wait(&mut studio, &room, 5 * BEAT);
    later(&mut studio, &room);
    studio.act(Command::Stop);
    assert!(!studio.can_capture(), "Stop has not answered yet");
    studio.act(Command::Capture);
    assert!(!studio.is_capturing());
    wait(&mut studio, &room, BEAT);
    studio.act(Command::Capture);
    until(&mut studio, |studio| !studio.is_capturing());
    assert_eq!(studio.project().tracks[VOCALS].placements.len(), 0);
    assert!(studio.problems().any(|why| why.contains("captur")));
}

#[test]
fn closing_before_the_take_arrives_preserves_recovery() {
    let folder = Folder::new("refused-close");
    let (mut studio, room) = recording(&folder);
    later(&mut studio, &room);
    assert!(studio.settle(), "{:?}", studio.problem());
    let tape = folder.files("vault", "tape").pop().unwrap();
    let journal = folder.files("vault", "kept").pop().unwrap();
    let bytes = fs::read(&journal).unwrap();
    // The show gets no more callbacks to answer Stop.
    studio.close();
    assert!(tape.is_file() && tape.with_extension("tape.moments").is_file());
    assert!(fs::read(journal).is_ok_and(|current| current == bytes));
}

#[test]
fn saving_after_a_failed_stop_allows_open_and_keeps_both_recovery_records() {
    let folder = Folder::new("refused-saved");
    let (mut studio, room) = recording(&folder);
    later(&mut studio, &room);
    assert!(studio.settle(), "{:?}", studio.problem());
    let tape = folder.files("vault", "tape").pop().unwrap();
    let journal = folder.files("vault", "kept").pop().unwrap();
    let bytes = fs::read(&journal).unwrap();
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    assert!(!studio.settle());
    rename(&mut studio, "Changed after Stop");
    assert!(!studio.settle());
    assert_eq!(folder.files("vault", "kept").len(), 2);
    let current = folder.at("Current.song");
    let next = folder.at("Another.song");
    let other = Project {
        tracks: vec![Track::default()].into(),
        name: "Another".into(),
        ..Project::default()
    };
    project::save(&next, &other).unwrap();
    studio.act(Command::SaveAs(current.clone()));
    until(&mut studio, |s| !s.is_unsaved());
    assert_eq!(studio.path(), Some(current.as_path()));
    assert!(!studio.can_capture());
    studio.act(Command::Open(next.clone()));
    assert_eq!(
        studio.path(),
        Some(next.as_path()),
        "{:?}",
        studio.problem()
    );
    studio.act(Command::Edit(Edit::NewClipAt {
        track: 0,
        at: beats(2),
    }));
    assert!(studio.settle(), "{:?}", studio.problem());
    assert_eq!(folder.files("vault", "kept").len(), 2);
    studio.close();
    assert!(tape.is_file() && tape.with_extension("tape.moments").is_file());
    assert_eq!(fs::read(journal).unwrap(), bytes);
    let vault = Vault::open(&folder.at("vault")).unwrap();
    let lost = vault.lost();
    assert_eq!(lost.len(), 2);
    let opened: Vec<_> = lost.iter().map(|item| item.read().unwrap()).collect();
    let old = opened.iter().find(|saved| saved.take.is_some()).unwrap();
    assert!(old.tapes.values().any(|path| *path == tape));
    let new = opened
        .iter()
        .find(|saved| saved.path.as_ref() == Some(&next))
        .unwrap();
    assert!(new.take.is_none() && new.tapes.is_empty());
    assert_eq!(new.project.tracks[0].placements[0].at, beats(2));
}

#[test]
fn another_good_run_does_not_erase_the_failed_take_or_its_files() {
    let folder = Folder::new("refused-repeat");
    let (mut studio, room) = recording(&folder);
    later(&mut studio, &room);
    assert!(studio.settle());
    let tape = folder.files("vault", "tape").pop().unwrap();
    let journal = folder.files("vault", "kept").pop().unwrap();
    let bytes = fs::read(&journal).unwrap();
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    assert!(!studio.settle());
    studio.act(Command::Undo);
    studio.act(Command::Play);
    wait(&mut studio, &room, 5 * BEAT);
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    assert!(studio.can_capture());
    assert!(studio.settle(), "{:?}", studio.problem());
    studio.close();
    assert!(tape.is_file() && tape.with_extension("tape.moments").is_file());
    assert_eq!(fs::read(journal).unwrap(), bytes);
    assert_eq!(folder.files("vault", "kept").len(), 2);
}

#[test]
fn a_future_clip_keeps_its_exact_length_without_multiplying_two_large_denominators() {
    let folder = Folder::new("exact-future");
    let (mut studio, room) = recording(&folder);
    let at = Quarters::from_ratio((32 << 64) + 1, 1 << 64).unwrap();
    studio.act(Command::Edit(Edit::NewClipAt { track: SONG, at }));
    wait(&mut studio, &room, BEAT);
    studio.act(Command::Capture);
    wait(&mut studio, &room, BEAT);
    until(&mut studio, |s| !s.is_capturing());
    assert_eq!(studio.problem(), None);
    assert_eq!(studio.project().tracks[VOCALS].placements.len(), 1);
    let later = &studio.project().tracks[SONG].placements;
    assert_eq!(later.len(), 1);
    assert_eq!((later[0].at, later[0].length), (at, beats(4)));
}

#[test]
fn recording_elsewhere_does_not_split_an_untouched_clip_at_capture() {
    const UNIT: i128 = (1 << 108) - 1;
    let folder = Folder::new("exact-unheard");
    let (mut studio, room) = started(&folder, |s| s.act(Command::Play));
    let at = Quarters::from_ratio(4 * UNIT + 1, UNIT).unwrap();
    studio.act(Command::Edit(Edit::NewClipAt { track: SONG, at }));
    wait(&mut studio, &room, BEAT);
    let old = studio.project().tracks[SONG].placements[0];
    studio.act(Command::Capture);
    wait(&mut studio, &room, BEAT);
    until(&mut studio, |s| !s.is_capturing());
    assert_eq!(studio.problem(), None);
    assert_eq!(studio.project().tracks[VOCALS].placements.len(), 1);
    let now = &studio.project().tracks[SONG].placements;
    assert_eq!(now.len(), 1);
    assert_eq!(
        (now[0].id, now[0].at, now[0].length),
        (old.id, at, beats(4))
    );
}

#[test]
fn a_failed_take_leaves_the_good_ones_beside_it_alone() {
    let folder = Folder::new("refused-beside");
    let (mut studio, room) = recording(&folder);
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    play(&mut studio);
    // The room is faster than the disk, so wait for each new tape.
    until(&mut studio, |_| folder.files("vault", "tape").len() == 2);
    wait(&mut studio, &room, 5 * BEAT);
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    let good: Vec<_> = studio.takes().list.iter().map(|take| take.id).collect();
    assert_eq!(good.len(), 2);
    play(&mut studio);
    until(&mut studio, |_| folder.files("vault", "tape").len() == 3);
    wait(&mut studio, &room, 5 * BEAT);
    // The first four beats are written down before anything goes wrong.
    assert!(studio.settle());
    later(&mut studio, &room);
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    assert!(studio.problems().any(|why| why.contains("captur")));
    // The last run has none, and none of the others stands in for it.
    assert!(!studio.can_capture());
    let list = studio.takes().list;
    assert_eq!(list.iter().map(|take| take.id).collect::<Vec<_>>(), good);
    assert!(list.iter().all(|take| !take.is_newest));
    assert_eq!(folder.files("vault", "tape").len(), 3);
    studio.act(Command::Undo);
    studio.act(Command::CaptureTake(good[1]));
    until(&mut studio, |studio| !studio.is_capturing());
    assert_eq!(studio.project().tracks[VOCALS].placements.len(), 1);
    studio.close();
    drop(studio);
    // The record from before the failure still has all that it had.
    let vault = Vault::open(&folder.at("vault")).unwrap();
    let records: Vec<_> = vault
        .lost()
        .iter()
        .map(|lost| lost.read().unwrap())
        .collect();
    let kept =
        |work: &project::Unsaved| work.takes.iter().filter(|take| take.read().is_ok()).count();
    assert!(
        records
            .iter()
            .any(|work| work.take.is_some() && kept(work) == 2)
    );
    assert_eq!(folder.files("vault", "tape").len(), 3);
}

fn rename(studio: &mut Studio, name: &str) {
    studio.act(Command::Edit(Edit::Name {
        what: project::Named::Track(SONG),
        name: name.into(),
    }));
}

#[test]
fn a_later_song_edit_survives_beside_the_last_complete_take() {
    let folder = Folder::new("refused-keep-edits");
    let (mut studio, room) = recording(&folder);
    later(&mut studio, &room);
    assert!(studio.settle());
    let journal = folder.files("vault", "kept").pop().unwrap();
    let bytes = fs::read(&journal).unwrap();
    let tape = folder.files("vault", "tape").pop().unwrap();
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    assert!(!studio.settle());
    assert_eq!(folder.files("vault", "kept").len(), 1);
    for name in ["Changed", "Final"] {
        rename(&mut studio, name);
        assert!(!studio.settle());
        assert_eq!(folder.files("vault", "kept").len(), 2);
        assert_eq!(fs::read(&journal).unwrap(), bytes);
        assert!(studio.problems().any(|s| s.contains("captur")));
    }
    drop(studio);
    let vault = Vault::open(&folder.at("vault")).unwrap();
    let work: Vec<_> = vault
        .lost()
        .iter()
        .map(|copy| copy.read().unwrap())
        .collect();
    assert_eq!(work.len(), 2);
    let previous = work.iter().find(|s| s.take.is_some()).unwrap();
    assert!(previous.tapes.values().any(|p| p == &tape));
    assert_ne!(previous.project.tracks[SONG].name, "Final");
    let song = work.iter().find(|s| s.take.is_none()).unwrap();
    assert_eq!(song.project.tracks[SONG].name, "Final");
    assert_eq!(song.taken, None);
    assert_eq!(song.tapes.len(), 0);
    assert_eq!(song.takes.len(), 0);
    assert!(tape.is_file());
}

#[test]
fn undoing_the_failed_edit_retires_the_extra_song_copy() {
    let folder = Folder::new("refused-undo-edits");
    let (mut studio, room) = recording(&folder);
    later(&mut studio, &room);
    assert!(studio.settle());
    wait(&mut studio, &room, 4 * BEAT);
    assert!(!studio.settle());
    rename(&mut studio, "Changed");
    assert!(!studio.settle());
    assert_eq!(folder.files("vault", "kept").len(), 2);
    studio.act(Command::Undo);
    assert!(!studio.settle());
    assert_eq!(folder.files("vault", "kept").len(), 1);
    studio.act(Command::Undo);
    wait(&mut studio, &room, 4 * BEAT);
    assert!(studio.settle());
    assert_eq!(studio.problem(), None);
    drop(studio);
    let records = Vault::open(&folder.at("vault")).unwrap().lost();
    assert_eq!(records.len(), 1);
    assert!(records[0].read().unwrap().take.is_some());
}
