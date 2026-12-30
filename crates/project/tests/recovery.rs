//! Work that was not saved when the program stopped.
//! `WebAssembly` has no files to try this on.
#![cfg(not(target_family = "wasm"))]

use std::{fs, path::PathBuf};

use project::{OpenError, Project, Unsaved, Vault};

#[path = "recovery/dense.rs"]
mod dense;

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("vault-{name}-{}", std::process::id()));
        Self(folder)
    }

    fn files(&self) -> usize {
        fs::read_dir(&self.0).expect("a folder").count()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

fn unsaved(name: &str) -> Unsaved {
    Unsaved {
        path: Some("/songs/jam.song".into()),
        revision: None,
        project: Project {
            name: name.into(),
            ..Project::default()
        },
        before: None,
        take: None,
        taken: None,
        takes: vec![],
        sounds: [("0f".repeat(32), PathBuf::from("/somewhere/One.wav"))].into(),
        tapes: [].into(),
    }
}

#[test]
fn an_unknown_xy_assignment_survives_save_and_recovery_after_more_work() {
    let folder = Folder::new("future-axes");
    let vault = Vault::open(&folder.0).unwrap();
    let path = folder.0.join("Song");
    let text = r#"{"format":"song","version":4,"master":{
        "devices":[{"kind":"drive","xy":{"version":99}}]
    }}"#;
    let mut work = unsaved("axes");
    work.project = Project::read(text).unwrap().project;
    work.project.try_apply(&project::Edit::AddTrack).unwrap();
    let saved = project::save(&path, &work.project);
    let checkpoint = vault.keep(&work);
    drop(vault);
    saved.unwrap();
    checkpoint.unwrap();

    let file = project::open(&path).unwrap();
    let next = Vault::open(&folder.0).unwrap();
    let recovered = next.lost().pop().unwrap().read().unwrap();
    for copy in [file.project, recovered.project] {
        assert_eq!(copy, work.project);
        assert_eq!(copy.tracks.len(), 1);
        let device = &copy.master.devices[0];
        assert_eq!(device.kind, "drive");
        assert!(!device.can_assign_axes());
        assert_eq!(device.unknown["xy"], serde_json::json!({"version":99}));
    }
}

#[test]
fn work_is_found_again_once_nobody_holds_it() {
    let folder = Folder::new("finding");
    let ours = Vault::open(&folder.0).unwrap();
    ours.keep(&unsaved("first")).unwrap();
    let mut kept = unsaved("second");
    kept.take = Some(unsaved("with a take").project);
    ours.keep(&kept).unwrap();

    let theirs = Vault::open(&folder.0).unwrap();
    assert_eq!(theirs.lost().len(), 0, "it is still being worked on");
    // Whether it stops by itself or is stopped, the system lets go for it.
    drop(ours);
    let lost = theirs.lost();
    assert_eq!(lost.len(), 1);
    let lost = lost.into_iter().next().unwrap();
    assert_eq!(lost.read().unwrap(), kept);
    assert_eq!(theirs.lost().len(), 0, "only one can have it at a time");
    drop(lost);
    assert_eq!(theirs.lost().len(), 1, "it was not thrown away");
    for lost in theirs.lost() {
        lost.discard();
    }
    drop(theirs);
    assert_eq!(folder.files(), 0, "nothing is left behind");
}

#[test]
fn saved_work_is_forgotten() {
    let folder = Folder::new("forgetting");
    let ours = Vault::open(&folder.0).unwrap();
    ours.forget().unwrap();
    ours.keep(&unsaved("jam")).unwrap();
    ours.forget().unwrap();
    drop(ours);
    assert_eq!(folder.files(), 0);
}

#[test]
fn the_newest_work_comes_first_and_damaged_work_is_kept() {
    let folder = Folder::new("choosing");
    let vaults = ["old", "damaged", "new"].map(|name| {
        let vault = Vault::open(&folder.0).unwrap();
        vault.keep(&unsaved(name)).unwrap();
        // Files are dated no finer than this on some systems.
        std::thread::sleep(std::time::Duration::from_millis(20));
        vault
    });
    drop(vaults);
    for entry in fs::read_dir(&folder.0).unwrap() {
        let path = entry.unwrap().path();
        if fs::read_to_string(&path).is_ok_and(|text| text.contains("damaged")) {
            let half: String = fs::read_to_string(&path)
                .unwrap()
                .chars()
                .take(100)
                .collect();
            // Writing it anew must not make it the newest.
            let before = fs::metadata(&path).unwrap().modified().unwrap();
            fs::write(&path, half).unwrap();
            let file = fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(before).unwrap();
        }
    }
    let ours = Vault::open(&folder.0).unwrap();
    let read: Vec<_> = ours
        .lost()
        .iter()
        .map(|lost| lost.read().map(|kept| kept.project.name))
        .collect();
    let expected = [
        Ok("new".to_owned()),
        Err(OpenError::NotASong),
        Ok("old".to_owned()),
    ];
    assert_eq!(read, expected);
    assert_eq!(ours.lost().len(), 3);
}

#[cfg(unix)]
#[test]
fn nobody_else_can_read_it() {
    use std::os::unix::fs::PermissionsExt;

    let folder = Folder::new("privacy");
    let ours = Vault::open(&folder.0).unwrap();
    ours.keep(&unsaved("jam")).unwrap();
    for entry in fs::read_dir(&folder.0).unwrap() {
        let mode = entry.unwrap().metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0);
    }
    let mode = fs::metadata(&folder.0).unwrap().permissions().mode();
    assert_eq!(mode & 0o077, 0);
}

/// A program can stop at any moment, even in the middle of keeping something.
#[test]
fn half_written_files_are_cleared_away() {
    let folder = Folder::new("clearing");
    let ours = Vault::open(&folder.0).unwrap();
    ours.keep(&unsaved("jam")).unwrap();
    drop(ours);
    let entries = fs::read_dir(&folder.0).unwrap();
    let paths: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
    for path in paths {
        if path.extension().unwrap() == "kept" {
            let name = path.to_str().unwrap();
            fs::write(format!("{name}.0123456789abcdef.part"), "{").unwrap();
        } else {
            // Only the work itself matters.
            fs::remove_file(path).unwrap();
        }
    }
    let theirs = Vault::open(&folder.0).unwrap();
    let lost = theirs.lost();
    assert_eq!(lost[0].read().unwrap(), unsaved("jam"));
    lost.into_iter().for_each(project::Lost::discard);
    drop(theirs);
    assert_eq!(folder.files(), 0);
}

fn deep() -> Project {
    // An object and 126 nested arrays are inside the project reader's limit.
    let field = format!("{}17{}", "[".repeat(126), "]".repeat(126));
    let text = Project::default()
        .to_text()
        .replacen('{', &format!("{{\"future\":{field},"), 1);
    let project = Project::from_text(&text).expect("the ordinary depth limit");
    assert_eq!(
        Project::from_text(&project.to_text()).expect("a saved song"),
        project
    );
    project
}

#[test]
fn the_wrapper_does_not_cost_the_project_or_take_a_level_of_nesting() {
    let folder = Folder::new("depth");
    let vault = Vault::open(&folder.0).unwrap();
    vault.keep(&unsaved("first")).unwrap();
    let mut last = unsaved("last");
    last.project = deep();
    last.project.name = "current".into();
    last.take = Some(deep());
    vault.keep(&last).expect("both fit separately");
    drop(vault);
    let next = Vault::open(&folder.0).unwrap();
    let work = next.lost().pop().unwrap().read().expect("the newest copy");
    assert_eq!(work, last);
}

#[test]
fn a_take_the_reader_would_reject_leaves_the_previous_recovery_copy() {
    let folder = Folder::new("invalid-take");
    let vault = Vault::open(&folder.0).unwrap();
    let old = unsaved("safe");
    vault.keep(&old).unwrap();
    let invalid = Project {
        speed: timing::Quarters::ZERO,
        ..Project::default()
    };
    Project::from_text(&invalid.to_text()).expect_err("a tempo of zero");
    let mut last = unsaved("latest");
    last.take = Some(invalid.clone());
    let error = vault.keep(&last).expect_err("an invalid take");
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    last.take = None;
    last.project = invalid;
    let error = vault.keep(&last).expect_err("a project that needs repair");
    assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    drop(vault);
    let next = Vault::open(&folder.0).unwrap();
    let work = next
        .lost()
        .pop()
        .unwrap()
        .read()
        .expect("the previous copy");
    assert_eq!(work, old);
}

#[test]
fn an_undo_for_another_song_or_without_a_take_cannot_displace_the_last_copy() {
    let folder = Folder::new("overlap");
    let vault = Vault::open(&folder.0).unwrap();
    let mut old = unsaved("both");
    old.project.tracks.push(project::Track::default());
    old.take = Some(old.project.clone());
    old.before = Some(old.project.clone());
    vault.keep(&old).expect("a readable three-way record");
    let mut broken = old.clone();
    broken.take = None;
    vault.keep(&broken).expect_err("nothing to compare");
    let mut broken = old.clone();
    broken.before.as_mut().unwrap().tracks[0].id = project::Id::new();
    vault.keep(&broken).expect_err("undo for a different track");
    let mut broken = old.clone();
    broken.take.as_mut().unwrap().tracks[0].id = project::Id::new();
    vault.keep(&broken).expect_err("take on a different track");
    let mut broken = old.clone();
    broken.project.tracks.remove(0);
    vault
        .keep(&broken)
        .expect_err("the missing track was unchanged");
    let mut broken = old.clone();
    broken.project.tracks[0].id = project::Id::new();
    vault
        .keep(&broken)
        .expect_err("unknown track in the new song");
    drop(vault);
    let next = Vault::open(&folder.0).unwrap();
    assert_eq!(next.lost().pop().unwrap().read().unwrap(), old);
}
