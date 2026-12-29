//! Give each test its own workers and wait for catalog writes at close.

use std::{cell::RefCell, os::unix::fs::symlink};

use super::*;

/// A folder of its own, removed afterwards.
pub(super) struct Folder(pub(super) PathBuf, RefCell<Vec<Library>>);

impl Folder {
    pub(super) fn new(name: &str) -> Self {
        let name = format!("rack-{name}-{}-{}", std::process::id(), project::Id::new());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).expect("a new folder");
        symlink(WORKER, folder.join("plugin-worker")).expect("a worker just for this test");
        Self(folder, RefCell::default())
    }

    /// Put the test plugin in it, a little further down.
    pub(super) fn with_plugin(self) -> Self {
        let deep = self.0.join("Plugins/Tests");
        fs::create_dir_all(&deep).expect("a folder");
        fs::copy(exact(), deep.join("Exact.clap")).expect("it can be copied");
        #[cfg(target_os = "macos")]
        symlink(exact_vst3(), deep.join("Exact.vst3")).expect("it can be linked");
        self
    }

    pub(super) fn library(&self) -> Library {
        let folders = vec![self.0.join("Plugins")];
        let library = Library::look(
            self.0.join("plugin-worker"),
            folders,
            Some(self.0.join("notes.json")),
        );
        self.1.borrow_mut().push(library.clone());
        library
    }

    /// Cargo can run several tests in this process. Only count children launched
    /// through this folder's link, especially when the test will kill one.
    pub(super) fn workers(&self) -> Vec<String> {
        let ours = std::process::id().to_string();
        let folder = self
            .0
            .file_name()
            .and_then(|name| name.to_str())
            .expect("a test name");
        let (status, found) = common::output(Program::new("pgrep").args([
            "-P",
            &ours,
            "-f",
            &format!("/{folder}/plugin-worker"),
        ]));
        assert!(matches!(status.code(), Some(0 | 1)));
        found.lines().map(str::to_owned).collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        // Finding the requested device can precede the last
        // catalog write. Wait for every scan started in this folder.
        for catalog in self.1.get_mut() {
            until("the catalog has finished writing", || !catalog.is_looking());
        }
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

#[test]
fn only_the_same_run_can_use_the_copy_without_building() {
    let folder = Folder::new("build");
    let first = common::prepared(&folder.0, Some("one"), || vec![1]);
    let reuse = common::prepared(&folder.0, Some("one"), || panic!("another build"));
    assert_eq!(first, reuse);
    fs::remove_file(&first).unwrap();
    let again = common::prepared(&folder.0, Some("one"), || vec![2]);
    assert_eq!(fs::read(again).unwrap(), [2]);
    let next = common::prepared(&folder.0, Some("two"), || vec![3]);
    assert_eq!(fs::read(next).unwrap(), [3]);

    fs::write(folder.0.join("exact-run.json"), b"[").unwrap();
    let recovered = common::prepared(&folder.0, Some("two"), || vec![4]);
    assert_eq!(fs::read(recovered).unwrap(), [4]);
    for (run, byte) in [(None, 5), (None, 6), (Some(""), 7), (Some(""), 8)] {
        let standalone = common::prepared(&folder.0, run, || vec![byte]);
        assert_eq!(fs::read(standalone).unwrap(), [byte]);
    }
}
