mod bounce;
mod record;

pub(crate) use bounce::{Bounced, Printing};
pub(crate) use record::{Record, Records};

use std::{
    fs::{self, File},
    io::{self, BufWriter, ErrorKind, Seek, SeekFrom, Write},
    num::NonZero,
    ops::ControlFlow,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU32, Ordering},
        mpsc::{Receiver, TryRecvError, channel},
    },
    thread,
    time::Duration,
};

use headless::{Built, Crew, Frame, Rendered, SessionError, render};
use project::Project;
use timing::{Latency, Quarters};

use crate::{
    format::{latency, point},
    library::{Offline, all_of},
    rack::{Condition, Rack, Wanted},
    studio::built,
};

/// How many bytes come before the sound: the usual 44, and the count of frames
/// that sound in decimals has to have.
const HEADER: u32 = 58;

pub(crate) type Export = Job<Exported>;

/// An export or a bounce under way.
#[derive(Debug)]
pub(crate) struct Job<Done> {
    progress: Arc<Progress>,
    /// What was last seen of what it waits for.
    seen: Option<String>,
    told: Receiver<Result<Option<Done>, String>>,
}

/// What an export and whoever waits for it tell each other.
#[derive(Debug, Default)]
struct Progress {
    /// How much is done, in percent. More than that means stop.
    done: AtomicU32,
    /// The plugins that it can't begin without.
    waits_for: Mutex<Option<String>>,
}

impl Progress {
    fn stop(&self) {
        self.done.store(STOP, Ordering::Relaxed);
    }

    fn is_stopped(&self) -> bool {
        self.done.load(Ordering::Relaxed) == STOP
    }

    fn waits_for(&self) -> MutexGuard<'_, Option<String>> {
        let waits_for = self.waits_for.lock();
        waits_for.unwrap_or_else(PoisonError::into_inner)
    }
}

/// Where the files went, how they line up, and what was missing from them.
#[derive(Debug)]
pub(crate) struct Exported {
    pub(crate) folder: PathBuf,
    pub(crate) notice: String,
    pub(crate) warning: Option<String>,
}

impl Exported {
    fn new(folder: PathBuf, rendered: Rendered, rate: u32, without: &[String]) -> Self {
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        let mut notice = format!("Exported to {name}");
        let before = rendered.run_up;
        if before > 0 {
            let time = latency(Latency::new(before), rate);
            let unit = if before == 1 { "frame" } else { "frames" };
            notice = format!("Beat 1 at {time} ({before} {unit}) · {notice}");
        }
        let mut warnings = vec![];
        if !without.is_empty() {
            warnings.push(format!("Exported without {}", without.join(", ")));
        }
        if rendered.rings_on {
            warnings.push("Export tail cut short".to_owned());
        }
        let warning = (!warnings.is_empty()).then(|| warnings.join(" · "));
        Self {
            folder,
            notice,
            warning,
        }
    }
}

const STOP: u32 = 1_000;

impl Export {
    /// Render a project into a new folder inside `into`, on a thread of its own.
    /// It has a rack of its own, for the plugins that it needs.
    pub(crate) fn begin(
        project: Project,
        sample_rate: u32,
        ((mut rack, wanted), sounds): ((Box<dyn Rack + Send>, Vec<Wanted>), Offline),
        into: PathBuf,
        files: Option<Arc<Mutex<()>>>,
    ) -> Self {
        Self::start(move |progress| {
            rack.run(wanted);
            // Somebody who panicked with it is no reason to lose an export.
            drop(files.as_deref().map(Mutex::lock));
            export(
                &project,
                sample_rate,
                (&mut *rack, &sounds),
                &into,
                progress,
            )
        })
    }
}

impl<Done: Send + 'static> Job<Done> {
    fn start(
        task: impl FnOnce(&Progress) -> Result<Option<Done>, String> + Send + 'static,
    ) -> Self {
        let progress = Arc::<Progress>::default();
        let (tell, told) = channel();
        let shared = Arc::clone(&progress);
        thread::spawn(move || {
            let _nobody_waiting = tell.send(task(&shared));
            // A bounce reports at most 99 until its checked files and
            // complete edit are on the line. Stop can still discard them.
            shared.done.fetch_max(100, Ordering::Release);
        });
        Self {
            progress,
            seen: None,
            told,
        }
    }

    /// In percent.
    pub(crate) fn progress(&self) -> u32 {
        self.progress.done.load(Ordering::Acquire).min(100)
    }

    /// The plugins that have to start before it can begin, while there are any.
    pub(crate) fn waits_for(&self) -> Option<String> {
        self.progress.waits_for().clone()
    }

    /// Whether it waits for something else than the last time, or for nothing more.
    pub(crate) fn has_moved(&mut self) -> bool {
        let now = self.waits_for();
        std::mem::replace(&mut self.seen, now) != self.seen
    }

    /// Stop, and wait until nothing is left of it. It takes one more block.
    pub(crate) fn abandon(self) {
        self.progress.stop();
        let _gone = self.told.recv_timeout(Duration::from_secs(2));
    }

    /// The result, `None` if it was stopped, or what went wrong. Until it is over
    /// there is no answer.
    pub(crate) fn ended(&self) -> Option<Result<Option<Done>, String>> {
        match self.told.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("the export stopped unexpectedly".into())),
        }
    }
}

impl<Done> Drop for Job<Done> {
    /// Nobody wants it any more, so it stops and clears away what it wrote.
    fn drop(&mut self) {
        self.progress.stop();
    }
}

/// Wait until every plugin either runs or never will, and say meanwhile what for. A
/// plugin can take minutes to be found and started, so it is the rack that gives one up
/// and not the clock. Returns the names of those that won't run, and why, or `None` if
/// nobody wants the export any more.
fn started(project: &Project, rack: &mut dyn Rack, progress: &Progress) -> Option<Vec<String>> {
    while !progress.is_stopped() {
        // Whatever it has to say is in how they are doing.
        let _news = rack.news();
        let (mut starting, mut without) = (vec![], vec![]);
        for plugin in project.plugins() {
            match rack.condition(plugin.number) {
                Condition::Starting => starting.push(plugin.name),
                Condition::Running => {}
                Condition::Missing => without.push(plugin.name.to_owned()),
                Condition::Stopped(why) => without.push(format!("{}: {why}", plugin.name)),
            }
        }
        let waits_for = match *starting {
            [] => None,
            [only] => Some(only.to_owned()),
            [first, ref others @ ..] => Some(format!("{first} and {} more", others.len())),
        };
        let is_over = waits_for.is_none();
        *progress.waits_for() = waits_for;
        if is_over {
            return Some(without);
        }
        thread::sleep(Duration::from_millis(10));
    }
    None
}

/// What an export and a bounce have in common. Play with a private
/// rack and observe the same failures, including those on disk.
struct Prepared<'a> {
    project: &'a Project,
    rack: &'a dyn Rack,
    song: model::Song,
    built: Built,
    without: Vec<String>,
    on_disk: Vec<(String, sound::Sound)>,
}

impl<'a> Prepared<'a> {
    fn new(
        project: &'a Project,
        rate: u32,
        (rack, library): (&'a mut dyn Rack, &Offline),
        progress: &Progress,
    ) -> Result<Option<Self>, String> {
        let song = project.song(rate).map_err(|error| error.to_string())?;
        let Some(mut without) = started(project, rack, progress) else {
            return Ok(None);
        };
        let (sounds, silent) = all_of(project, rate, library);
        if progress.is_stopped() {
            return Ok(None);
        }
        without.extend(silent);
        let find = |id| sounds.get(&id).cloned();
        let called = |file: &project::Sound| Some((file.name.clone(), find(file.id.get())?));
        let on_disk = project
            .heard_sounds()
            .filter_map(called)
            .filter(|(_, sound)| sound.whole().is_none())
            .collect();
        let built = built(project, rate, None, (rack, &find))?;
        without.extend(built.unheard.iter().map(|port| port.name.clone()));
        for &(track, device) in &built.missing {
            if let Some(t) = project.strip(track)
                && t.devices.get(device).is_some_and(|d| d.kind == "sampler")
            {
                without.push(format!("Sampler on {}", t.name));
            } else if let Some(number) = project.plugged(track, device)
                && rack.condition(number) == Condition::Running
            {
                without.push(built.names[track][device].0.clone());
            }
        }
        Ok(Some(Self {
            project,
            rack,
            song,
            built,
            without,
            on_disk,
        }))
    }

    fn play(
        self,
        until: Quarters,
        crew: &Helpers,
        progress: &Progress,
        mut write: impl FnMut(usize, &[Frame]) -> io::Result<()>,
    ) -> Result<Option<Rendered>, String> {
        let Self {
            project,
            song,
            built,
            rack,
            on_disk,
            ..
        } = self;
        let Built { rig, names, .. } = built;
        let outlets = rig.outlets.clone();
        let failure_of = || {
            let mut all = on_disk.iter();
            all.find_map(|(name, sound)| Some(format!("{name}: {}", sound.trouble()?)))
        };
        let mut trouble = None;
        let rendered = render(&song, rig, until, Some(&crew.0), |index, sound| {
            if index == 0 {
                trouble = failure_of();
                if progress.is_stopped() || trouble.is_some() {
                    return ControlFlow::Break(());
                }
            }
            match write(index, sound) {
                Ok(()) => ControlFlow::Continue(()),
                Err(error) => {
                    trouble = Some(error.to_string());
                    ControlFlow::Break(())
                }
            }
        });
        let rendered = rendered.map_err(|error| {
            let SessionError::Failed { node, at } = error else {
                return explain(project, &error);
            };
            let device = outlets.iter().find(|&&(_, outlet, _)| outlet == node);
            let place = device.and_then(|&(id, ..)| place(project, id));
            let Some((track, device)) = place else {
                return error.to_string();
            };
            let (name, _) = &names[track][device];
            failure(project, (track, device, name), at, rack)
        })?;
        if let Some(why) = trouble.or_else(failure_of) {
            return Err(why);
        }
        Ok(rendered)
    }
}

fn export(
    project: &Project,
    sample_rate: u32,
    (rack, sounds): (&mut dyn Rack, &Offline),
    into: &Path,
    progress: &Progress,
) -> Result<Option<Exported>, String> {
    let failed = |error: io::Error| error.to_string();
    let Some(ready) = Prepared::new(project, sample_rate, (rack, sounds), progress)? else {
        return Ok(None);
    };
    let without = ready.without.clone();
    let end = ready.song.tempo().frame_at(project.end());
    let whole = end.map_err(|error| error.to_string())?.get().max(1);

    let folder = new_folder(into, &file_name(&project.name, "Untitled")).map_err(failed)?;
    let mut names = vec!["Mix.wav".to_owned()];
    let tracks = (1..).zip(&project.tracks);
    // One that goes into another is heard in the stem of that one.
    for (number, track) in tracks.filter(|(_, track)| track.into.is_none()) {
        // The number keeps two tracks with one name apart.
        names.push(format!("{number} {}.wav", file_name(&track.name, "Track")));
    }
    let paths: Vec<_> = names.iter().map(|name| folder.join(name)).collect();
    let mut made = Made::in_folder(&folder);
    let rendered = made
        .open_all(&paths, sample_rate)
        .map_err(failed)
        .and_then(|mut files| {
            let crew = helpers();
            let mut frames = 0_i64;
            let printed = ready.play(project.end(), &crew, progress, |index, sound| {
                if index == 0 {
                    frames = frames.saturating_add(i64::try_from(sound.len()).unwrap_or(0));
                    let percent = u32::try_from(frames.saturating_mul(100) / whole).unwrap_or(100);
                    progress.done.fetch_max(percent.min(100), Ordering::Relaxed);
                }
                files[index].write(sound)
            })?;
            let Some(rendered) = printed else {
                return Ok(None);
            };
            for file in files {
                file.finish(rendered.frames).map_err(failed)?;
            }
            Ok(Some(Exported::new(
                folder.clone(),
                rendered,
                sample_rate,
                &without,
            )))
        });
    made.complete = matches!(rendered, Ok(Some(_)));
    rendered
}

fn explain(project: &Project, error: &SessionError) -> String {
    if let SessionError::TooFast(id) = error
        && let Some(file) = project.sound(project::Id::numbered(*id))
    {
        return format!(
            "the anchors in {} need more than eight recording frames per output frame",
            file.name
        );
    }
    error.to_string()
}

/// The track and the place in its chain of the device that the song has this id for.
fn place(project: &Project, id: u64) -> Option<(usize, usize)> {
    let mut chains = project.strips().enumerate();
    chains.find_map(|(track, strip)| {
        let mut devices = strip.devices.iter();
        let device = devices.position(|device| device.id.get() == id)?;
        Some((track, device))
    })
}

/// Which device failed and where in the song, and why if anybody knows. Silence in
/// its place would be in the file, and nobody would have been told.
fn failure(
    project: &Project,
    (track, device, name): (usize, usize, &str),
    at: Quarters,
    rack: &dyn Rack,
) -> String {
    let whose = project.tracks.get(track);
    let whose = whose.map_or("Mix", |track| &track.name);
    let at = point(at, &project.meters().unwrap_or_default());
    let plugin = project.plugged(track, device);
    let why = match plugin.map(|number| rack.condition(number)) {
        Some(Condition::Stopped(why)) => format!(": {why}"),
        _ => String::new(),
    };
    format!("{name} on {whose} failed at {at}{why}")
}

/// Threads that help with this one export. Playing comes first, so they are
/// ordinary ones.
fn helpers() -> Helpers {
    let count = thread::available_parallelism().map_or(1, NonZero::get) / 2;
    let crew = Crew::new(count, 0.0);
    for helper in 0..crew.size() {
        let crew = Arc::clone(&crew);
        thread::spawn(move || crew.help(helper));
    }
    Helpers(crew)
}

/// They go home when this is gone.
struct Helpers(Arc<Crew>);

impl Drop for Helpers {
    fn drop(&mut self) {
        self.0.dismiss();
    }
}

/// A folder that wasn't there before.
fn new_folder(into: &Path, name: &str) -> io::Result<PathBuf> {
    let mut number = 1;
    loop {
        let folder = into.join(match number {
            1 => name.to_owned(),
            _ => format!("{name} {number}"),
        });
        match fs::create_dir(&folder) {
            Err(error) if error.kind() == ErrorKind::AlreadyExists && number < 1_000 => number += 1,
            made => return made.map(|()| folder),
        }
    }
}

/// A name from a song, which may come from anyone, as part of a file name that
/// works on every system and never leads anywhere else.
fn file_name(name: &str, otherwise: &str) -> String {
    let safe = |letter: char| match letter {
        '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
        letter if letter.is_control() => '-',
        letter => letter,
    };
    let name: String = name.chars().map(safe).take(60).collect();
    let name = name.trim_matches([' ', '.']);
    if name.is_empty() { otherwise } else { name }.to_owned()
}

/// Only files that this export actually created, even when writing the first
/// bytes of one failed.
struct Made<'a> {
    folder: &'a Path,
    files: Vec<&'a Path>,
    complete: bool,
}

impl<'a> Made<'a> {
    fn in_folder(folder: &'a Path) -> Self {
        Self {
            folder,
            files: vec![],
            complete: false,
        }
    }

    fn open_all(&mut self, paths: &'a [PathBuf], sample_rate: u32) -> io::Result<Vec<Wave>> {
        let open = |path: &'a PathBuf| {
            let file = File::create_new(path)?;
            self.files.push(path);
            Wave::new(file, sample_rate)
        };
        paths.iter().map(open).collect()
    }
}

impl Drop for Made<'_> {
    fn drop(&mut self) {
        if self.complete {
            return;
        }
        for path in &self.files {
            let _left = fs::remove_file(path);
        }
        let _not_empty = fs::remove_dir(self.folder);
    }
}

/// A file of sound, in 32-bit floating point and stereo.
struct Wave {
    file: BufWriter<File>,
    sample_rate: u32,
}

impl Wave {
    fn new(file: File, sample_rate: u32) -> io::Result<Self> {
        let mut file = BufWriter::new(file);
        file.write_all(&[0; HEADER as usize])?;
        Ok(Self { file, sample_rate })
    }

    fn write(&mut self, sound: &[Frame]) -> io::Result<()> {
        for sample in sound.iter().flatten() {
            self.file.write_all(&sample.to_le_bytes())?;
        }
        Ok(())
    }

    /// Cut it off where the sound ends, and say what is in it.
    fn finish(mut self, frames: usize) -> io::Result<()> {
        let too_long = || io::Error::new(ErrorKind::FileTooLarge, "it is too long for a file");
        let frames = u32::try_from(frames).map_err(|_| too_long())?;
        let bytes = frames.checked_mul(8).ok_or_else(too_long)?;
        let whole = bytes.checked_add(HEADER).ok_or_else(too_long)?;
        let rate = self.sample_rate;
        let mut header = vec![];
        header.extend(b"RIFF");
        header.extend((whole - 8).to_le_bytes());
        header.extend(b"WAVEfmt ");
        header.extend(18_u32.to_le_bytes());
        // Floating point, two channels, and nothing more to say about it.
        header.extend(3_u16.to_le_bytes());
        header.extend(2_u16.to_le_bytes());
        header.extend(rate.to_le_bytes());
        header.extend(rate.saturating_mul(8).to_le_bytes());
        header.extend(8_u16.to_le_bytes());
        header.extend(32_u16.to_le_bytes());
        header.extend(0_u16.to_le_bytes());
        header.extend(b"fact");
        header.extend(4_u32.to_le_bytes());
        header.extend(frames.to_le_bytes());
        header.extend(b"data");
        header.extend(bytes.to_le_bytes());
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(&header)?;
        self.file.flush()?;
        let file = self.file.get_ref();
        file.set_len(whole.into())?;
        sound::make_last(file)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lost_export_is_distinct_from_one_still_running() {
        let (tell, told) = channel();
        let export = Export {
            progress: Arc::default(),
            seen: None,
            told,
        };
        assert!(export.ended().is_none());
        drop(tell);
        assert!(matches!(export.ended(), Some(Err(_))));
    }

    #[test]
    fn a_result_sent_before_the_export_thread_left_still_counts() {
        let (tell, told) = channel();
        let export = Export {
            progress: Arc::default(),
            seen: None,
            told,
        };
        tell.send(Ok(None)).unwrap();
        drop(tell);
        assert!(matches!(export.ended(), Some(Ok(None))));
    }

    #[test]
    fn a_cut_tail_is_reported_alongside_missing_plugins() {
        let rendered = Rendered {
            frames: 1_440_000,
            run_up: 0,
            rings_on: true,
        };
        let done = Exported::new("Jam".into(), rendered, 48_000, &["Echo".into()]);
        assert_eq!(done.notice, "Exported to Jam");
        assert_eq!(
            done.warning.as_deref(),
            Some("Exported without Echo · Export tail cut short")
        );
    }

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn a_failed_export_removes_only_files_it_created() {
        let folder = format!("studio-export-conflict-{}", std::process::id());
        let folder = new_folder(&std::env::temp_dir(), &folder).unwrap();
        let paths = ["Mix.wav", "1 Bass.wav", "2 Pad.wav"].map(|name| folder.join(name));
        for path in &paths[1..] {
            fs::write(path, "precious").unwrap();
        }
        let mut made = Made::in_folder(&folder);
        let result = made.open_all(&paths, 48_000);
        assert!(matches!(result, Err(error) if error.kind() == ErrorKind::AlreadyExists));
        drop(made);
        assert!(!paths[0].exists());
        for path in &paths[1..] {
            assert_eq!(fs::read_to_string(path).unwrap(), "precious");
            fs::remove_file(path).unwrap();
        }
        fs::remove_dir(folder).unwrap();
    }
}
