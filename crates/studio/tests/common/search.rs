//! A chosen folder with a known stereo file. No hardware or wall clock drives the output.

#[path = "files.rs"]
mod files;
pub(crate) use files::{Folder, wait};

use std::{fs, path::Path};
use studio::{Command, SoundChoice, Studio};

pub(crate) fn open(studio: &mut Studio, folder: &Path) {
    studio.act(Command::FindSounds(folder.to_owned()));
    wait(studio, |s| !s.finding());
    assert_eq!(studio.audition_problem(), None);
}

pub(crate) fn choose(studio: &Studio, query: &str) -> SoundChoice {
    studio
        .found()
        .expect("list")
        .matching(query)
        .next()
        .expect("one match")
        .choice
}

pub(crate) fn play(studio: &mut Studio, file: SoundChoice, from: u16) {
    studio.act(Command::Audition { file, from });
    wait(studio, |s| !matches!(s.auditioning(), Some((_, None))));
    assert_eq!(studio.audition_problem(), None);
    assert_eq!(studio.auditioning(), Some((file, Some(0))));
}

pub(crate) fn held(studio: &mut Studio, name: &str) -> (Folder, SoundChoice) {
    let folder = Folder::new(name);
    let sound = sound::write(48_000, &vec![[0.5, -0.25]; 48_000]);
    fs::write(folder.0.join("Held.wav"), sound).expect("write");
    open(studio, &folder.0);
    let file = choose(studio, "held");
    (folder, file)
}
