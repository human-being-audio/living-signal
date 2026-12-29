//! Project commands that can bring up a file chooser.
use std::path::PathBuf;

use rune::{FileDialogOptions, FileDialogResult, Tx};
use studio::Command;

use super::Window;

/// The ending that song files have. It says nothing about the program, which has
/// no name yet.
const ENDING: &str = "song";

fn dialog(title: &str) -> FileDialogOptions {
    FileDialogOptions {
        title: title.into(),
        filters: vec![("Song".into(), vec![ENDING.into()])],
        ..FileDialogOptions::default()
    }
}

/// Begin a new song.
pub(crate) fn begin_anew(window: &mut Window) {
    // A name that is still being typed belongs to the song that is open.
    window.finish_naming();
    window.act(Command::New);
}

pub(crate) fn open(window: &mut Window, tx: &mut Tx) {
    if !window.studio.check_open() {
        return;
    }
    tx.open_file(dialog("Open"), |window: &mut Window, answer, _| {
        chosen(window, answer, Command::Open);
    });
}

/// Save, asking where if it has never been saved or if asked to.
pub(crate) fn save(window: &mut Window, tx: &mut Tx, elsewhere: bool) {
    if window.studio.path().is_some() && !elsewhere {
        window.act(Command::Save);
        return;
    }
    let options = FileDialogOptions {
        file_name: Some(format!("{}.{ENDING}", window.studio.name())),
        ..dialog("Save")
    };
    tx.save_file(options, |window: &mut Window, answer, _| {
        chosen(window, answer, Command::SaveAs);
    });
}

/// Ask where to, and export.
pub(crate) fn export(tx: &mut Tx) {
    tx.open_folder(dialog("Export"), |window: &mut Window, answer, _| {
        chosen(window, answer, Command::Export);
    });
}

pub(crate) fn chosen(
    window: &mut Window,
    answer: FileDialogResult,
    command: impl FnOnce(PathBuf) -> Command,
) {
    match answer {
        Ok(Some(path)) => window.act(command(path)),
        Ok(None) => {}
        Err(error) => window.studio.report(error.to_string()),
    }
}
