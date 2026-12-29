//! Finding plugins, with a worker that says what the files tell it to.

// Only Unix has a line to a plugin's process so far. `plugins` tests that others say so.
#![cfg(unix)]

use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use plugins::{Found, Report, send};
use project::Format;
use rack::{Library, Plugins};
use studio::{GivenUp, Rack};

const LONG: Duration = Duration::from_secs(20);

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("library-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(folder.join("Plugins")).expect("a folder");
        Self(folder)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join("Plugins").join(name)
    }

    /// Put a file there with plugins of these names. Their IDs are the same.
    fn put(&self, name: &str, plugins: &[&str]) {
        let plugins = plugins.iter().map(|&name| found(name));
        write(&self.path(name), &answer(plugins.collect()));
    }

    fn notes(&self) -> PathBuf {
        self.0.join("notes.json")
    }

    fn look(&self) -> Library {
        self.look_with(self.notes())
    }

    fn look_with(&self, notes: PathBuf) -> Library {
        let worker = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/worker.sh");
        Library::look(worker, vec![self.0.join("Plugins")], Some(notes))
    }

    /// How often somebody has asked what is in a file.
    fn asked(&self, name: &str) -> usize {
        let log = fs::read_to_string(self.path(&format!("{name}.log")));
        log.unwrap_or_default().lines().count()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

fn write(path: &Path, bytes: &[u8]) {
    fs::create_dir_all(path.parent().expect("a folder")).expect("it can be made");
    fs::write(path, bytes).expect("it can be written");
}

fn found(name: &str) -> Found {
    Found {
        id: name.into(),
        name: name.into(),
        vendor: "Tests".into(),
        version: "1".into(),
        is_instrument: false,
    }
}

/// What a worker says about a file with these plugins.
fn answer(found: Vec<Found>) -> Vec<u8> {
    let mut said = vec![];
    send(&mut said, &Report::Found(found), &[]).expect("there is room");
    said
}

fn until(what: &str, mut is_so: impl FnMut() -> bool) {
    let began = Instant::now();
    while !is_so() {
        assert!(began.elapsed() < LONG, "it never came to this: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Every plugin, once it has looked everywhere.
fn listed(library: &Library) -> Vec<(String, Format)> {
    until("it has looked everywhere", || !library.is_looking());
    let plugins = Plugins::new(library.clone()).plugins();
    let plugins = plugins.iter().map(|one| (one.name.clone(), one.format));
    plugins.collect()
}

#[test]
fn both_formats_are_found_and_bundles_are_left_whole() {
    let folder = Folder::new("both");
    folder.put("Silk.clap", &["Silk"]);
    folder.put("Tests/Deep/Silk.vst3", &["Silk", "Tape"]);
    folder.put("Room.vst3/Contents/MacOS/code", &["Room"]);
    // Nobody put these there to be used by themselves.
    folder.put("Room.vst3/Contents/Resources/Part.vst3", &["Part"]);
    folder.put("Room.vst3/Contents/Resources/Part.clap", &["Part"]);
    folder.put("Echo.component", &["Echo"]);
    write(&folder.path("Broken.vst3"), b"this is no plugin");
    let library = folder.look();
    let expected = [
        ("Room".into(), Format::Vst3),
        ("Silk".into(), Format::Clap),
        ("Silk".into(), Format::Vst3),
        ("Tape".into(), Format::Vst3),
    ];
    assert_eq!(listed(&library), expected);
    let broken = GivenUp {
        name: "Broken.vst3".into(),
        why: "it crashed".into(),
    };
    assert_eq!(Plugins::new(library).given_up(), [broken]);
}

/// The folder itself doesn't change when somebody replaces the code in it.
#[test]
fn a_bundle_is_asked_again_when_its_code_changes() {
    let folder = Folder::new("bundles");
    let code = |name: &str, kind: &str| format!("{name}.vst3/Contents/{kind}/code");
    let kinds = ["MacOS", "x86_64-linux", "aarch64-linux", "x86_64-win"];
    for (name, kind) in ["A", "B", "C", "D"].into_iter().zip(kinds) {
        folder.put(&code(name, kind), &["Old"]);
    }
    folder.put("Same.vst3/Contents/MacOS/code", &["Same"]);
    listed(&folder.look());
    for (name, kind) in ["A", "B", "C", "D"].into_iter().zip(kinds) {
        folder.put(&code(name, kind), &[&format!("New {name}")]);
    }
    // What a plugin keeps in its own bundle is no new version of it.
    folder.put("Same.vst3/Contents/Resources/presets", &[]);
    let expected = ["New A", "New B", "New C", "New D", "Same"];
    let expected = expected.map(|name| (name.to_owned(), Format::Vst3));
    assert_eq!(listed(&folder.look()), expected);
    let asked = ["A", "B", "C", "D", "Same"].map(|name| folder.asked(&format!("{name}.vst3")));
    assert_eq!(asked, [2, 2, 2, 2, 1]);
}

#[test]
fn what_was_found_before_the_program_ended_is_not_asked_again() {
    let folder = Folder::new("halfway");
    folder.put("Echo.clap", &["Echo"]);
    folder.put("Room.vst3", &["Room"]);
    folder.put("Slow.vst3", &["Slow"]);
    let hold = folder.path("Slow.vst3.hold");
    write(&hold, b"");
    let library = folder.look();
    let halfway = folder.0.join("halfway.json");
    until("both are written down", || {
        let notes = fs::read_to_string(folder.notes()).unwrap_or_default();
        let has = |name| notes.contains(&format!("\"id\":\"{name}\""));
        let has_both = has("Echo") && has("Room");
        if has_both {
            fs::write(&halfway, &notes).expect("it can be written");
        }
        has_both
    });
    assert!(library.is_looking(), "it still waits for the slow one");
    fs::remove_file(hold).unwrap();
    assert_eq!(listed(&library).len(), 3);

    // The next one starts from what was there at that moment.
    let next = folder.look_with(halfway);
    assert_eq!(listed(&next).len(), 3);
    let asked = ["Echo.clap", "Room.vst3", "Slow.vst3"].map(|name| folder.asked(name));
    assert_eq!(asked, [1, 1, 2]);
}

#[test]
fn notes_that_make_no_sense_are_made_again() {
    let folder = Folder::new("notes");
    folder.put("Echo.clap", &["Echo"]);
    folder.put("Room.vst3", &["Room"]);
    let path = folder.path("Echo.clap");
    // Something else, half a file, and what another version might have written.
    let notes = [
        "no JSON".to_owned(),
        r#"{"/a.clap": {"stamp": {"modified": 1,"#.into(),
        "[1, 2]".into(),
        format!(r#"{{"version": 9, "files": {{"{}": []}}}}"#, path.display()),
        format!(r#"{{"{}": [{{"id": "Wrong"}}]}}"#, path.display()),
    ];
    let expected = [
        ("Echo".to_owned(), Format::Clap),
        ("Room".into(), Format::Vst3),
    ];
    for (before, notes) in notes.iter().enumerate() {
        fs::write(folder.notes(), notes).unwrap();
        assert_eq!(listed(&folder.look()), expected, "{notes}");
        assert_eq!(folder.asked("Echo.clap"), before + 1, "{notes}");
    }
    assert_eq!(listed(&folder.look()), expected);
    assert_eq!(folder.asked("Echo.clap"), 5, "now it knows");
}

/// This is how notes were written before there was more than one format. Asking a
/// computer full of plugins takes minutes, so they still count.
#[test]
fn notes_from_before_vst3_are_still_good() {
    let folder = Folder::new("older");
    folder.put("Echo.clap", &["Echo"]);
    folder.put("Room.vst3", &["Room"]);
    let about = fs::metadata(folder.path("Echo.clap")).unwrap();
    let since = about.modified().unwrap();
    let since = since.duration_since(std::time::UNIX_EPOCH).unwrap();
    let notes = format!(
        r#"{{"{}":{{"stamp":{{"modified":{},"size":{}}},"found":{{"Ok":[{{"id":"Echo","name":"Known","vendor":"Tests","version":"1","is_instrument":false}}]}}}}}}"#,
        folder.path("Echo.clap").display(),
        since.as_nanos(),
        about.len(),
    );
    fs::write(folder.notes(), notes).unwrap();
    let expected = [
        ("Known".to_owned(), Format::Clap),
        ("Room".into(), Format::Vst3),
    ];
    assert_eq!(listed(&folder.look()), expected);
    let asked = ["Echo.clap", "Room.vst3"].map(|name| folder.asked(name));
    assert_eq!(asked, [0, 1]);
}

#[test]
fn a_file_can_hold_thousands() {
    let folder = Folder::new("shell");
    let names: Vec<_> = (0..3_000).map(|number| format!("{number:04}")).collect();
    let all: Vec<_> = names.iter().map(String::as_str).collect();
    folder.put("Shell 1.vst3", &all);
    folder.put("Shell 2.vst3", &all);
    let listed = listed(&folder.look());
    assert!(listed.iter().map(|(name, _)| name).eq(&names));
}
