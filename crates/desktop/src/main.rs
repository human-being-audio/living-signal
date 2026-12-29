//! Opens the window.

use std::{
    env::{self, consts::EXE_SUFFIX},
    path::PathBuf,
};

use desktop::{Speakers, Window, app, jam};
use host::Inputs;
use project::Vault;
use rack::{Library, Plugins, folders};
use studio::{Midi, Studio};

/// The folder that our own files go in. There is no product name yet.
const NAME: &str = "Unnamed Studio";

/// Where the system wants programs to keep what is theirs.
fn folder() -> Option<PathBuf> {
    let from = |variable| env::var_os(variable).map(PathBuf::from);
    let folder = if cfg!(target_os = "macos") {
        from("HOME")?.join("Library/Application Support")
    } else if cfg!(windows) {
        from("APPDATA")?
    } else {
        let usual = || Some(from("HOME")?.join(".local/share"));
        from("XDG_DATA_HOME").or_else(usual)?
    };
    folder.is_absolute().then(|| folder.join(NAME))
}

/// Carry on where the last program left off, and keep what this one does.
fn guarded(mut studio: Studio) -> Studio {
    let vault = folder().map(|folder| Vault::open(&folder.join("Unsaved")));
    let vault = match vault {
        Some(Ok(vault)) => vault,
        Some(Err(error)) => {
            studio.keeps_nothing(&error);
            return studio;
        }
        None => return studio,
    };
    if let Some(lost) = vault.lost().into_iter().next() {
        studio.resume(lost, vault);
    } else {
        studio.keep_in(vault);
    }
    studio
}

/// Something to run plugins with. The program that loads them is beside this one.
fn plugins() -> Option<Plugins> {
    let own = env::current_exe().ok()?;
    let worker = own.with_file_name(format!("plugin-worker{EXE_SUFFIX}"));
    let notes = folder().map(|folder| folder.join("Plugins.json"));
    let library = || Library::look(worker.clone(), folders(), notes);
    worker.is_file().then(library).map(Plugins::new)
}

fn main() {
    let start = || {
        let speakers = folder().map(|path| Speakers::remembering(&path));
        let mut studio = Studio::new(jam(), Box::new(speakers.unwrap_or_default()));
        match plugins() {
            Some(plugins) => studio = studio.with(Box::new(plugins)),
            None => studio.report("Plugins can't be used: a part of this program is gone".into()),
        }
        let studio = guarded(studio);
        let controller = studio.controller();
        let inputs = Inputs::listen(move |message| {
            if let Some(midi) = Midi::read(message) {
                controller.say(midi);
            }
        });
        Window::new(studio).listening(inputs)
    };
    app(start).run();
}
