//! `WebAssembly` has no files to try this on.
#![cfg(not(target_family = "wasm"))]

use std::{fs, path::PathBuf};

use project::{OpenError, Project, SaveError, open, save};

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).expect("a folder");
        Self(folder)
    }

    fn names(&self) -> Vec<String> {
        let entries = fs::read_dir(&self.0)
            .expect("a folder")
            .map(|entry| entry.expect("a file"));
        let mut names: Vec<_> = entries
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

fn named(name: &str) -> Project {
    Project {
        name: name.into(),
        ..Project::default()
    }
}

#[test]
fn a_saved_project_opens_again_and_the_one_before_is_kept() {
    let folder = Folder::new("saving");
    let path = folder.0.join("jam.song");
    save(&path, &named("first")).unwrap();
    assert_eq!(folder.names(), ["jam.song"]);
    save(&path, &named("second")).unwrap();
    assert_eq!(open(&path).unwrap().project, named("second"));
    assert_eq!(
        folder.names(),
        ["jam.song", "jam.song.bak"],
        "nothing half-written is left"
    );
    assert_eq!(
        open(&folder.0.join("jam.song.bak")).unwrap().project,
        named("first")
    );
}

#[test]
fn a_file_that_cannot_be_read_is_never_written_over() {
    let folder = Folder::new("guarding");
    let path = folder.0.join("jam.song");
    let of_version = |version: &str| {
        let ours = named("theirs").to_text();
        assert_eq!(ours.matches("\"version\": 4").count(), 1);
        ours.replace("\"version\": 4", &format!("\"version\": {version}"))
    };
    let [old, newer] = ["3", "7"].map(of_version);
    for theirs in ["a shopping list", &old, &newer] {
        fs::write(&path, theirs).unwrap();
        let refused = save(&path, &named("ours")).unwrap_err();
        assert!(matches!(refused, SaveError::WouldOverwrite(_)), "{refused}");
        assert_eq!(fs::read_to_string(&path).unwrap(), theirs);
        assert_eq!(folder.names(), ["jam.song"]);
    }
    assert_eq!(open(&path), Err(OpenError::Newer { version: 7 }));
}

#[test]
fn a_project_that_could_not_be_opened_again_is_not_saved() {
    let folder = Folder::new("checking");
    let path = folder.0.join("jam.song");
    save(&path, &named("good")).unwrap();
    let mut broken = named("broken");
    broken.tracks.push(project::Track::default());
    broken.scenes.push(project::Row {
        slots: vec![project::Slot::Clip(3)],
        ..Default::default()
    });
    let refused = save(&path, &broken).unwrap_err();
    assert!(matches!(refused, SaveError::Broken(_)), "{refused}");
    assert_eq!(open(&path).unwrap().project, named("good"));
}

#[test]
fn only_real_files_are_opened() {
    let folder = Folder::new("opening");
    assert!(
        matches!(open(&folder.0), Err(OpenError::File(_))),
        "a folder is not a song"
    );
    let missing = open(&folder.0.join("nothing.song"));
    assert!(matches!(missing, Err(OpenError::File(_))));
    #[cfg(unix)]
    {
        // Opening a pipe would wait for ever.
        let pipe = folder.0.join("pipe.song");
        let made = std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap();
        assert!(made.success());
        assert!(matches!(open(&pipe), Err(OpenError::File(_))));
        assert!(matches!(
            save(&pipe, &named("ours")),
            Err(SaveError::WouldOverwrite(_))
        ));
    }
}

/// A song holds notes, not sound, so nothing real is this large. It is not even
/// looked at.
#[test]
fn a_file_that_is_too_large_is_not_opened() {
    const LARGEST: u64 = 1 << 30;
    let folder = Folder::new("limits");
    let path = folder.0.join("jam.song");
    let mut text = named("jam").to_text();
    text.push_str(&" ".repeat(64 << 20));
    fs::write(&path, &text).unwrap();
    assert_eq!(open(&path).unwrap().project, named("jam"), "large enough");
    // Nothing is in there, so it takes no room.
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_len(LARGEST + 1).unwrap();
    let refused = OpenError::File("the file is too large".into());
    assert_eq!(open(&path), Err(refused));
}

#[test]
fn a_file_that_is_not_text_is_not_a_song() {
    let folder = Folder::new("reading");
    let path = folder.0.join("kick.wav");
    fs::write(&path, [b'R', b'I', b'F', b'F', 0xFF, 0xFE]).unwrap();
    assert_eq!(open(&path), Err(OpenError::NotASong));
}

#[test]
fn a_locked_song_is_left_alone() {
    let folder = Folder::new("locking");
    let path = folder.0.join("jam.song");
    save(&path, &named("finished")).unwrap();
    let mut permissions = fs::metadata(&path).unwrap().permissions();
    let before = permissions.clone();
    permissions.set_readonly(true);
    fs::set_permissions(&path, permissions).unwrap();
    let refused = save(&path, &named("ours")).unwrap_err();
    assert!(matches!(refused, SaveError::File(_)), "{refused}");
    assert_eq!(folder.names(), ["jam.song"]);
    assert_eq!(open(&path).unwrap().project, named("finished"));
    // Windows cannot remove a file that is still locked.
    fs::set_permissions(&path, before).unwrap();
}

#[cfg(unix)]
mod on_unix {
    use std::os::unix::fs::{PermissionsExt, symlink};

    use super::*;

    fn mode(path: &std::path::Path) -> u32 {
        fs::metadata(path).expect("a file").permissions().mode() & 0o777
    }

    #[test]
    fn a_private_song_stays_private() {
        let folder = Folder::new("privacy");
        let path = folder.0.join("jam.song");
        for expected in [0o600, 0o664] {
            save(&path, &named("first")).unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(expected)).unwrap();
            save(&path, &named("second")).unwrap();
            assert_eq!(mode(&path), expected);
            assert_eq!(mode(&folder.0.join("jam.song.bak")), expected);
        }
    }

    #[test]
    fn saving_through_a_link_keeps_the_link() {
        let folder = Folder::new("linking");
        let (path, link) = (folder.0.join("real.song"), folder.0.join("link.song"));
        save(&path, &named("first")).unwrap();
        symlink(&path, &link).unwrap();
        save(&link, &named("second")).unwrap();
        assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
        assert_eq!(open(&path).unwrap().project, named("second"));
        assert_eq!(folder.names(), ["link.song", "real.song", "real.song.bak"]);
    }

    /// Someone who can write to a shared folder could guess the name of the
    /// file we are about to write and point it at one of ours.
    #[test]
    fn a_link_in_the_way_is_never_written_through() {
        let folder = Folder::new("planting");
        let (path, victim) = (folder.0.join("jam.song"), folder.0.join("victim"));
        fs::write(&victim, "precious").unwrap();
        let guess = folder
            .0
            .join(format!("jam.song.{}.part", std::process::id()));
        symlink(&victim, &guess).unwrap();
        save(&path, &named("ours")).unwrap();
        assert_eq!(fs::read_to_string(&victim).unwrap(), "precious");
        assert!(
            fs::symlink_metadata(&guess).is_ok(),
            "it wasn't ours to remove"
        );
        assert_eq!(open(&path).unwrap().project, named("ours"));
    }
}

#[test]
fn save_checks_the_bytes_that_were_opened_including_space_the_reader_ignores() {
    let folder = Folder::new("revision-original");
    let path = folder.0.join("a.song");
    let backup = folder.0.join("a.song.bak");
    let original = named("heard");
    let text = format!(" {}\n", original.to_text());
    fs::write(&path, &text).unwrap();
    let (opened, first) = project::open_revision(&path).unwrap();
    assert_eq!(opened.project, original);
    let next = project::save_revision(&path, &named("later"), Some(&first)).unwrap();
    assert_eq!(fs::read_to_string(&backup).unwrap(), text);
    let latest = fs::read_to_string(&path).unwrap();
    let changed = format!(" {latest}");
    fs::write(&path, &changed).unwrap();
    assert_eq!(
        project::save_revision(&path, &named("ours"), Some(&next)),
        Err(SaveError::Changed)
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), changed);
    assert_eq!(fs::read_to_string(&backup).unwrap(), text);
    fs::write(&path, latest).unwrap();
    project::save_revision(&path, &named("ours"), Some(&next)).unwrap();
    assert_eq!(open(&path).unwrap().project.name, "ours");
}

#[test]
fn a_normal_save_cannot_recreate_a_missing_file_or_write_over_damaged_work() {
    let folder = Folder::new("missing-original");
    let path = folder.0.join("a.song");
    let revision = project::save_revision(&path, &named("first"), None).unwrap();
    fs::remove_file(&path).unwrap();
    let attempt = || project::save_revision(&path, &named("later"), Some(&revision));
    assert_eq!(attempt(), Err(SaveError::Changed));
    assert_eq!(folder.names(), [] as [String; 0]);
    fs::write(&path, b"{").unwrap();
    assert_eq!(attempt(), Err(SaveError::Changed));
    assert_eq!(folder.names(), ["a.song"]);
    assert_eq!(fs::read(&path).unwrap(), b"{");
}

#[cfg(unix)]
#[test]
fn saving_through_a_retargeted_link_leaves_both_songs_and_backups_alone() {
    use std::os::unix::fs::symlink;

    let folder = Folder::new("changed-song-link");
    let a = folder.0.join("one.song");
    let b = folder.0.join("two.song");
    let link = folder.0.join("link.song");
    save(&a, &named("first")).unwrap();
    save(&b, &named("second")).unwrap();
    symlink(&a, &link).unwrap();
    let (_, revision) = project::open_revision(&link).unwrap();
    fs::remove_file(&link).unwrap();
    symlink(&b, &link).unwrap();
    assert_eq!(
        project::save_revision(&link, &named("edit"), Some(&revision)),
        Err(SaveError::Changed)
    );
    assert_eq!(fs::read_link(link).unwrap(), b);
    assert_eq!(open(&a).unwrap().project.name, "first");
    assert_eq!(open(&b).unwrap().project.name, "second");
    assert_eq!(folder.names(), ["link.song", "one.song", "two.song"]);
}
