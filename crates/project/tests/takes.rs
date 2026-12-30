//! Takes that wait beside the newest one, and the record that names them.
//! `WebAssembly` has no files to try this on.
#![cfg(not(target_family = "wasm"))]

use std::{fs, path::PathBuf};

use project::{Clip, Id, KeptTake, Label, OpenError, Placement, Project, Track, Unsaved, Vault};
use timing::Quarters;

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!("kept-{name}-{}", std::process::id())))
    }

    fn files(&self, ending: &str) -> Vec<PathBuf> {
        let files = fs::read_dir(&self.0).expect("a folder").flatten();
        let files = files.map(|file| file.path());
        files
            .filter(|path| path.extension().is_some_and(|its| its == ending))
            .collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

fn song() -> Project {
    Project {
        name: "Jam".into(),
        tracks: vec![Track::default()].into(),
        ..Project::default()
    }
}

/// The same with a clip at a beat.
fn played(on: &Project, at: u32) -> Project {
    let mut take = on.clone();
    take.clips.push(Clip {
        length: Quarters::whole(4),
        ..Clip::default()
    });
    take.tracks[0].placements = vec![Placement {
        at: Quarters::whole(at),
        length: Quarters::whole(4),
        ..Placement::default()
    }];
    take
}

fn label(id: Id) -> Label {
    Label {
        id,
        played: 1_798_000_000_123,
        ran: Some(61_000),
        length: Quarters::new(7, 3).expect("a fraction"),
        milliseconds: 1_167,
        tracks: vec![(Id::numbered(77), "Vocals".into())],
        tapes: [Id::numbered(u64::MAX), Id::numbered(12)].into(),
        borrowed: [].into(),
        lost: None,
        refused: None,
        captured: None,
        passes: vec![],
    }
}

fn unsaved(project: Project, takes: Vec<KeptTake>) -> Unsaved {
    Unsaved {
        path: None,
        revision: None,
        project,
        before: None,
        take: None,
        taken: None,
        takes,
        sounds: [].into(),
        tapes: [].into(),
    }
}

#[test]
fn a_take_is_read_back_from_its_own_file_with_the_song_that_it_was_played_on() {
    let folder = Folder::new("own");
    let vault = Vault::open(&folder.0).unwrap();
    let (first, second) = (song(), song());
    let kept = [(&first, 0), (&second, 8)].map(|(song, at)| {
        let id = Id::new();
        assert!(!vault.has_take(id));
        vault.keep_take(id, song, &played(song, at)).unwrap();
        assert!(vault.has_take(id));
        vault.kept_take(label(id))
    });
    // The song has gone on since, and has nothing of either.
    let work = unsaved(Project::default(), kept.to_vec());
    vault.keep(&work).unwrap();
    assert_eq!(folder.files("take").len(), 2);
    drop(vault);

    let next = Vault::open(&folder.0).unwrap();
    let lost = next.lost().pop().unwrap();
    let read = lost.read().unwrap();
    assert_eq!(read, work);
    for (kept, (song, at)) in read.takes.iter().zip([(first, 0), (second, 8)]) {
        let (before, take) = kept.read().unwrap();
        assert_eq!(before, song);
        assert_eq!(take.tracks[0].placements[0].at, Quarters::whole(at));
    }
    // Whoever takes the work over has the takes as well, so they stay.
    lost.discard();
    assert_eq!(folder.files("take").len(), 2);
    next.forget_take(read.takes[0].label.id).unwrap();
    next.forget_take(read.takes[0].label.id).unwrap();
    assert_eq!(folder.files("take").len(), 1);
}

/// Whichever program wrote them, they aren't opened, and they stay on the disk for it.
#[test]
fn a_record_or_a_take_of_another_version_is_refused_and_left_alone() {
    let folder = Folder::new("version");
    let vault = Vault::open(&folder.0).unwrap();
    let song = song();
    let id = Id::new();
    vault.keep_take(id, &song, &played(&song, 4)).unwrap();
    let kept = vault.kept_take(label(id));
    let mut work = unsaved(song.clone(), vec![kept.clone()]);
    work.take = Some(played(&song, 0));
    vault.keep(&work).unwrap();
    drop(vault);
    let paths = [&folder.files("kept")[0], &folder.files("take")[0]];
    let good = paths.map(|path| fs::read_to_string(path).unwrap());
    // The version of the file and those of the songs in it.
    let count = |text: &str| text.matches("\"version\":4").count();
    assert_eq!(good.each_ref().map(|text| count(text)), [3, 3]);

    let next = Vault::open(&folder.0).unwrap();
    for (version, why) in [
        (1, OpenError::Older { version: 1 }),
        (2, OpenError::Older { version: 2 }),
        (3, OpenError::Older { version: 3 }),
        (5, OpenError::Newer { version: 5 }),
    ] {
        // It is the last thing in either file.
        let theirs = good.each_ref().map(|text| {
            let own = text.strip_suffix("\"version\":4}").expect("the version");
            format!("{own}\"version\":{version}}}")
        });
        for (path, text) in paths.iter().zip(&theirs) {
            fs::write(path, text).unwrap();
        }
        let lost = next.lost().pop().unwrap();
        assert_eq!(lost.read(), Err(why.clone()));
        assert_eq!(kept.read(), Err(why));
        drop(lost);
        // Our own work goes beside theirs.
        next.keep(&unsaved(song.clone(), vec![])).unwrap();
        assert_eq!(folder.files("kept").len(), 2);
        next.forget().unwrap();
        assert_eq!(paths.map(|path| fs::read_to_string(path).unwrap()), theirs);
        assert_eq!(next.lost().len(), 1, "it is found again the next time");
    }
}

#[test]
fn a_damaged_list_or_take_is_said_and_never_left_out() {
    let folder = Folder::new("damage");
    let vault = Vault::open(&folder.0).unwrap();
    let song = song();
    let id = Id::new();
    vault.keep_take(id, &song, &played(&song, 0)).unwrap();
    let kept = vault.kept_take(label(id));
    vault
        .keep(&unsaved(song.clone(), vec![kept.clone()]))
        .unwrap();
    let record = folder.files("kept").pop().unwrap();
    drop(vault);
    let good = fs::read_to_string(&record).unwrap();
    let next = Vault::open(&folder.0).unwrap();
    // Leaving one out would give its recordings away.
    for (from, to) in [
        (format!("\"{id}\""), "\"nobody\"".to_owned()),
        ("\"7/3\"".into(), "\"7/0\"".into()),
        ("\"takes\":[".into(), "\"takes\":[1,".into()),
    ] {
        assert!(good.contains(&from), "{from}");
        fs::write(&record, good.replace(&from, &to)).unwrap();
        let lost = next.lost().pop().unwrap();
        assert_eq!(lost.read(), Err(OpenError::NotASong), "{to}");
    }
    fs::write(&record, &good).unwrap();
    // The others can still be had if one is damaged, so only that one says it.
    let file = folder.files("take").pop().unwrap();
    let text = fs::read_to_string(&file).unwrap();
    let read = next.lost().pop().unwrap().read().unwrap();
    assert_eq!(read.takes, [kept]);
    for bad in ["", "{}", text.split_once("tracks").expect("it has some").0] {
        fs::write(&file, bad).unwrap();
        read.takes[0].read().unwrap_err();
    }
    // The file of another take under this name is not this take.
    let other = text.replace(&id.to_string(), &Id::new().to_string());
    fs::write(&file, other).unwrap();
    assert_eq!(read.takes[0].read(), Err(OpenError::NotASong));
    fs::remove_file(&file).unwrap();
    assert!(matches!(read.takes[0].read(), Err(OpenError::File(_))));
}

#[test]
fn a_take_that_could_not_be_read_back_is_not_written() {
    let folder = Folder::new("refused");
    let vault = Vault::open(&folder.0).unwrap();
    let song = song();
    let mut other = played(&song, 0);
    other.tracks[0].id = Id::new();
    let slow = Project {
        speed: Quarters::ZERO,
        ..played(&song, 0)
    };
    for take in [other, slow] {
        let error = vault.keep_take(Id::new(), &song, &take).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    }
    assert_eq!(folder.files("take").len() + folder.files("part").len(), 0);
}

/// A program can stop at any moment, even in the middle of keeping a take.
#[test]
fn a_half_written_take_is_cleared_away_with_its_program() {
    let folder = Folder::new("half");
    let vault = Vault::open(&folder.0).unwrap();
    let song = song();
    vault.keep(&unsaved(song.clone(), vec![])).unwrap();
    // It fails after it was written, when it gets its name.
    let id = Id::new();
    fs::create_dir(folder.0.join(format!("{id}.take"))).unwrap();
    vault
        .keep_take(id, &song, &played(&song, 0))
        .expect_err("there is a folder in its place");
    assert_eq!(folder.files("part").len(), 0);
    let record = folder.files("kept").pop().unwrap();
    let part = format!("{}.{id}.0123456789abcdef.part", record.display());
    fs::write(&part, "{").unwrap();
    drop(vault);
    let next = Vault::open(&folder.0).unwrap();
    assert_eq!(next.lost().len(), 1);
    assert_eq!(folder.files("part").len(), 0);
}

#[cfg(unix)]
#[test]
fn nobody_else_can_read_a_take() {
    use std::os::unix::fs::PermissionsExt;

    let folder = Folder::new("private");
    let vault = Vault::open(&folder.0).unwrap();
    let song = song();
    vault
        .keep_take(Id::new(), &song, &played(&song, 0))
        .unwrap();
    let file = folder.files("take").pop().unwrap();
    let mode = fs::metadata(file).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0);
}

#[test]
fn a_take_goes_along_to_another_folder() {
    let (old, new) = (Folder::new("from"), Folder::new("to"));
    let (from, to) = (Vault::open(&old.0).unwrap(), Vault::open(&new.0).unwrap());
    let (id, song) = (Id::new(), song());
    let with = played(&song, 4);
    from.keep_take(id, &song, &with).unwrap();
    let take = from.kept_take(label(id));
    assert!(!to.has_take(id));
    to.bring_take(&take).unwrap();
    // The old one stays for as long as somebody else could need it.
    assert!(from.has_take(id) && to.has_take(id));
    assert_eq!(to.kept_take(label(id)).read().unwrap(), (song, with));
    from.forget_take(id).unwrap();
    assert!(!from.has_take(id) && to.has_take(id));
    let gone = to.bring_take(&take).unwrap_err();
    assert_eq!(gone.kind(), std::io::ErrorKind::NotFound);
    assert!(to.has_take(id), "nothing is lost over it");
}

#[test]
fn an_unknown_or_broken_refusal_never_hides_a_readable_take_or_its_recordings() {
    let folder = Folder::new("damaged-refusal");
    let vault = Vault::open(&folder.0).unwrap();
    let on = song();
    let after = played(&on, 8);
    let mut older = label(Id::new());
    vault.keep_take(older.id, &on, &after).unwrap();
    let plain = older.clone();
    older.refused = Some(project::Refusal {
        reason: project::RefusalReason::TooLarge,
        checkpoint: Some(project::VerifiedTake::Earlier(project::Taken {
            id: Id::new(),
            played: 45,
            ran: Some(1234),
        })),
    });
    vault
        .keep(&unsaved(on.clone(), vec![vault.kept_take(older)]))
        .unwrap();
    let record = folder.files("kept").pop().unwrap();
    drop(vault);
    let good = fs::read_to_string(&record).unwrap();
    let next = Vault::open(&folder.0).unwrap();
    for (was, now) in [
        ("too-large", "unknown"),
        ("\"ran\":1234", "\"ran\":[]"),
        ("\"refused\":{", "\"refused\":null,\"irrelevant\":{"),
    ] {
        assert!(good.contains(was), "{was}");
        fs::write(&record, good.replace(was, now)).unwrap();
        let work = next.lost().pop().unwrap().read().unwrap();
        assert_eq!(work.takes.len(), 1);
        assert_eq!(work.takes[0].label, plain);
        let (song, take) = work.takes[0].read().unwrap();
        assert_eq!(song, on);
        assert_eq!(take.tracks[0].placements, after.tracks[0].placements);
    }
}
