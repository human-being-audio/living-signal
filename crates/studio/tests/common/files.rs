//! A private folder and a wait that follows the work of the studio.
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};
use studio::Studio;

pub(crate) struct Folder(pub(crate) PathBuf);

impl Folder {
    pub(crate) fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("studio-{name}-{}", project::Id::new().get()));
        fs::create_dir(&folder).expect("a folder");
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

pub(crate) fn wait(studio: &mut Studio, ready: impl Fn(&Studio) -> bool) {
    let start = Instant::now();
    loop {
        studio.look();
        if ready(studio) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "unfinished, {:?}, {:?}",
            studio.problem(),
            studio.audition_problem()
        );
        std::thread::yield_now();
    }
}
