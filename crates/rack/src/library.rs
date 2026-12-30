use std::{
    collections::{BTreeMap, HashMap},
    env,
    ffi::OsString,
    fs::{self, Metadata},
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        mpsc::{Receiver, RecvTimeoutError, channel},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use plugins::{Found, Trouble, scan};
use project::Format;
use serde::{Deserialize, Serialize};
use studio::Listed;

use crate::spoken::plain;

/// How long a plugin may take to say what it is.
const LONGEST: Duration = Duration::from_secs(30);

/// The same if somebody has asked for another try. Some wait until they have been
/// activated, and that takes a person.
const PATIENT: Duration = Duration::from_secs(300);

/// How long to wait for a folder that says nothing. One on another computer that is gone
/// never does, and a song would wait for its plugins for as long.
const SILENT: Duration = Duration::from_secs(30);

/// How many say so at a time.
const HANDS: usize = 4;

/// The longest that anything found goes without being written down.
const PAUSE: Duration = Duration::from_secs(2);

/// How deep folders are looked into. A link could lead round in a circle.
const DEPTH: usize = 6;

/// Where this system keeps plugins, and wherever else its owner says.
#[must_use]
pub fn folders() -> Vec<PathBuf> {
    usual(|variable| env::var_os(variable))
}

/// The same, from these variables. Where VST3 plugins are is what the SDK's
/// `Module::getModulePaths` says, without the folder of the program itself.
fn usual(variable: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let from = |name: &str| variable(name).map(PathBuf::from);
    let mut folders: Vec<_> = variable("CLAP_PATH")
        .iter()
        .flat_map(env::split_paths)
        .collect();
    if cfg!(target_os = "macos") {
        let usual = Path::new("Library/Audio/Plug-Ins");
        let (home, root) = (from("HOME"), Path::new("/").to_owned());
        let own = home.into_iter().chain([root]);
        let own: Vec<_> = own.map(|root| root.join(usual)).collect();
        folders.extend(own.iter().map(|own| own.join("CLAP")));
        folders.extend(own.iter().map(|own| own.join("VST3")));
        folders.push(Path::new("/Network").join(usual).join("VST3"));
    } else if cfg!(windows) {
        let own = from("LOCALAPPDATA").map(|data| data.join("Programs").join("Common"));
        let both = own.into_iter().chain(from("COMMONPROGRAMFILES"));
        let both: Vec<_> = both.collect();
        folders.extend(both.iter().map(|common| common.join("CLAP")));
        folders.extend(both.iter().map(|common| common.join("VST3")));
    } else {
        let home = from("HOME");
        folders.extend(home.iter().map(|home| home.join(".clap")));
        folders.push("/usr/lib/clap".into());
        folders.extend(home.iter().map(|home| home.join(".vst3")));
        let shared = [
            "/usr/lib64",
            "/usr/lib",
            "/usr/local/lib64",
            "/usr/local/lib",
        ];
        folders.extend(shared.map(|shared| Path::new(shared).join("vst3")));
    }
    folders.retain(|folder| folder.is_absolute());
    folders
}

/// The plugins that this computer has. Each is asked once what it is, in a
/// process of its own, and again after it has changed.
#[derive(Clone, Debug)]
pub struct Library(Arc<Shelf>);

#[derive(Debug)]
struct Shelf {
    worker: PathBuf,
    folders: Vec<PathBuf>,
    /// Where it is written down for the next time.
    notes: Option<PathBuf>,
    known: Mutex<Known>,
    is_looking: AtomicBool,
    /// Goes up whenever something is found.
    news: AtomicU64,
}

#[derive(Debug, Default)]
struct Known {
    files: BTreeMap<PathBuf, Entry>,
    /// Made when somebody asks for the first time after the files have changed.
    index: Option<Arc<Index>>,
}

/// The plugins in all of the files. A file can hold hundreds, and those who ask
/// can't wait.
#[derive(Debug, Default)]
struct Index {
    listed: Arc<[Listed]>,
    /// The file that each is in, by ID.
    places: HashMap<Format, HashMap<String, PathBuf>>,
}

/// What became of one file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    stamp: Stamp,
    /// The plugins in it, or why it was given up.
    found: Result<Vec<Found>, String>,
}

/// It is still the same file if this is the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    /// Nanoseconds since 1970. This is good until 2554.
    modified: u64,
    size: u64,
}

/// Where a plugin is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    In(PathBuf),
    /// It may still turn up.
    Looking,
    /// No match. Wait only while the catalog is still at this revision.
    Nowhere(u64),
}

impl Library {
    /// Look for plugins in some folders, and don't wait for it. `worker` is the
    /// program that opens them.
    #[must_use]
    pub fn look(worker: PathBuf, folders: Vec<PathBuf>, notes: Option<PathBuf>) -> Self {
        let library = Self(Arc::new(Shelf {
            worker,
            folders,
            notes,
            known: Mutex::default(),
            is_looking: AtomicBool::new(false),
            news: AtomicU64::new(0),
        }));
        library.look_again(false);
        library
    }

    /// Look for new plugins. With `retry` those that were given up get another
    /// chance.
    pub fn look_again(&self, retry: bool) {
        if !self.0.is_looking.swap(true, Relaxed) {
            let library = self.clone();
            thread::spawn(move || library.0.fill(retry));
        }
    }

    #[must_use]
    pub fn is_looking(&self) -> bool {
        self.0.is_looking.load(Relaxed)
    }

    /// The files that were given up, and why.
    #[must_use]
    pub fn given_up(&self) -> Vec<(PathBuf, String)> {
        let known = self.0.known();
        let given_up = known.files.iter().filter_map(|(path, entry)| {
            let why = entry.found.as_ref().err()?;
            Some((path.clone(), why.clone()))
        });
        given_up.collect()
    }

    pub(crate) fn news(&self) -> u64 {
        self.0.news.load(Relaxed)
    }

    pub(crate) fn worker(&self) -> &Path {
        &self.0.worker
    }

    /// Every plugin, sorted, and each only once in a format.
    pub(crate) fn listed(&self) -> Arc<[Listed]> {
        Arc::clone(&self.0.index().listed)
    }

    pub(crate) fn place(&self, format: Format, id: &str) -> Place {
        // A whole scan can fit between this lookup and a device reporting
        // Missing. Reading the revision first can cost one extra lookup,
        // but can never pair a stale absence with the news of its arrival.
        let news = self.news();
        // If it ends in between, it has been found by then.
        let is_looking = self.is_looking();
        let index = self.0.index();
        match index.places.get(&format).and_then(|places| places.get(id)) {
            Some(path) => Place::In(path.clone()),
            None if is_looking => Place::Looking,
            None => Place::Nowhere(news),
        }
    }
}

impl Index {
    /// If a plugin is in several files, the one in the first folder counts.
    fn of(files: &BTreeMap<PathBuf, Entry>, folders: &[PathBuf]) -> Self {
        let mut files: Vec<_> = files.iter().collect();
        let rank = |path: &Path| folders.iter().position(|folder| path.starts_with(folder));
        files.sort_by_cached_key(|(path, _)| rank(path));
        let (mut listed, mut places) = (vec![], HashMap::<_, HashMap<_, _>>::new());
        for (path, entry) in files {
            let Some(format) = format(path) else { continue };
            let places = places.entry(format).or_default();
            for found in entry.found.iter().flatten() {
                if places.contains_key(&found.id) {
                    continue;
                }
                places.insert(found.id.clone(), path.clone());
                listed.push(Listed {
                    format,
                    id: found.id.clone(),
                    name: plain(&found.name),
                    vendor: plain(&found.vendor),
                    is_instrument: found.is_instrument,
                });
            }
        }
        Listed::sort(&mut listed);
        let listed = listed.into();
        Self { listed, places }
    }
}

impl Shelf {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, how: impl FnOnce(&mut BTreeMap<PathBuf, Entry>)) {
        let mut known = self.known();
        how(&mut known.files);
        known.index = None;
        drop(known);
        self.news.fetch_add(1, Relaxed);
    }

    fn index(&self) -> Arc<Index> {
        let mut known = self.known();
        let Known { files, index } = &mut *known;
        let index = index.get_or_insert_with(|| Arc::new(Index::of(files, &self.folders)));
        Arc::clone(index)
    }

    fn fill(&self, retry: bool) {
        let (files, silent) = all_in(&self.folders, SILENT, |folder, found| {
            for path in files(folder) {
                let stamp = stamp(&path);
                found(path, stamp);
            }
        });
        let mut old = self.known().files.clone();
        if old.is_empty() {
            old = self.read_notes().unwrap_or_default();
        }
        let (kept, stale) = old.into_iter().partition(|(path, entry)| {
            let is_same = files.get(path) == Some(&entry.stamp);
            is_same && !(retry && entry.found.is_err())
        });
        let new = Mutex::new(in_turn(files, &kept, &stale).into_iter());
        self.change(|files| {
            *files = kept;
            // They are asked again the next time, because they are no files.
            files.extend(silent.into_iter().map(|folder| {
                let (stamp, why) = (Stamp::default(), Trouble::Hangs.to_string());
                let found = Err(why);
                (folder, Entry { stamp, found })
            }));
        });
        let next = || new.lock().unwrap_or_else(PoisonError::into_inner).next();
        let longest = if retry { PATIENT } else { LONGEST };
        let (tell, told) = channel();
        thread::scope(|scope| {
            for _ in 0..HANDS {
                let tell = tell.clone();
                scope.spawn(move || {
                    while let Some((path, stamp)) = next() {
                        let found = scan(&self.worker, &path, longest);
                        let found = found.map_err(|why| why.to_string());
                        self.change(|files| {
                            files.insert(path, Entry { stamp, found });
                        });
                        let _nobody_writes = tell.send(());
                    }
                });
            }
            drop(tell);
            // A first look can take minutes, and the program may end before that.
            while has_more(&told) {
                let _not_kept = self.write_notes();
            }
        });
        // Without them it only takes longer the next time.
        let _not_kept = self.write_notes();
        self.is_looking.store(false, Relaxed);
        self.news.fetch_add(1, Relaxed);
    }

    fn read_notes(&self) -> Option<BTreeMap<PathBuf, Entry>> {
        let notes = fs::read(self.notes.as_ref()?).ok()?;
        serde_json::from_slice(&notes).ok()
    }

    fn write_notes(&self) -> io::Result<()> {
        let Some(path) = &self.notes else {
            return Ok(());
        };
        let notes = serde_json::to_vec(&self.known().files)?;
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let part = path.with_extension("part");
        fs::write(&part, notes)?;
        fs::rename(part, path)
    }
}

/// The files that nothing is known about, in the order to ask them.
///
/// Those that failed before are last, because one that hangs keeps a hand from
/// everything else. CLAPs are before VST3s, which are more and can hold hundreds.
fn in_turn(
    files: BTreeMap<PathBuf, Stamp>,
    kept: &BTreeMap<PathBuf, Entry>,
    stale: &BTreeMap<PathBuf, Entry>,
) -> Vec<(PathBuf, Stamp)> {
    let files = files.into_iter();
    let mut new: Vec<_> = files.filter(|(path, _)| !kept.contains_key(path)).collect();
    let has_failed = |path: &PathBuf| stale.get(path).is_some_and(|entry| entry.found.is_err());
    new.sort_by_key(|(path, _)| (has_failed(path), format(path)));
    new
}

/// Wait until something has been found, and then a while for more. `false` once
/// everybody is done.
fn has_more(told: &Receiver<()>) -> bool {
    if told.recv().is_err() {
        return false;
    }
    let until = Instant::now() + PAUSE;
    loop {
        match told.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(()) => {}
            Err(why) => return why == RecvTimeoutError::Timeout,
        }
    }
}

/// What the plugins in a file are made for. The worker goes by that too.
fn format(path: &Path) -> Option<Format> {
    Format::read(path.extension()?.to_str()?)
}

/// Every file or bundle with plugins in a folder, and in those inside it. A bundle
/// is a folder too, but what is in there is its own business.
#[must_use]
pub fn files(folder: &Path) -> Vec<PathBuf> {
    fn into(files: &mut Vec<PathBuf>, folder: &Path, depth: usize) {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        for path in entries.map(|entry| entry.path()) {
            if format(&path).is_some() {
                files.push(path);
            } else if path.is_dir() && depth > 0 {
                into(files, &path, depth - 1);
            }
        }
    }
    let mut files = vec![];
    into(&mut files, folder, DEPTH);
    files
}

/// Everything that `look` finds in some folders, and the folders where it didn't end
/// although nothing more had been found for this long. Those keep a thread for as long
/// as they like.
fn all_in(
    folders: &[PathBuf],
    longest: Duration,
    look: impl Fn(&Path, &mut dyn FnMut(PathBuf, Stamp)) + Copy + Send + 'static,
) -> (BTreeMap<PathBuf, Stamp>, Vec<PathBuf>) {
    let (tell, told) = channel();
    for (number, folder) in folders.iter().cloned().enumerate() {
        let tell = tell.clone();
        thread::spawn(move || {
            look(&folder, &mut |path, stamp| {
                let _too_late = tell.send((number, Some((path, stamp))));
            });
            let _too_late = tell.send((number, None));
        });
    }
    let (mut files, mut silent) = (BTreeMap::new(), vec![true; folders.len()]);
    while silent.contains(&true) {
        match told.recv_timeout(longest) {
            Ok((_, Some((path, stamp)))) => drop(files.insert(path, stamp)),
            Ok((number, None)) => silent[number] = false,
            Err(_) => break,
        }
    }
    let silent = folders.iter().zip(silent).filter(|(_, silent)| *silent);
    (files, silent.map(|(folder, _)| folder.clone()).collect())
}

/// When a file was changed. A bundle is a folder, so the code in it counts.
fn stamp(path: &Path) -> Stamp {
    let of = |about: &Metadata| {
        let since = about
            .modified()
            .ok()?
            .duration_since(SystemTime::UNIX_EPOCH);
        Some(Stamp {
            modified: u64::try_from(since.ok()?.as_nanos()).unwrap_or(u64::MAX),
            size: if about.is_dir() { 0 } else { about.len() },
        })
    };
    let inside = |folder: &Path| {
        let entries = fs::read_dir(folder).into_iter().flatten().flatten();
        entries.map(|entry| entry.path())
    };
    // `MacOS`, or for a VST3 elsewhere one for every kind of computer.
    let has_code = |folder: &PathBuf| {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        name == "MacOS" || name.ends_with("-linux") || name.ends_with("-win")
    };
    let folders = inside(&path.join("Contents")).filter(has_code);
    let code = folders.flat_map(|folder| inside(&folder));
    let parts = code.chain([path.to_owned()]);
    let stamps = parts.filter_map(|part| of(&fs::metadata(part).ok()?));
    stamps.fold(Stamp::default(), |all, one| Stamp {
        modified: all.modified.max(one.modified),
        size: all.size.saturating_add(one.size),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Library {
        pub(crate) fn unlisted() -> Self {
            library(&["/all"], vec![])
        }

        pub(crate) fn looked_up(&self) -> bool {
            self.0.known().index.is_some()
        }

        pub(crate) fn begin_scan(&self) {
            self.0.is_looking.store(true, Relaxed);
        }

        pub(crate) fn finish_with(&self, path: &str) {
            self.0.change(|files| {
                files.insert(path.into(), entry(Ok(vec![found("one")])));
            });
            self.0.is_looking.store(false, Relaxed);
            self.0.news.fetch_add(1, Relaxed);
        }
    }

    fn found(id: &str) -> Found {
        Found {
            id: id.into(),
            name: format!("Name of {id}"),
            vendor: "Tests".into(),
            version: String::new(),
            is_instrument: false,
        }
    }

    fn entry(found: Result<Vec<Found>, String>) -> Entry {
        let stamp = Stamp::default();
        Entry { stamp, found }
    }

    /// A library that has looked already, and found these plugins in these files.
    fn library(folders: &[&str], files: Vec<(&str, Vec<Found>)>) -> Library {
        let files = files.into_iter();
        let files = files.map(|(path, found)| (path.into(), entry(Ok(found))));
        let known = Known {
            files: files.collect(),
            index: None,
        };
        Library(Arc::new(Shelf {
            worker: PathBuf::new(),
            folders: folders.iter().map(PathBuf::from).collect(),
            notes: None,
            known: Mutex::new(known),
            is_looking: AtomicBool::new(false),
            news: AtomicU64::new(0),
        }))
    }

    #[test]
    fn plugins_are_looked_for_where_this_system_keeps_them() {
        let folders = usual(|variable| {
            let value = match variable {
                "HOME" => "/home/me",
                "LOCALAPPDATA" => r"C:\Users\me\AppData\Local",
                "COMMONPROGRAMFILES" => r"C:\Program Files\Common Files",
                _ => return None,
            };
            Some(value.into())
        });
        let expected: &[&str] = if cfg!(target_os = "macos") {
            &[
                "/home/me/Library/Audio/Plug-Ins/CLAP",
                "/Library/Audio/Plug-Ins/CLAP",
                "/home/me/Library/Audio/Plug-Ins/VST3",
                "/Library/Audio/Plug-Ins/VST3",
                "/Network/Library/Audio/Plug-Ins/VST3",
            ]
        } else if cfg!(windows) {
            &[
                r"C:\Users\me\AppData\Local\Programs\Common\CLAP",
                r"C:\Program Files\Common Files\CLAP",
                r"C:\Users\me\AppData\Local\Programs\Common\VST3",
                r"C:\Program Files\Common Files\VST3",
            ]
        } else {
            &[
                "/home/me/.clap",
                "/usr/lib/clap",
                "/home/me/.vst3",
                "/usr/lib64/vst3",
                "/usr/lib/vst3",
                "/usr/local/lib64/vst3",
                "/usr/local/lib/vst3",
            ]
        };
        assert!(folders.iter().eq(expected.iter().map(Path::new)));

        // Whatever the owner says comes first, and has to be a whole path.
        let extra = env::temp_dir();
        let paths = env::join_paths([extra.as_path(), Path::new("nowhere")]).unwrap();
        let folders = usual(|variable| (variable == "CLAP_PATH").then(|| paths.clone()));
        assert_eq!(folders[0], extra);
        assert!(!folders.contains(&"nowhere".into()));
    }

    #[test]
    fn a_plugins_name_and_maker_fit_on_one_line_without_changing_its_id() {
        let mut one = found("id\tkept");
        one.name = "  Bass\nS\u{202e}ynth\u{0} ".into();
        one.vendor = "é".repeat(150);
        let library = library(&[], vec![("/one.clap", vec![one])]);
        let listed = library.listed();
        assert_eq!(listed[0].name, "Bass Synth");
        assert_eq!(listed[0].vendor, "é".repeat(80));
        assert_eq!(listed[0].id, "id\tkept");
        assert_eq!(
            library.place(Format::Clap, "id\tkept"),
            Place::In("/one.clap".into())
        );
    }

    #[test]
    fn a_plugin_is_found_by_its_format_and_its_id() {
        let library = library(
            &["/mine", "/all"],
            vec![
                ("/all/One.clap", vec![found("one"), found("two")]),
                ("/all/One.vst3", vec![found("one"), found("three")]),
                ("/mine/Newer.vst3", vec![found("three")]),
            ],
        );
        let place = |format, id| library.place(format, id);
        let file = |path: &str| Place::In(path.into());
        assert_eq!(place(Format::Clap, "one"), file("/all/One.clap"));
        assert_eq!(place(Format::Vst3, "one"), file("/all/One.vst3"));
        assert_eq!(place(Format::Vst3, "two"), Place::Nowhere(0));
        // It is there twice, and the first folder counts.
        assert_eq!(place(Format::Vst3, "three"), file("/mine/Newer.vst3"));
        assert_eq!(library.listed().len(), 4);

        library.0.is_looking.store(true, Relaxed);
        assert_eq!(place(Format::Clap, "one"), file("/all/One.clap"));
        assert_eq!(place(Format::Clap, "three"), Place::Looking);
    }

    /// Comparing every one with every other, or going through all of them to find
    /// one, would take minutes at best.
    #[test]
    fn hundreds_of_thousands_of_plugins_are_no_trouble() {
        const COUNT: usize = 200_000;
        let ids: Vec<_> = (0..COUNT).map(|number| number.to_string()).collect();
        let shell = || ids.iter().map(|id| found(id)).collect();
        let library = library(&[], vec![("/1.vst3", shell()), ("/2.vst3", shell())]);
        assert_eq!(library.listed().len(), COUNT);
        let place = Place::In("/1.vst3".into());
        let mut ids = ids.iter();
        assert!(ids.all(|id| library.place(Format::Vst3, id) == place));
        let (one, other) = (library.listed(), library.listed());
        assert!(Arc::ptr_eq(&one, &other), "it is only put together once");
        library.0.change(BTreeMap::clear);
        assert_eq!(library.listed().len(), 0, "until something changes");
        assert_eq!(library.place(Format::Vst3, "7"), Place::Nowhere(1));
    }

    /// Reading a folder of another computer that is gone can take for ever.
    #[test]
    fn a_folder_that_never_answers_is_given_up_and_costs_only_what_is_in_it() {
        let folders = ["/gone", "/slow", "/none"].map(PathBuf::from);
        let longest = Duration::from_secs(1);
        let began = Instant::now();
        let (files, silent) = all_in(&folders, longest, |folder, found| {
            let mut find = |name| found(folder.join(name), Stamp::default());
            if folder == Path::new("/gone") {
                find("a.clap");
                thread::sleep(Duration::from_secs(60));
            } else if folder == Path::new("/slow") {
                // It takes longer than that altogether, but never says nothing for long.
                for name in ["b.clap", "c.clap", "d.clap", "e.clap", "f.clap"] {
                    thread::sleep(Duration::from_millis(250));
                    find(name);
                }
            }
        });
        assert!(began.elapsed() < Duration::from_secs(20));
        assert_eq!(silent, [Path::new("/gone")]);
        let slow = ["b.clap", "c.clap", "d.clap", "e.clap", "f.clap"];
        let slow = slow.map(|name| folders[1].join(name));
        // What the first one did say counts.
        let expected = [folders[0].join("a.clap")].into_iter().chain(slow);
        assert!(files.into_keys().eq(expected));
    }

    #[test]
    fn files_that_failed_before_have_to_wait() {
        let names = ["a.vst3", "b.clap", "c.vst3", "d.clap", "e.vst3", "f.clap"];
        let files = names.map(|name| (PathBuf::from(name), Stamp::default()));
        let kept = BTreeMap::from([("a.vst3".into(), entry(Ok(vec![])))]);
        let failed = || entry(Err("it stopped responding".into()));
        let stale = BTreeMap::from([
            ("b.clap".into(), failed()),
            ("c.vst3".into(), failed()),
            ("d.clap".into(), entry(Ok(vec![]))),
        ]);
        let turns = in_turn(files.into(), &kept, &stale);
        let turns: Vec<_> = turns.iter().filter_map(|(path, _)| path.to_str()).collect();
        assert_eq!(turns, ["d.clap", "f.clap", "e.vst3", "b.clap", "c.vst3"]);
    }
}
