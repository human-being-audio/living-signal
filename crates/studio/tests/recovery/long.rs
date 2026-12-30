//! Reach the real limit quickly by repeating a short pattern.

use super::{Command, Folder, Gesture, Rehearsal, Studio, jam, q};
use project::{Id, Project};

fn pattern() -> Project {
    let mut project = jam();
    let drums = &mut project.clips[0];
    drums.length = q(1, 64);
    drums.notes = (0..52)
        .map(|step| project::Note {
            at: q(step, 3328),
            length: q(1, 3328),
            key: 36,
            chance: if step == 0 { 500 } else { 1000 },
            ..project::Note::default()
        })
        .collect();
    project.tracks[0].placements[0].id = Id::numbered(42);
    project
}

fn playing(folder: &Folder) -> (Studio, Rehearsal) {
    start(folder, pattern())
}

fn start(folder: &Folder, project: Project) -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    let mut s = Studio::new(project, Box::new(room.clone()));
    s.keep_in(folder.vault());
    s.act(Command::Perform(Gesture::LaunchScene(1)));
    (s, room)
}

fn wait(s: &mut Studio, room: &Rehearsal, frames: usize) {
    room.wait(frames);
    s.look();
}

#[test]
fn warn_while_a_whole_take_can_still_be_kept() {
    let folder = Folder::new("nearly-full");
    let (mut s, room) = playing(&folder);
    // 256 turns per bar, 53 inspections each. Three bars cost
    // 40,704. Four cost 54,272 and still leave time to stop.
    wait(&mut s, &room, 3 * 96_000 + 12_032);
    assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
    assert_eq!(s.problem(), None);
    wait(&mut s, &room, 96_000);
    assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
    assert_eq!(
        s.problem(),
        Some("This take is nearly full. Stop and capture it soon.")
    );
    assert!(s.is_playing());
    assert!(s.can_capture());
    assert_eq!(s.problems().len(), 1);
    s.act(Command::Stop);
    wait(&mut s, &room, 24_000);
    assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
    assert_eq!(s.problem(), None);
    drop(s);
    let lost = folder.lost().unwrap();
    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.recover(lost).expect("fresh studio");
    assert!(next.can_capture());
    next.act(Command::Capture);
    assert_eq!(next.problem(), None);
    let p = next.project();
    assert!(p.tracks[0].placements.len() > 1024);
    let first = p.tracks[0].placements[0];
    let second = p.tracks[0].placements[1];
    assert_ne!(first.clip, second.clip);
    assert!(
        p.clips[first.clip as usize]
            .notes
            .iter()
            .all(|n| n.chance == 1000)
    );
    next.act(Command::Undo);
    assert_eq!(next.project().tracks[0].placements.len(), 1);
}

#[test]
fn an_exhausted_take_cannot_replace_the_last_verified_checkpoint() {
    let folder = Folder::new("full");
    let (mut s, room) = playing(&folder);
    wait(&mut s, &room, 4 * 96_000 + 12_032);
    assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
    assert_eq!(s.problems().len(), 1);
    s.act(Command::Dismiss);
    assert!(s.settle());
    assert_eq!(s.problem(), None, "one warning per run");
    let read = || {
        let files = std::fs::read_dir(&folder.0).expect("vault");
        let file = files
            .flatten()
            .find(|f| f.path().extension().is_some_and(|e| e == "kept"));
        std::fs::read(file.expect("the full record").path()).expect("a checkpoint")
    };
    let before = read();
    wait(&mut s, &room, 2 * 96_000);
    assert!(!s.settle());
    assert!(s.is_playing());
    assert!(
        s.problems()
            .any(|message| message.contains("can't be captured"))
    );
    assert!(before == read());
    s.act(Command::Stop);
    wait(&mut s, &room, 24_000);
    assert!(!s.settle());
    drop(s);
    let lost = folder.lost().unwrap();
    assert!(lost.take.unwrap().tracks[0].placements.len() >= 1024);
}

/// The same pattern with something on fifty of its notes that only a later
/// version understands. Six units each, of 262,144.
fn carrying(folder: &Folder) -> (Studio, Rehearsal) {
    let text = pattern().to_text();
    let mut file: serde_json::Value = serde_json::from_str(&text).expect("a song");
    let notes = file["clips"][0]["notes"].as_array_mut().expect("notes");
    for note in notes.iter_mut().skip(2) {
        note["later"] = true.into();
        note["curve"] = serde_json::json!([true]);
    }
    let project = Project::from_text(&file.to_string()).expect("it is kept");
    start(folder, project)
}

const NEARLY: &str = "This take is nearly full. Stop and capture it soon.";

#[test]
fn warn_about_what_the_notes_carry_before_it_is_too_much() {
    let folder = Folder::new("nearly-full-fields");
    let (mut s, room) = carrying(&folder);
    // 256 turns per bar. Two bars cost 153,600 and three 230,400. The
    // model has used 40,704 of 65,536 by then and says nothing.
    wait(&mut s, &room, 2 * 96_000 + 12_032);
    assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
    assert_eq!(s.problem(), None);
    wait(&mut s, &room, 96_000);
    assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
    assert_eq!(s.problem(), Some(NEARLY));
    s.act(Command::Stop);
    wait(&mut s, &room, 24_000);
    assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
    assert_eq!(s.problem(), None);
    drop(s);
    let lost = folder.lost().unwrap();
    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.recover(lost).expect("fresh studio");
    next.act(Command::Capture);
    assert_eq!(next.problem(), None);
    let p = next.project();
    let placed = &p.tracks[0].placements;
    assert!(placed.len() >= 768);
    for at in [0, 700] {
        let clip = &p.clips[placed[at].clip as usize];
        let kept = clip.notes.iter().filter(|n| {
            n.extra
                .as_ref()
                .is_some_and(|e| e.unknown["curve"] == serde_json::json!([true]))
        });
        assert_eq!(kept.count(), 50);
    }
}

#[test]
fn too_many_fields_leave_the_last_whole_checkpoint_after_a_warning() {
    let folder = Folder::new("full-fields");
    let (mut s, room) = carrying(&folder);
    wait(&mut s, &room, 3 * 96_000 + 12_032);
    assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
    assert_eq!(s.problem(), Some(NEARLY));
    wait(&mut s, &room, 96_000);
    assert!(!s.settle());
    assert!(s.problems().any(|p| p.contains("too many extra fields")));
    assert!(s.is_playing());
    s.act(Command::Stop);
    wait(&mut s, &room, 24_000);
    assert!(!s.settle());
    s.act(Command::Capture);
    assert!(s.can_capture());
    assert_eq!(s.project().tracks[0].placements.len(), 1);
    s.act(Command::Tempo(q(123, 1)));
    assert_eq!(s.project().speed, q(123, 1));
    assert!(!s.settle());
    drop(s);

    let all: Vec<_> = folder
        .vault()
        .lost()
        .iter()
        .map(|record| record.read().unwrap())
        .collect();
    assert_eq!(all.len(), 2);
    let old = all.iter().find(|record| record.take.is_some()).unwrap();
    assert_eq!(old.project.speed, q(120, 1));
    let kept = old.take.as_ref().unwrap().tracks[0].placements.len();
    assert!((768..1024).contains(&kept));
    let song = all.iter().find(|record| record.take.is_none()).unwrap();
    assert_eq!(song.project.speed, q(123, 1));
    assert_eq!(song.project.tracks[0].placements.len(), 1);
}

#[test]
fn the_whole_recovery_record_counts_while_the_take_is_growing() {
    for (kib, near) in [(1024, false), (640, true)] {
        let folder = Folder::new(&format!("record-{kib}"));
        let mut project = jam();
        // The project and the captured alternative each have this field. It
        // is never expanded per note. Together the two copies take 512 KiB.
        project.tracks[0].unknown.insert(
            "annotation".into(),
            serde_json::Value::String("x".repeat(256 * 1024)),
        );
        let room = Rehearsal::default();
        let mut s = Studio::new(project, Box::new(room.clone()));
        s.keep_in(folder.vault().with_files_up_to(kib * 1024));
        s.act(Command::Perform(Gesture::LaunchScene(1)));
        wait(&mut s, &room, 108_032);
        assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
        assert_eq!(s.problem(), near.then_some(NEARLY));
        assert!(s.is_playing());
        s.act(Command::Stop);
        wait(&mut s, &room, 24_000);
        assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
        assert_eq!(s.problem(), None);
        drop(s);
        assert!(folder.lost().unwrap().take.is_some());
    }
}

#[test]
fn a_refused_take_cannot_block_the_next_live_checkpoint_or_its_warning() {
    for bytes in [false, true] {
        let folder = Folder::new(if bytes { "old-size" } else { "old-fields" });
        let (mut s, room) = if bytes {
            let room = Rehearsal::default();
            let mut s = Studio::new(pattern(), Box::new(room.clone()));
            s.keep_in(folder.vault().with_files_up_to(190 * 1024));
            s.act(Command::Perform(Gesture::LaunchScene(1)));
            (s, room)
        } else {
            carrying(&folder)
        };
        let why = if bytes {
            "file is too large"
        } else {
            "too many extra fields"
        };
        wait(&mut s, &room, 3 * 96_000 + 12_032);
        assert!(s.settle());
        assert_eq!(s.problem(), Some(NEARLY));
        let kept = std::fs::read_dir(&folder.0)
            .unwrap()
            .flatten()
            .find(|f| f.path().extension().is_some_and(|ext| ext == "kept"))
            .unwrap()
            .path();
        let original = std::fs::read(&kept).unwrap();
        wait(&mut s, &room, 96_000);
        assert!(!s.settle());
        s.act(Command::Stop);
        wait(&mut s, &room, 24_000);
        assert!(!s.settle());
        assert!(s.problems().any(|p| p.contains(why)));
        if bytes {
            let id = s.waiting_takes().next().unwrap().0;
            s.act(Command::DiscardTake(id));
            assert!(s.waiting_takes().next().is_none());
            s.act(Command::Undo);
            assert_eq!(s.waiting_takes().next().unwrap().0, id);
        }
        s.act(Command::Edit(project::Edit::Name {
            what: project::Named::Track(0),
            name: "Second".into(),
        }));
        assert!(!s.settle());
        s.act(Command::Perform(Gesture::LaunchScene(1)));
        wait(&mut s, &room, 108_032);
        assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
        assert!(!s.problems().any(|p| p == NEARLY));
        wait(&mut s, &room, 2 * 96_000);
        assert!(s.settle(), "{:?}", s.problems().collect::<Vec<_>>());
        assert!(s.problems().any(|p| p.contains(why)));
        assert!(s.problems().any(|p| p == NEARLY));
        assert!(s.is_playing());
        assert!(original == std::fs::read(&kept).unwrap());
        both_before_stop(&folder);
        s.act(Command::Stop);
        wait(&mut s, &room, 24_000);
        assert!(s.settle());
        assert!(!s.problems().any(|p| p == NEARLY));
        assert!(s.problems().any(|p| p.contains(why)));
        assert!(original == std::fs::read(kept).unwrap());
    }
}

fn both_before_stop(folder: &Folder) {
    let snapshot = Folder::new("second-live");
    let vault = snapshot.vault();
    for file in std::fs::read_dir(&folder.0).expect("vault") {
        let file = file.expect("a file");
        if file
            .path()
            .extension()
            .is_some_and(|ext| ext == "kept" || ext == "take")
        {
            std::fs::copy(file.path(), snapshot.0.join(file.file_name()))
                .expect("copy while playing");
        }
    }
    let all: Vec<_> = vault
        .lost()
        .iter()
        .map(|file| file.read().expect("whole record"))
        .collect();
    assert_eq!(all.len(), 2);
    assert_ne!(
        all[0].taken.expect("first identity").id,
        all[1].taken.expect("other identity").id
    );
    assert_eq!(
        all.iter()
            .filter(|r| r.project.tracks[0].name == "Second")
            .count(),
        1
    );
    for record in all {
        let expected = record.project.tracks[0].name.clone();
        let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
        next.recover(record).expect("fresh studio");
        next.act(Command::Capture);
        assert_eq!(next.problem(), None);
        assert_eq!(next.undo_name(), Some("Capture"));
        let track = &next.project().tracks[0];
        assert_eq!(track.name, expected);
        assert!((768..1024).contains(&track.placements.len()));
    }
}

fn small(folder: &Folder) -> project::Vault {
    folder.vault().with_files_up_to(190 * 1024)
}

fn refused_and_shorter(folder: &Folder) -> Id {
    let room = Rehearsal::default();
    let mut live = Studio::new(pattern(), Box::new(room.clone()));
    live.keep_in(small(folder));
    live.act(Command::Perform(Gesture::LaunchScene(1)));
    wait(&mut live, &room, 3 * 96_000 + 12_032);
    assert!(live.settle());
    wait(&mut live, &room, 96_000);
    assert!(!live.settle());
    live.act(Command::Stop);
    wait(&mut live, &room, 24_000);
    assert!(!live.settle());
    let first = live.waiting_takes().next().expect("in memory").0;
    assert!(live.problems().any(|why| why.contains("file is too large")));
    live.act(Command::Perform(Gesture::LaunchScene(1)));
    wait(&mut live, &room, 108_032);
    assert!(live.settle());
    live.act(Command::Stop);
    wait(&mut live, &room, 24_000);
    live.close();
    first
}

fn refused_record(vault: &project::Vault, first: Id) -> (project::Lost, project::Taken) {
    let mut records = vault.lost();
    assert_eq!(records.len(), 2);
    let at = records
        .iter()
        .position(|lost| {
            lost.read()
                .expect("whole record")
                .takes
                .iter()
                .any(|t| t.label.id == first)
        })
        .expect("new run names the refused take");
    let newer = records.remove(at);
    let earlier = records.pop().expect("old copy").read().expect("checkpoint");
    let saved = earlier.taken.expect("the verified part");
    assert_ne!(saved.id, first);
    assert!((6_000..6_500).contains(&saved.ran.expect("elapsed time")));
    let work = newer.read().expect("shorter run");
    assert_ne!(work.taken.expect("newest").id, first);
    assert_ne!(work.taken.expect("newest").id, saved.id);
    let old = work
        .takes
        .iter()
        .find(|t| t.label.id == first)
        .expect("full take");
    let hint = old.label.refused.expect("the keeper recorded the refusal");
    assert_eq!(hint.reason, project::RefusalReason::TooLarge);
    assert_eq!(hint.checkpoint, Some(project::VerifiedTake::Earlier(saved)));
    assert!(!old.path.exists());
    (newer, saved)
}

#[test]
fn a_file_that_never_fit_is_distinct_from_a_file_that_went_missing() {
    let folder = Folder::new("refusal-after-stop");
    let first = refused_and_shorter(&folder);
    let (_, part) = refused_record(&small(&folder), first);
    for restart in 0..2 {
        let vault = small(&folder);
        let (second, saved) = refused_record(&vault, first);
        assert_eq!(saved, part);
        let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
        next.resume(second, vault);
        let before = next.project().clone();
        let list = next.takes().list;
        assert_eq!(list.len(), 2);
        assert!(list[0].is_newest && list[0].refusal.is_none());
        assert_eq!(list[1].id, first);
        let why = list[1].refusal.as_deref().unwrap();
        assert!(why.starts_with("The full take was too large to save. The first 6."));
        assert!(why.ends_with("s were verified in a separate recovery copy."));
        assert_eq!(next.problems().collect::<Vec<_>>(), [why]);
        assert!(next.settle());
        next.act(Command::CaptureTake(first));
        assert_eq!(&before, next.project());
        assert_eq!(next.refused_capture(), Some(why));
        assert_eq!(next.problems().collect::<Vec<_>>(), [why]);
        next.act(Command::Capture);
        assert_eq!(next.undo_name(), Some("Capture"));
        assert!(next.refused_capture().is_none());
        assert!(next.project().tracks[0].placements.len() < 512);
        next.act(Command::Undo);
        assert_eq!(&before, next.project());
        next.act(Command::DiscardTake(first));
        assert_eq!(next.waiting_takes().count(), 1);
        next.act(Command::Undo);
        assert_eq!(next.takes().list[1].refusal.as_deref(), Some(why));
        next.act(Command::Tempo(q(83 + restart, 1)));
        next.close();
    }

    let vault = small(&folder);
    let earlier = vault
        .lost()
        .into_iter()
        .find(|file| file.read().expect("record").taken == Some(part))
        .unwrap();
    let mut earlier_song = Studio::new(jam(), Box::new(Rehearsal::default()));
    earlier_song.resume(earlier, vault);
    assert_eq!(
        earlier_song.waiting_takes().collect::<Vec<_>>(),
        [(part.id, true)]
    );
    earlier_song.act(Command::Capture);
    assert_eq!(earlier_song.undo_name(), Some("Capture"));
    assert!((768..1024).contains(&earlier_song.project().tracks[0].placements.len()));
    earlier_song.act(Command::Undo);
    earlier_song.act(Command::Tempo(q(137, 1)));
    let copy = folder.0.join("earlier.song");
    earlier_song.act(Command::SaveAs(copy.clone()));
    assert_eq!(earlier_song.path(), Some(copy.as_path()));
    earlier_song.close();

    let vault = small(&folder);
    let (newer, saved) = refused_record(&vault, first);
    assert_eq!(saved, part);
    let mut back = Studio::new(jam(), Box::new(Rehearsal::default()));
    back.resume(newer, vault);
    assert_eq!(back.project().speed, q(84, 1));
    assert_eq!(back.takes().list[1].id, first);
    back.act(Command::DiscardTake(first));
    back.close();
    let remaining = small(&folder).lost();
    assert!(
        remaining
            .iter()
            .any(|file| file.read().unwrap().taken == Some(part))
    );
    assert!(!remaining.iter().any(|file| {
        file.read()
            .unwrap()
            .takes
            .iter()
            .any(|t| t.label.id == first)
    }));
}

#[test]
fn the_full_refused_take_is_still_available_until_the_song_closes() {
    let folder = Folder::new("refusal-in-memory");
    let room = Rehearsal::default();
    let mut s = Studio::new(pattern(), Box::new(room.clone()));
    s.keep_in(small(&folder));
    s.act(Command::Perform(Gesture::LaunchScene(1)));
    wait(&mut s, &room, 3 * 96_000 + 12_032);
    assert!(s.settle());
    wait(&mut s, &room, 96_000);
    s.act(Command::Stop);
    wait(&mut s, &room, 24_000);
    assert!(!s.settle());
    let take = s.takes().list.remove(0);
    assert_eq!(take.refusal, None);
    s.act(Command::CaptureTake(take.id));
    assert_eq!(s.undo_name(), Some("Capture"));
    assert!(s.project().tracks[0].placements.len() >= 1024);
    s.act(Command::Undo);
    assert_eq!(s.waiting_takes().next().unwrap().0, take.id);
}

#[test]
fn a_saved_take_that_has_gone_is_reported_as_missing_and_can_be_retried() {
    let folder = Folder::new("saved-and-removed");
    let room = Rehearsal::default();
    let mut studio = Studio::new(pattern(), Box::new(room.clone()));
    studio.keep_in(folder.vault());
    for _ in 0..2 {
        studio.act(Command::Perform(Gesture::LaunchScene(1)));
        wait(&mut studio, &room, 108_032);
        studio.act(Command::Stop);
        wait(&mut studio, &room, 24_000);
        assert!(studio.settle());
    }
    studio.close();
    drop(studio);
    let mut record = folder.lost().expect("both performances");
    let id = record.takes[0].label.id;
    assert_eq!(record.takes[0].label.refused, None);
    let file = record.takes[0].path.clone();
    let held = folder.0.join("away");
    std::fs::rename(&file, &held).unwrap();
    let backup = record.clone();
    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.recover(backup).unwrap();
    next.act(Command::CaptureTake(id));
    let why = next.refused_capture().unwrap();
    assert!(why.contains("can't be read") && !why.contains("too large"));
    assert_eq!(next.takes().list[1].refusal, None);
    std::fs::rename(&held, &file).unwrap();
    next.act(Command::CaptureTake(id));
    assert_eq!(next.undo_name(), Some("Capture"));
    assert_eq!(next.refused_capture(), None);
    // A stale label cannot hide a full take or redirect the command.
    record.takes[0].label.refused = Some(project::Refusal {
        reason: project::RefusalReason::TooLarge,
        checkpoint: record.taken.map(project::VerifiedTake::Earlier),
    });
    let mut again = Studio::new(jam(), Box::new(Rehearsal::default()));
    again.recover(record).unwrap();
    assert_eq!(again.takes().list[1].refusal, None);
    again.act(Command::CaptureTake(id));
    assert_eq!(again.undo_name(), Some("Capture"));
    assert_eq!(again.refused_capture(), None);
}

/// A device that was there while the take was played makes its own file
/// larger than the whole record is without it.
#[test]
fn a_refused_take_says_so_when_the_other_copy_has_all_of_it() {
    let folder = Folder::new("whole-elsewhere");
    let mut song = pattern();
    let mut big = project::Device::plugin(project::Format::Clap, "test.big", "Big", false);
    big.settings
        .insert("state".into(), "QUJD".repeat(2_560).into());
    song.tracks[1].devices = song.tracks[1]
        .devices
        .iter()
        .cloned()
        .chain([big])
        .collect();
    let at = song.tracks[1].devices.len() - 1;
    let room = Rehearsal::default();
    let mut s = Studio::new(song, Box::new(room.clone()));
    s.keep_in(small(&folder));
    s.act(Command::Perform(Gesture::LaunchScene(1)));
    wait(&mut s, &room, 3 * 96_000 + 12_032);
    assert!(s.settle());
    wait(&mut s, &room, 60_000);
    s.act(Command::Stop);
    wait(&mut s, &room, 24_000);
    assert!(!s.settle(), "it is too large with the device");
    let first = s.waiting_takes().next().expect("in memory").0;
    let change = project::Chain::Remove(at);
    s.act(Command::Edit(project::Edit::Chain { track: 1, change }));
    assert!(s.settle(), "it fits without");
    s.act(Command::Perform(Gesture::LaunchScene(1)));
    wait(&mut s, &room, 108_032);
    s.act(Command::Stop);
    wait(&mut s, &room, 24_000);
    s.close();
    drop(s);
    // Don't hold on to their locks.
    let left = small(&folder).lost();
    let records: Vec<_> = left.iter().map(|l| l.read().expect("whole")).collect();
    drop(left);
    let other = records
        .iter()
        .find(|r| r.taken.is_some_and(|t| t.id == first))
        .expect("all of it");
    let turns = other.take.as_ref().unwrap().tracks[0].placements.len();
    assert!(turns > 900, "{turns}");
    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.resume_latest(small(&folder));
    let why = next.problem().expect("it is named");
    assert!(
        why.starts_with("The whole take was verified in a separate recovery copy."),
        "{why}"
    );
}
