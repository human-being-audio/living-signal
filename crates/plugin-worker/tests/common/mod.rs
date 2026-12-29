//! The test plugin, and how it is set up.

use std::{
    env, fs,
    hash::{BuildHasher, BuildHasherDefault, DefaultHasher, Hash},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
};

use engine::{Frame, Piece, Told, What};
use plugins::Plugin;
use touch::{Tuning, Velocity};

pub(crate) const ID: &str = "test.exact";

/// The same plugin as a VST3: the bytes of its class, in their order.
pub(crate) const VST3_ID: &str = "35AE7D30054A46A19E40E223DA852534";

/// The settings of the test plugin, in the order of their numbers.
pub(crate) const GAIN: usize = 0;
pub(crate) const MODE: usize = 1;
pub(crate) const LATENCY: usize = 2;
pub(crate) const TROUBLE: usize = 3;

/// Modes that say how the note was played: how hard, how it was let go, and how many
/// semitones it is off.
pub(crate) const HARD: f32 = 1.25;
pub(crate) const LET_GO: f32 = 1.5;
pub(crate) const TUNED: f32 = 1.75;
/// How far off the last note is while it dies away.
pub(crate) const TAIL: f32 = 0.75;

fn on(at: u32, key: u8, velocity: u16, tuning: i32) -> Told {
    Told {
        at,
        what: What::NoteOn {
            key,
            velocity: Velocity::new(velocity),
            tuning: Tuning::new(tuning),
        },
    }
}

fn off(at: u32, key: u8, velocity: u16) -> Told {
    Told {
        at,
        what: What::NoteOff {
            key,
            velocity: Velocity::new(velocity),
        },
    }
}

/// Notes that are all played differently, in a block of 7 frames and one of 5.
pub(crate) fn hand() -> (Vec<Told>, Vec<Told>) {
    let quarter = 1 << 24;
    let first = vec![
        // As hard as it gets, and a quarter tone up.
        on(1, 60, 65_535, quarter),
        off(3, 60, 65_535),
        // The same key as usual, right on its pitch.
        on(3, 60, 52_428, 0),
        off(5, 60, 0),
        // An octave and an eighth of a tone down.
        on(5, 72, 1_234, -49 * (quarter / 2)),
    ];
    let second = vec![off(1, 72, 9), on(3, 60, 0, 0), off(3, 60, 32_768)];
    (first, second)
}

/// The last note keeps its pitch as it dies away, even under another strike of
/// the same key. The first release is written, the second comes with the strike.
pub(crate) fn restrike(
    plugin: &Plugin,
    play: impl Fn(&Plugin, &Piece, &[Frame], &[Told]) -> Vec<Frame>,
    expected: [f32; 4],
) {
    for buffer in studio::Buffer::ALL {
        let frames = buffer.frames();
        let input = vec![[0.0; 2]; usize::try_from(frames).expect("up to 1,024 frames")];
        let send = |told: &[Told]| play(plugin, &Piece::default(), &input, told);
        send(&[on(frames - 1, 127, 0, 1 << 24)]);
        let out = send(&[
            off(0, 127, 65_535),
            on(0, 127, 65_535, -(1 << 24)),
            on(2, 127, 0, 1 << 23),
            off(3, 127, 32_768),
        ]);
        let first: [f32; 4] = std::array::from_fn(|i| out[i][0]);
        assert_eq!(first, expected, "{frames} frames");
        assert!(
            out[3..]
                .iter()
                .all(|frame| frame[0].to_bits() == expected[3].to_bits())
        );
    }
}

fn folder() -> &'static Path {
    Path::new(env!("CARGO_TARGET_TMPDIR"))
}

/// Wait until nobody else puts anything in the folder. Tests are processes of their
/// own, and run at the same time.
fn lock() -> fs::File {
    let lock = fs::File::create(folder().join("exact.lock")).expect("it can be made");
    lock.lock().expect("it is ours in the end");
    lock
}

/// Something else for anything else.
fn hash(of: impl Hash) -> u64 {
    BuildHasherDefault::<DefaultHasher>::default().hash_one(of)
}

/// Build the test plugin, unless it is there already, and say where there is a
/// copy of it. Cargo puts it in place again every time, also under those who are
/// reading it.
pub(crate) fn exact() -> PathBuf {
    static EXACT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    EXACT.get_or_init(build_copy).clone()
}

fn build_copy() -> PathBuf {
    let _ours = lock();
    let run = env::var("NEXTEST_RUN_ID")
        .ok()
        .filter(|_| env::var("NEXTEST").as_deref() == Ok("1"));
    prepared(folder(), run.as_deref(), build)
}

/// Inside the lock, remember just the last nextest run. Each test in it
/// has its own process. Ordinary Cargo runs have no shared run identifier.
pub(crate) fn prepared(dir: &Path, run: Option<&str>, build: impl FnOnce() -> Vec<u8>) -> PathBuf {
    let run = run.filter(|id| !id.is_empty());
    let note = dir.join("exact-run.json");
    let path = |id: u64| dir.join(format!("exact-{id:x}"));
    if let Some(run) = run
        && let Ok(bytes) = fs::read(&note)
        && let Ok((last, id)) = serde_json::from_slice::<(String, u64)>(&bytes)
        && last == run
        && path(id).is_file()
    {
        return path(id);
    }

    let code = build();
    let id = hash(&code);
    let copy = path(id);
    if !copy.exists() {
        let half = dir.join("half.clap");
        fs::write(&half, code).expect("it can be copied");
        fs::rename(half, &copy).expect("the whole copy is ready");
    }
    if let Some(run) = run {
        let entry = serde_json::to_vec(&(run, id)).expect("a run and a number");
        fs::write(note, entry).expect("the next test can use the same copy");
    }
    copy
}

fn build() -> Vec<u8> {
    let (status, lines) = output(Command::new(env!("CARGO")).args([
        "build",
        "--locked",
        "--package",
        "test-plugin",
        "--message-format",
        "json",
    ]));
    assert!(status.success(), "the test plugin must build");
    let artifact = |line: &str| {
        let line: serde_json::Value = serde_json::from_str(line).ok()?;
        let is_it = line["target"]["name"] == "test_plugin";
        let file = line["filenames"][0].as_str().filter(|_| is_it)?;
        Some(PathBuf::from(file))
    };
    let built = lines.lines().find_map(artifact).expect("it was built");
    fs::read(built).expect("it can be read")
}

/// What macOS has to know about a bundle. NAME stands for its name.
const ABOUT: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>NAME</string>
<key>CFBundleIdentifier</key><string>test.exact.vst3</string>
<key>CFBundlePackageType</key><string>BNDL</string>
</dict></plist>
"#;

/// The same plugin as a VST3, which is a folder with the library deep in it.
pub(crate) fn exact_vst3() -> PathBuf {
    let code = fs::read(exact()).expect("it can be read");
    let name = format!("exact-{:x}", hash((&code, ABOUT)));
    let bundle = folder().join(format!("{name}.vst3"));
    let _ours = lock();
    if bundle.exists() {
        return bundle;
    }
    // Nobody ever sees half of one. Whoever was ended while making one has left it.
    let half = folder().join("half.vst3");
    if half.exists() {
        fs::remove_dir_all(&half).expect("it can be removed");
    }
    let contents = half.join("Contents");
    let library = if cfg!(target_os = "macos") {
        contents.join("MacOS").join(&name)
    } else {
        let folder = format!("{}-linux", env::consts::ARCH);
        contents.join(folder).join(format!("{name}.so"))
    };
    fs::create_dir_all(library.parent().expect("it is in a folder")).expect("folders");
    fs::write(library, code).expect("it can be copied");
    if cfg!(target_os = "macos") {
        let about = ABOUT.replace("NAME", &name);
        fs::write(contents.join("Info.plist"), about).expect("it can be written");
        fs::write(contents.join("PkgInfo"), "BNDL????").expect("it can be written");
    }
    fs::rename(half, &bundle).expect("it can be moved");
    bundle
}

/// What the test plugin remembers when it is set like this.
pub(crate) fn state(set: &[(usize, f32)]) -> Vec<u8> {
    let mut settings = [0.0_f32; 4];
    (settings[GAIN], settings[MODE]) = (1.0, 0.0);
    for &(which, value) in set {
        settings[which] = value;
    }
    settings
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

/// Put a worker in place of another that does something first, in the words of a shell.
pub(crate) fn worker_that(first: &str, at: &Path) {
    let _another = fs::remove_file(at);
    let worker = env!("CARGO_BIN_EXE_plugin-worker");
    let script = format!("#!/bin/sh\n{first}\nexec '{worker}'\n");
    fs::write(at, script).expect("it can be written");
    let runs = fs::Permissions::from_mode(0o755);
    fs::set_permissions(at, runs).expect("it can be run");
}

/// The VST3 has nothing to remember then, and calls that a failure, as some others do.
pub(crate) const FORGETFUL: &str = "export EXACT_REMEMBERS_NOTHING=1";

/// It is there, but doesn't listen to anybody. That also goes for being told to end, so
/// it does that by itself.
pub(crate) const DEAF: &str = "exec sleep 20";

/// What our host saves of the VST3 when it is set like this: how long the state of
/// the half that makes the sound is, that state, and the state of the other half.
pub(crate) fn vst3_state(set: &[(usize, f32)]) -> Vec<u8> {
    [&16_u32.to_le_bytes()[..], &state(set), b"ctrl"].concat()
}

/// Compare what the editor reports to the samples the processor
/// produced. There is no native window or audio output in this test.
pub(crate) fn edit_gain(mut plugin: Plugin, controller: bool) {
    use engine::{Feedback, Gesture, Movement, Origin, Remote};
    let wait = std::time::Duration::from_secs(20);
    let link = plugin.link();
    let piece = Piece::default();
    let input = [[0.125, -0.25]; 64];
    let block = |told: &[Told]| {
        let mut out = [[0.0; 2]; 64];
        let mut reply = Feedback::default();
        let ticket = link.ask(&piece, &input, told).expect("room");
        assert!(link.answer(ticket, &mut out, wait));
        link.gestures(ticket, &mut reply);
        (out, reply)
    };
    let (at, origin, gain) = if controller {
        (0, Origin::Controller, 0.75)
    } else {
        (17, Origin::Process, 3.0)
    };
    let one = |movement| Gesture {
        at,
        origin,
        setting: 0,
        movement,
    };
    let editor = [
        one(Movement::Begin),
        one(Movement::Value(gain)),
        one(Movement::End),
    ];
    let lane = Told {
        at: 0,
        what: What::Set {
            setting: 0,
            value: if controller { 0.125 } else { 0.5 },
        },
    };
    let quiet = [0.0625, -0.125];
    let loud = [0.375, -0.75];
    for _ in 0..2 {
        plugin.understand(0, "editor turn", wait).expect("command");
        let (out, reply) = block(&[lane]);
        assert_eq!(reply.events(), Some(editor.as_slice()));
        assert_eq!(out[..at as usize], vec![quiet; at as usize]);
        assert_eq!(out[at as usize..], vec![loud; 64 - at as usize]);
        let (out, reply) = block(&[]);
        assert_eq!(out, [loud; 64]);
        assert_eq!(reply.events(), Some([].as_slice()));
    }
    if controller {
        plugin.understand(0, "editor echo", wait).expect("command");
        let (out, _) = block(&[lane]);
        assert_eq!(out, [quiet; 64]);
        // Reading the controller ensures it has had its turn to
        // call back before we ask for the next processor block.
        let read = plugin.read(&[(0, None)], wait).expect("reading");
        assert_eq!(
            read[0].as_ref().expect("gain").value.to_bits(),
            0.125_f64.to_bits()
        );
        let (out, reply) = block(&[]);
        assert_eq!(out, [quiet; 64]);
        assert_eq!(reply.events(), Some([].as_slice()));
    } else {
        plugin.understand(0, "editor veto", wait).expect("command");
        let (out, reply) = block(&[lane]);
        assert_eq!(out[17..], [loud; 47]);
        assert_eq!(reply.events(), Some([editor[0], editor[2]].as_slice()));
        plugin.understand(0, "editor turn", wait).expect("command");
        let (out, reply) = block(&[Told { at: 31, ..lane }]);
        assert_eq!(out[31..], [quiet; 33]);
        assert_eq!(reply.events(), None);
    }
}

/// Run a short command while long-lived workers may be starting.
/// On macOS a concurrent spawn has inherited the write end of a
/// pipe created by `Command::output`. Cargo had exited but the read
/// still waited for a worker owned by the very test holding the lock.
/// A private file has a readable end as soon as the command exits.
pub(crate) fn output(program: &mut Command) -> (std::process::ExitStatus, String) {
    use std::{
        io::{ErrorKind, Read, Seek},
        os::unix::fs::OpenOptionsExt,
        sync::atomic::{AtomicU64, Ordering::Relaxed},
    };
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut file = loop {
        let unique = NEXT.fetch_add(1, Relaxed);
        let path = folder().join(format!("stdout-{}-{unique}", std::process::id()));
        let result = fs::OpenOptions::new()
            .mode(0o600)
            .create_new(true)
            .write(true)
            .read(true)
            .open(&path);
        if matches!(&result, Err(e) if e.kind() == ErrorKind::AlreadyExists) {
            continue;
        }
        let file = result.expect("room for a command result");
        fs::remove_file(path).expect("only this command needs it");
        break file;
    };
    let status = program
        .stdin(std::process::Stdio::null())
        .stdout(file.try_clone().expect("a writer"))
        .status()
        .expect("the command runs");
    file.rewind().expect("start of output");
    let mut text = String::new();
    file.read_to_string(&mut text).expect("it wrote text");
    (status, text)
}

/// Whether a process is still there. Only its exit status matters.
pub(crate) fn is_there(process: u32) -> bool {
    Command::new("ps")
        .args(["-p", &process.to_string()])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("there is ps")
        .success()
}
