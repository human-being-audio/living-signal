//! What a record says when things arrive in an order that nobody can ask for by hand.

use project::{Clip, OnePass, Pass, Placement, Track};

use super::*;
use crate::{
    passes::{Cut, Passes},
    takes::{Finished, Played},
};

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("keeper-{}", Id::new())))
    }

    fn vault(&self) -> Vault {
        Vault::open(&self.0).expect("there is room")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

fn song() -> Project {
    Project {
        tracks: vec![Track::default()].into(),
        ..Project::default()
    }
}

/// The same song, after a clip was played at a beat.
fn played(on: &Project, at: u32) -> Song {
    let mut take = on.clone();
    let length = Quarters::whole(4);
    take.clips.push(Clip {
        length,
        ..Clip::default()
    });
    take.tracks[0].placements = vec![Placement {
        at: Quarters::whole(at),
        length,
        ..Placement::default()
    }];
    let original = on.song(48_000).expect("a song");
    let take = take.song(48_000).expect("a song");
    take.recovered_against(&original).expect("the same tracks")
}

fn finished(song: Song, base: Project) -> Arc<Finished> {
    let taken = Taken {
        id: Id::new(),
        played: 1,
        ran: Some(4_000),
    };
    let played = Played {
        song,
        base,
        memories: HashMap::new(),
    };
    Arc::new(Finished::new(taken, played, |_| false))
}

/// The newest first.
fn waiting(all: &[&Arc<Finished>]) -> Waiting {
    Waiting {
        newest: all.first().map(|take| take.label.id),
        all: all.iter().copied().cloned().collect(),
        discarded: 0,
        failed: None,
    }
}

fn edited(project: &Project, takes: Waiting) -> Keep {
    Keep::Project {
        project: Box::new(project.clone()),
        base: None,
        path: None,
        revision: None,
        unsaved: true,
        sounds: BTreeMap::new(),
        takes,
        retired: vec![],
    }
}

/// The places of the clips in the take that is in the record itself.
fn places(work: &Unsaved) -> Vec<Quarters> {
    let take = work.take.as_ref().expect("a take");
    let placements = take.tracks[0].placements.iter();
    placements.map(|clip| clip.at).collect()
}

#[test]
fn a_run_that_has_ended_leaves_what_is_played_in_the_next() {
    let (folder, song) = (Folder::new(), song());
    let (mut vault, mut work) = (folder.vault(), Work::default());
    work.add(edited(&song, Waiting::default()));
    // The second run tells what it has by itself, and can be faster than whoever says that
    // the first is over.
    work.add(Keep::Captured(2, Ok(played(&song, 8)), None));
    let first = finished(played(&song, 4), song.clone());
    assert!(work.add(Keep::Ended(1, waiting(&[&first]), None)) == Next::Write);
    assert!(work.write(&mut vault).unwrap().kept);
    let left = folder.vault().lost();
    drop(vault);
    assert!(left.is_empty(), "it is still in use");
    let left = folder.vault().lost().pop().unwrap().read().unwrap();
    assert_eq!(places(&left), [Quarters::whole(8)]);
    assert_eq!(left.taken, None);
    let [kept] = &left.takes[..] else {
        panic!("{:?}", left.takes);
    };
    assert_eq!(kept.label.id, first.label.id);
    let (_, take) = kept.read().unwrap();
    assert_eq!(take.tracks[0].placements[0].at, Quarters::whole(4));
}

/// It has a clip on a track that its own song doesn't have, so no file could give it back.
#[test]
fn a_take_that_nobody_could_read_back_is_not_in_the_way_of_later_ones() {
    let (folder, song) = (Folder::new(), song());
    let (mut vault, mut work) = (folder.vault(), Work::default());
    work.add(edited(&song, Waiting::default()));
    assert!(work.write(&mut vault).unwrap().kept);
    // As the newest it leaves the copy that there is alone.
    let other = self::song();
    let lost = finished(played(&other, 4), song.clone());
    work.add(Keep::Ended(1, waiting(&[&lost]), None));
    let why = work.write(&mut vault).unwrap_err().to_string();
    assert!(why.contains("removed"), "{why}");
    assert!(work.earlier.is_empty());
    // Once there is a newer one, that and every later edit are kept again.
    let next = finished(played(&song, 8), song.clone());
    work.add(Keep::Ended(2, waiting(&[&next, &lost]), None));
    assert!(work.write(&mut vault).unwrap().kept);
    let mut later = song.clone();
    later.name = "Later".into();
    work.add(edited(&later, waiting(&[&next, &lost])));
    assert!(work.write(&mut vault).unwrap().kept);
    work.retire(&vault, true);
    // Somebody is told as long as it waits.
    assert!(work.left_out().is_err_and(|why| why.contains("removed")));
    work.wait_for(waiting(&[&next]));
    assert!(work.write(&mut vault).unwrap().kept);
    work.retire(&vault, true);
    assert_eq!(work.left_out(), Ok(()));
    drop((work, vault));
    let left = folder.vault().lost();
    let left: Vec<_> = left.iter().map(|lost| lost.read().unwrap()).collect();
    assert_eq!(left.len(), 2, "the copy from before it stays as well");
    let after = left.iter().find(|work| work.project.name == "Later");
    let after = after.expect("the later edit");
    assert_eq!(places(after), [Quarters::whole(8)]);
    assert_eq!(after.taken.map(|taken| taken.id), Some(next.label.id));
}

#[test]
fn a_take_whose_file_is_gone_is_not_in_the_way_even_as_the_newest() {
    let (folder, song) = (Folder::new(), song());
    let (mut vault, mut work) = (folder.vault(), Work::default());
    let label = finished(played(&song, 4), song.clone()).label.clone();
    let id = label.id;
    let held = Held::File(folder.0.join("gone.take"));
    let passes = Arc::default();
    let gone = Arc::new(Finished {
        label,
        held,
        passes,
    });
    work.add(edited(&song, waiting(&[&gone])));
    assert!(work.write(&mut vault).unwrap().kept);
    assert!(work.left_out().is_err());
    drop((work, vault));
    let left = folder.vault().lost().pop().unwrap().read().unwrap();
    assert_eq!(left.project, song);
    // It is still named, so its recordings stay, and Capture can say what is wrong.
    assert_eq!(left.takes.len(), 1);
    assert_eq!(left.taken.map(|taken| taken.id), Some(id));
    assert!(left.takes[0].label.refused.is_none());
    left.takes[0].read().unwrap_err();
}

/// A run that came round more than once, with a clip at one beat in each pass. They change
/// one song, and are written down with another.
fn cut(song: &Project, on: &Project, track: &str, places: &[u32]) -> Cut {
    let pass = |&at: &u32| {
        let played = played(song, at);
        Pass::of(at.into(), song, &played, &HashMap::new()).expect("a pass")
    };
    let label = |&at: &u32| OnePass {
        number: at.into(),
        length: Quarters::whole(4),
        milliseconds: 2_000,
        ran: 2_000,
        tracks: vec![(song.tracks[0].id, track.into())],
        is_whole: true,
        lost: None,
        captured: None,
    };
    Cut {
        labels: places.iter().map(label).collect(),
        passes: Arc::new(Passes {
            on: on.clone(),
            memories: HashMap::new(),
            all: places.iter().map(pass).collect(),
        }),
        ..Cut::default()
    }
}

/// The take is written at once, and its passes as soon as somebody has cut them. That is so
/// for the newest take and for one that already has a file.
#[test]
fn a_take_that_is_written_already_gets_its_passes() {
    let (folder, song) = (Folder::new(), song());
    let (mut vault, mut work) = (folder.vault(), Work::default());
    work.add(edited(&song, Waiting::default()));
    let newest = finished(played(&song, 4), song.clone());
    let older = finished(played(&song, 8), song.clone());
    work.add(Keep::Ended(1, waiting(&[&newest, &older]), None));
    assert!(work.write(&mut vault).unwrap().kept);
    assert!(!vault.has_take(newest.label.id) && vault.has_take(older.label.id));
    let cut = cut(&song, &song, "", &[20, 12]);
    let both = [&newest, &older].map(|take| Arc::new(take.with(&cut)));
    work.add(edited(&song, waiting(&[&both[0], &both[1]])));
    assert!(work.write(&mut vault).unwrap().kept);
    // Whatever comes later leaves them there.
    work.add(edited(&song, waiting(&[&both[0], &both[1]])));
    assert!(work.write(&mut vault).unwrap().kept);
    assert_eq!(work.left_out(), Ok(()));
    drop((work, vault));
    let left = folder.vault().lost().pop().unwrap().read().unwrap();
    assert_eq!(left.taken.map(|taken| taken.id), Some(newest.label.id));
    assert_eq!((left.take, left.takes.len()), (None, 2));
    let at = |song: &Project| song.tracks[0].placements[0].at;
    for (kept, own) in left.takes.iter().zip([4, 8]) {
        assert_eq!(kept.label.passes, cut.labels);
        assert_eq!(at(&kept.read().unwrap().1), Quarters::whole(own));
        for number in [12, 20] {
            let (_, pass) = kept.read_pass(number.into()).unwrap();
            assert_eq!(at(&pass), Quarters::whole(number));
        }
    }
}

/// Passes are an extra. Whatever is wrong with them, the newest take and an older one are
/// kept without them, and nobody tries that again.
#[test]
fn passes_that_cannot_be_written_down_leave_the_take() {
    let song = song();
    let mut broken = song.clone();
    broken.tracks[0].placements = vec![Placement {
        clip: 99,
        ..Placement::default()
    }];
    // Fifty passes are many times as long as this song.
    let many: Vec<_> = (10..60).collect();
    for (most, on, places, says) in [
        (6_000, &song, &many[..], "too large"),
        (u64::MAX, &broken, &many[..2], "can't be read again"),
    ] {
        let folder = Folder::new();
        let mut vault = folder.vault().with_files_up_to(most);
        let mut work = Work::default();
        let cut = cut(&song, on, "", places);
        let newest = finished(played(&song, 4), song.clone());
        let older = finished(played(&song, 8), song.clone());
        work.add(edited(&song, waiting(&[&newest, &older])));
        assert!(work.write(&mut vault).unwrap().kept);
        assert_eq!(work.left_out(), Ok(()));
        let takes = [&newest, &older].map(|take| Arc::new(take.with(&cut)));
        work.add(edited(&song, waiting(&[&takes[0], &takes[1]])));
        assert!(work.write(&mut vault).unwrap().kept, "{says}");
        let told = work.left_out().unwrap_err();
        assert!(told.contains("passes") && told.contains(says), "{told}");
        // Room at the end of a file is allowed. Whoever writes it again takes that away.
        let paths = takes.each_ref().map(|take| {
            let path = vault.kept_take(take.label.clone()).path;
            let mut text = std::fs::read_to_string(&path).unwrap();
            text.push('\n');
            std::fs::write(&path, text).unwrap();
            path
        });
        let mut later = song.clone();
        later.name = "Later".into();
        work.add(edited(&later, waiting(&[&takes[0], &takes[1]])));
        assert!(work.write(&mut vault).unwrap().kept);
        for path in &paths {
            assert!(std::fs::read_to_string(path).unwrap().ends_with('\n'));
        }
        drop((work, vault));
        let left = folder.vault().lost().pop().unwrap().read().unwrap();
        assert_eq!(left.project.name, "Later");
        assert_eq!(left.takes.len(), 2);
        for (kept, own) in left.takes.iter().zip([4, 8]) {
            // Nobody is offered what isn't there.
            assert_eq!(kept.label.passes, []);
            let (_, take) = kept.read().unwrap();
            assert_eq!(take.tracks[0].placements[0].at, Quarters::whole(own));
        }
    }
}

/// The record says something about every pass, and has the names of its tracks. That can be
/// too much even if the passes themselves are not.
#[test]
fn a_record_is_kept_without_what_it_says_about_passes() {
    let (folder, song) = (Folder::new(), song());
    let mut vault = folder.vault().with_files_up_to(6_000);
    let mut work = Work::default();
    let cut = cut(&song, &song, &"n".repeat(3_000), &[20, 12]);
    let newest = finished(played(&song, 4), song.clone());
    let take = Arc::new(newest.with(&cut));
    for name in ["Sooner", "Later"] {
        let mut song = song.clone();
        song.name = name.into();
        work.add(edited(&song, waiting(&[&take])));
        assert!(work.write(&mut vault).unwrap().kept);
        let told = work.left_out().unwrap_err();
        assert!(
            told.contains("passes") && told.contains("too large"),
            "{told}"
        );
    }
    // It goes with the take.
    work.wait_for(waiting(&[]));
    work.retire(&vault, true);
    assert_eq!(work.left_out(), Ok(()));
    drop((work, vault));
    let left = folder.vault().lost().pop().unwrap().read().unwrap();
    assert_eq!(left.project.name, "Later");
    let labels: Vec<_> = left.takes.iter().map(|kept| &kept.label).collect();
    assert_eq!(labels.len(), 1);
    assert_eq!(
        (labels[0].id, &labels[0].passes[..]),
        (newest.label.id, &[][..])
    );
}

/// A disk that is full or a folder that is gone says nothing about the passes.
#[test]
fn passes_wait_for_a_folder_that_takes_nothing_now() {
    let (folder, song) = (Folder::new(), song());
    let (mut vault, mut work) = (folder.vault(), Work::default());
    let cut = cut(&song, &song, "", &[20, 12]);
    let newest = finished(played(&song, 4), song.clone());
    let take = Arc::new(newest.with(&cut));
    let path = vault.kept_take(take.label.clone()).path;
    std::fs::create_dir_all(path.join("other")).unwrap();
    work.add(edited(&song, waiting(&[&take])));
    work.write(&mut vault).unwrap_err();
    std::fs::remove_dir_all(&path).unwrap();
    assert!(work.write(&mut vault).unwrap().kept);
    assert_eq!(work.left_out(), Ok(()));
    drop((work, vault));
    let left = folder.vault().lost().pop().unwrap().read().unwrap();
    assert_eq!(left.takes[0].label.passes, cut.labels);
    left.takes[0].read_pass(12).unwrap();
}

#[test]
fn a_take_that_exceeds_the_file_limit_still_leaves_the_song() {
    let (folder, mut song) = (Folder::new(), song());
    let mut vault = folder.vault().with_files_up_to(6_000);
    let mut work = Work::default();
    work.add(edited(&song, Waiting::default()));
    work.add(Keep::Captured(1, Ok(played(&song, 8)), None));
    assert!(work.write(&mut vault).unwrap().kept);

    // The title appears in both the song and the take. There is room for one.
    song.name = "a".repeat(4_000);
    work.add(edited(&song, Waiting::default()));
    work.add(Keep::Captured(1, Ok(played(&song, 12)), None));
    let error = work.write(&mut vault).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::FileTooLarge);
    assert!(folder.vault().lost().is_empty());
    drop(work);
    drop(vault);
    let records: Vec<_> = folder
        .vault()
        .lost()
        .iter()
        .map(|r| r.read().unwrap())
        .collect();
    assert_eq!(records.len(), 2);
    let run = records.iter().find(|r| r.take.is_some()).unwrap();
    assert_eq!(places(run), [Quarters::whole(8)]);
    let edit = records.iter().find(|r| r.take.is_none()).unwrap();
    assert_eq!(edit.project, song);
}

#[test]
fn a_later_complete_record_supersedes_the_song_only_after_it_fits() {
    let (folder, mut song) = (Folder::new(), song());
    let mut vault = folder.vault().with_files_up_to(6_000);
    let mut work = Work::default();
    work.add(edited(&song, Waiting::default()));
    work.add(Keep::Captured(1, Ok(played(&song, 8)), None));
    assert!(work.write(&mut vault).unwrap().kept);
    let copies = || {
        let mut kept: Vec<_> = std::fs::read_dir(&folder.0)
            .unwrap()
            .map(|file| file.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "kept"))
            .map(|path| std::fs::read(path).unwrap())
            .collect();
        kept.sort();
        kept
    };
    work.add(Keep::Captured(1, Err("take is too long".into()), None));
    song.name = "Saved separately".into();
    work.add(edited(&song, Waiting::default()));
    assert_eq!(
        work.write(&mut vault).unwrap_err().to_string(),
        "take is too long"
    );
    let safe = copies();
    assert_eq!(safe.len(), 2);

    song.name = "a".repeat(6_001);
    work.add(edited(&song, Waiting::default()));
    let error = work.write(&mut vault).unwrap_err().to_string();
    assert!(error.contains("take is too long"), "{error}");
    assert!(error.contains("song also"), "{error}");
    assert_eq!(copies(), safe);

    song.name = "Together".into();
    work.add(edited(&song, Waiting::default()));
    work.add(Keep::Captured(1, Ok(played(&song, 12)), None));
    assert!(work.write(&mut vault).unwrap().kept);
    assert_eq!(copies().len(), 1);
    drop((work, vault));
    let records = folder.vault().lost();
    assert_eq!(records.len(), 1);
    let saved = records[0].read().unwrap();
    assert_eq!(saved.project, song);
    assert_eq!(places(&saved), [Quarters::whole(12)]);
}

#[test]
fn retiring_a_recording_cannot_damage_the_copy_before_a_refusal() {
    let (folder, song) = (Folder::new(), song());
    let (mut vault, mut work) = (folder.vault(), Work::default());
    let id = Id::new();
    let path = folder.0.join(format!("{:016x}.tape", id.get()));
    let moments = path.with_extension("tape.moments");
    std::fs::write(&path, b"recording").unwrap();
    std::fs::write(&moments, b"moments").unwrap();
    work.add(edited(&song, Waiting::default()));
    work.add(Keep::Tapes([(id.get(), path.clone())].into()));
    work.add(Keep::Captured(1, Ok(played(&song, 4)), None));
    assert!(work.write(&mut vault).unwrap().kept);
    // The rest of the performance refers to a track outside its own song.
    let mut refused = finished(played(&self::song(), 8), song.clone());
    Arc::get_mut(&mut refused).unwrap().label.tapes.insert(id);
    work.add(Keep::Ended(1, waiting(&[&refused]), None));
    assert_eq!(
        work.write(&mut vault).unwrap_err().kind(),
        ErrorKind::InvalidData
    );
    work.add(Keep::Captured(2, Ok(played(&song, 12)), None));
    assert!(work.write(&mut vault).unwrap().kept);
    // Even when Undo can no longer bring it back.
    work.add(Keep::Tapes(BTreeMap::new()));
    work.add(Keep::Ended(2, Waiting::default(), None));
    work.retired.push(path.clone());
    assert!(work.write(&mut vault).unwrap().kept);
    work.retire(&vault, true);
    drop((work, vault));

    let records = folder.vault().lost();
    assert_eq!(records.len(), 2);
    let earlier = records
        .iter()
        .map(|r| r.read().unwrap())
        .find(|r| r.take.is_some())
        .unwrap();
    assert_eq!(places(&earlier), [Quarters::whole(4)]);
    assert_eq!(earlier.tapes.get(&id.get()), Some(&path));
    assert_eq!(std::fs::read(path).unwrap(), b"recording");
    assert_eq!(std::fs::read(moments).unwrap(), b"moments");
}

#[test]
fn another_record_can_still_need_the_wave_and_the_take() {
    let (folder, song) = (Folder::new(), song());
    let (mut first, mut current) = (folder.vault(), folder.vault());
    let path = folder.0.join(format!("{}.wav", Id::new()));
    let other = folder.0.join(format!("{}.wav", Id::new()));
    std::fs::write(&path, b"private wave").unwrap();
    std::fs::write(&other, b"not shared").unwrap();
    let later = finished(played(&song, 8), song.clone());
    let shared = finished(played(&song, 4), song.clone());
    let mut a = Work::default();
    let mut project = edited(&song, waiting(&[&later, &shared]));
    if let Keep::Project { sounds, .. } = &mut project {
        sounds.insert("original".into(), path.clone());
    }
    a.add(project);
    assert!(a.write(&mut first).unwrap().kept);
    assert!(first.has_take(shared.label.id));
    // Its lock is held throughout. The other record is still in use.
    let mut work = Work::default();
    work.add(edited(&song, waiting(&[&later, &shared])));
    assert!(work.write(&mut current).unwrap().kept);
    work.add(edited(&song, waiting(&[&later])));
    work.retired.extend([path.clone(), other.clone()]);
    assert!(work.write(&mut current).unwrap().kept);
    work.retire(&current, true);
    assert!(first.has_take(shared.label.id));
    assert_eq!(std::fs::read(&path).unwrap(), b"private wave");
    assert!(!other.exists());
    // Removing the final reference still releases both files.
    a.add(edited(&song, Waiting::default()));
    a.retired.push(path.clone());
    assert!(a.write(&mut first).unwrap().kept);
    a.retire(&first, true);
    assert!(!first.has_take(shared.label.id));
    assert!(!path.exists());
}

/// Tapes can reach the keeper before the song. An empty successful
/// write at that point says nothing about the recovered work.
#[test]
fn an_empty_start_and_a_partial_keep_cannot_release_the_source() {
    let (folder, song) = (Folder::new(), song());
    let mut work = Work::default();
    work.add(edited(&song, Waiting::default()));
    assert!(work.write(&mut folder.vault()).unwrap().kept);
    let (source, _) = folder.vault().lost().pop().unwrap().resume().unwrap();
    let mut vault = folder.vault().with_files_up_to(6_000);
    let mut work = Work {
        source: Some(source),
        ..Work::default()
    };
    assert!(!work.write(&mut vault).unwrap().kept);
    work.retire(&vault, true);
    assert!(work.source.is_some());
    let cut = cut(&song, &song, &"n".repeat(3_000), &[20, 12]);
    let newest = finished(played(&song, 4), song.clone());
    let take = Arc::new(newest.with(&cut));
    work.add(edited(&song, waiting(&[&take])));
    assert!(work.write(&mut vault).unwrap().kept);
    work.retire(&vault, true);
    assert!(work.left_out().unwrap_err().contains("passes"));
    assert!(work.source.is_some());
    assert!(folder.vault().lost().is_empty());
    drop((work, vault));
    assert_eq!(folder.vault().lost().len(), 2);
}

#[test]
fn a_checkpoint_only_names_the_finished_take_of_that_run() {
    let (folder, song) = (Folder::new(), song());
    let (mut vault, mut work) = (folder.vault(), Work::default());
    let earlier = finished(played(&song, 4), song.clone());
    let now = finished(played(&song, 8), song.clone());
    work.add(edited(&song, waiting(&[&earlier])));
    work.add(Keep::Captured(2, Ok(played(&song, 6)), Some(3_000)));
    assert!(work.write(&mut vault).unwrap().kept);
    let (run, checked) = work.verified.unwrap();
    assert_eq!((run, checked.ran), (2, Some(3_000)));
    // An end arriving late must not claim another run’s perfectly good checkpoint.
    work.add(Keep::Ended(1, waiting(&[&earlier]), Some(earlier.label.id)));
    assert!(work.checkpoints.is_empty());
    work.add(Keep::Captured(
        2,
        Err("cannot keep this take".into()),
        Some(3_500),
    ));
    assert!(
        work.write(&mut vault)
            .unwrap_err()
            .to_string()
            .contains("cannot keep this take")
    );
    work.add(Keep::Ended(
        2,
        waiting(&[&now, &earlier]),
        Some(now.label.id),
    ));
    assert_eq!(work.checkpoints.get(&now.label.id), Some(&checked));
    assert_eq!(work.checkpoints.len(), 1);
    // A pass with no gestures doesn't turn the previous take into this pass.
    work.add(Keep::Captured(3, Ok(played(&song, 12)), Some(3_000)));
    assert!(work.write(&mut vault).unwrap().kept);
    work.add(Keep::Ended(3, waiting(&[&now, &earlier]), None));
    assert_eq!(work.checkpoints.get(&now.label.id), Some(&checked));
    work.add(edited(&song, Waiting::default()));
    work.write(&mut vault).unwrap();
    work.retire(&vault, true);
    assert!(work.checkpoints.is_empty());
    assert_eq!(work.verified, None);
}

#[test]
fn a_first_failed_attempt_has_no_checkpoint_and_an_io_error_is_not_a_refusal() {
    let (folder, song) = (Folder::new(), song());
    let (mut vault, mut work) = (folder.vault(), Work::default());
    work.add(edited(&song, Waiting::default()));
    let lost = finished(played(&self::song(), 4), song.clone());
    work.add(Keep::Captured(1, Err("no room".into()), Some(1_000)));
    assert!(
        work.write(&mut vault)
            .unwrap_err()
            .to_string()
            .contains("no room")
    );
    work.add(Keep::Ended(1, waiting(&[&lost]), Some(lost.label.id)));
    assert!(
        work.write(&mut vault)
            .unwrap_err()
            .to_string()
            .contains("removed")
    );
    let newer = finished(played(&song, 8), song.clone());
    work.add(Keep::Ended(
        2,
        waiting(&[&newer, &lost]),
        Some(newer.label.id),
    ));
    assert!(work.write(&mut vault).unwrap().kept);
    let hint = work.unwritable[&lost.label.id].refused.unwrap();
    assert_eq!(hint.reason, project::RefusalReason::Unverified);
    assert_eq!(hint.checkpoint, None);
    assert_eq!(
        crate::takes::refusal(lost.label.id, hint),
        "The full take could not be verified. No earlier part was verified."
    );
    for kind in [
        ErrorKind::PermissionDenied,
        ErrorKind::NotFound,
        ErrorKind::StorageFull,
    ] {
        let problem = Unwritten::new(&vault, &lost, &io::Error::from(kind), None);
        assert_eq!(problem.refused, None);
    }
}
