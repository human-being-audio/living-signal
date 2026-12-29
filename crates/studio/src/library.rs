//! The sounds that a song plays, and where they come from. They are read on threads of
//! their own, because a disk can take its time.

mod adding;
mod choosing;
pub(crate) use choosing::Incoming;
mod lanes;
mod presets;
mod samples;
mod source;
#[cfg(all(test, not(target_family = "wasm")))]
mod tests;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError, Weak,
        mpsc::{Receiver, Sender, channel},
    },
    thread,
};

use headless::LaunchPages;
use project::{Checked, Id, Project};
use sound::{Originals, Pages, Sound};

use crate::studio::Pick;
use adding::{add_pick, read};
pub(crate) use adding::{audition, sample_file};
use source::{Disk, File, Source, Ticket, shape};

/// Extra original PCM and its two attack lists and peak table.
/// Twenty minutes at 96 kHz stereo, including worst-case indexes, fits.
const ORIGINAL_BYTES: usize = 1 << 30;
const ORIGINAL_FILES: usize = 256;

/// The room for parts of long sounds. It is only taken once a song has some. Half of it
/// keeps the beginnings of 1,024 pieces, and the rest is what forty of them need to play.
const PAGE_BYTES: usize = 256 << 20;

/// How many files are read at once.
const READERS: usize = 4;

/// How it is going with a sound.
#[derive(Clone, Debug)]
pub enum Reading {
    /// It takes another moment.
    Begun,
    Ready(Sound),
    /// It can't be played, and why.
    Missing(String),
}

/// A sound that somebody wants, once it has been read.
pub(crate) type Added = Result<(project::Sound, Sound), String>;

/// What a reader has to say.
enum Answer<For> {
    /// The ticket identifies the request, even across two rate changes.
    Known(Weak<Ticket>, Result<File, String>),
    New(PathBuf, For, Weak<()>, Added),
    Sample(
        Weak<headless::sampler::Request>,
        Option<headless::sampler::Prepared>,
    ),
}

type Job<For> = Box<dyn FnOnce() -> Answer<For> + Send>;

/// The line to the readers, and the one back.
type Readers<For> = (Sender<Job<For>>, Receiver<Answer<For>>);

/// What has happened since the last time.
pub(crate) struct News<For> {
    /// Files that somebody has added, and what for.
    pub(crate) added: Vec<(PathBuf, For, Added)>,
    /// Some more can't be played. It is said once all have been tried.
    pub(crate) lacks_more: bool,
    /// There are more than before, and nothing is on its way.
    pub(crate) is_complete: bool,
    /// The preview changed without replacing a playing view.
    pub(crate) previewed: bool,
}

pub(crate) struct Library<For> {
    /// The sample rate that all of them are at.
    rate: u32,
    generation: Arc<()>,
    /// By their hashes.
    known: HashMap<String, File>,
    /// Extra files kept just to draw the nearby take lanes.
    lanes: BTreeSet<String>,
    sped: BTreeSet<Id>,
    originals: Originals,
    pressure: bool,
    /// The hashes of those that are named because their disk was too slow.
    gaps: BTreeSet<String>,
    /// Where each came from, for as long as it isn't beside a song.
    origins: BTreeMap<String, PathBuf>,
    readers: Option<Readers<For>>,
    samples: samples::Samples,
    /// The files that are being read, but are not in the song yet.
    coming: Vec<PathBuf>,
    has_more: bool,
    lacks_more: bool,
    disk: Disk,
}

impl<For: Send + 'static> Library<For> {
    pub(crate) fn new(checked: Checked) -> Self {
        let pages = Pages::new(PAGE_BYTES);
        let originals = Originals::new(ORIGINAL_BYTES, ORIGINAL_FILES);
        Self::with_pool(Disk { checked, pages }, originals)
    }

    /// Open and recovery discard file authorizations but retain the same
    /// allowance as any outgoing stages, workers or offline renders.
    pub(crate) fn fresh(&self) -> Self {
        Self::with_pool(self.disk.clone(), self.originals.clone())
    }

    fn with_pool(disk: Disk, originals: Originals) -> Self {
        Self {
            rate: 0,
            generation: Arc::new(()),
            known: HashMap::new(),
            lanes: BTreeSet::new(),
            sped: BTreeSet::new(),
            originals,
            pressure: false,
            gaps: BTreeSet::new(),
            origins: BTreeMap::new(),
            readers: None,
            samples: samples::Samples::default(),
            coming: vec![],
            has_more: false,
            lacks_more: false,
            disk,
        }
    }

    pub(crate) const fn origins(&self) -> &BTreeMap<String, PathBuf> {
        &self.origins
    }

    /// A sound is somewhere else as well, and what was here is gone.
    pub(crate) fn forget_origin(&mut self, hash: &str) {
        self.origins.remove(hash);
    }

    pub(crate) fn came_from(&mut self, origins: BTreeMap<String, PathBuf>) {
        self.origins.extend(origins);
    }

    /// Where a sound could be, for a song that is here.
    pub(crate) fn places(&self, sound: &project::Sound, song: Option<&Path>) -> Vec<PathBuf> {
        let beside = song.into_iter().flat_map(|song| sound.places(song));
        let origin = self.origins.get(&sound.hash).cloned();
        beside.chain(origin).collect()
    }

    /// Have every sound that a clip or sampler plays.
    pub(crate) fn want(&mut self, project: &Project, song: Option<&Path>, rate: u32) {
        self.want_for(project, song, rate, project.sped_sounds());
        self.want_samples(project);
    }

    fn want_for(&mut self, project: &Project, song: Option<&Path>, rate: u32, sped: BTreeSet<Id>) {
        self.set_rate(rate);
        self.sped = sped;
        if std::mem::take(&mut self.pressure) {
            // Make room on retry without changing an active file. A
            // retiring stage or export keeps its own reservation.
            let needed: BTreeSet<_> = project
                .heard_sounds()
                .filter(|file| self.sped.contains(&file.id))
                .map(|file| file.hash.as_str())
                .collect();
            for (hash, known) in &mut self.known {
                if !needed.contains(hash.as_str()) {
                    known.release_preview();
                }
            }
        }
        if self.disk.pages.is_full() {
            // Those that no clip plays any more must not keep others out.
            let played: BTreeSet<_> = project.heard_sounds().map(|file| &file.hash).collect();
            self.known
                .retain(|hash, known| played.contains(hash) || !known.is_long());
        }
        for file in project.heard_sounds() {
            self.lanes.remove(&file.hash);
            self.request(file, song, self.sped.contains(&file.id));
            self.lacks_more |= matches!(self.reading_file(file), Some(Reading::Missing(_)));
        }
    }

    fn set_rate(&mut self, rate: u32) {
        if self.rate != rate {
            self.known.clear();
            self.lanes.clear();
            self.has_more = false;
            self.lacks_more = false;
            self.generation = Arc::new(());
            self.rate = rate;
        }
    }

    fn request(&mut self, file: &project::Sound, song: Option<&Path>, original: bool) {
        let entry = match self.known.get_mut(&file.hash) {
            Some(entry) => entry,
            None => self.known.entry(file.hash.clone()).or_default(),
        };
        if !entry.request(file, original) {
            return;
        }
        let Some(ticket) = entry.pending.as_ref() else {
            return;
        };
        let wanted = ticket.wanted;
        let ticket = Arc::downgrade(ticket);
        let source = Source {
            ready: entry.snapshot(),
            places: self.places(file, song),
        };
        let hash = file.hash.clone();
        let rate = self.rate;
        let disk = self.disk.clone();
        let originals = self.originals.clone();
        self.ask(Box::new(move || {
            let read = if ticket.strong_count() == 0 {
                Err(String::new())
            } else {
                source.load(&hash, rate, wanted, &disk, &originals)
            };
            Answer::Known(ticket, read)
        }));
    }

    /// Prepare a preview without replacing an ordinary playback view.
    pub(crate) fn preview(
        &mut self,
        file: &project::Sound,
        song: Option<&Path>,
        rate: u32,
    ) -> Result<Option<Sound>, String> {
        self.set_rate(rate);
        self.request(file, song, true);
        let Some(known) = self.known.get(&file.hash) else {
            return Ok(None);
        };
        match known.reading(Some(shape(file))) {
            Reading::Begun => Ok(None),
            Reading::Missing(why) => Err(why.clone()),
            Reading::Ready(view) => Ok(view.original(file.rate).cloned()),
        }
    }

    /// Those that were missing can be there by now.
    pub(crate) fn look_again(&mut self) {
        self.samples.again();
        // One can have failed since anybody looked.
        self.known
            .retain(|_, file| !file.has_failed() && file.retry());
    }

    /// The song starts again. So say it again if a disk is too slow.
    pub(crate) fn forget_gaps(&mut self) {
        for known in self.known.values_mut() {
            known.has_gaps = false;
        }
    }

    /// Read a file that isn't in the song yet.
    pub(crate) fn read(&mut self, path: PathBuf, what_for: For) {
        self.add(path, what_for, None);
    }

    pub(crate) fn picked(&mut self, pick: Pick, what_for: For) {
        self.add(pick.path.clone(), what_for, Some(pick));
    }

    fn add(&mut self, path: PathBuf, what_for: For, pick: Option<Pick>) {
        let rate = self.rate;
        let generation = Arc::downgrade(&self.generation);
        self.coming.push(path.clone());
        let disk = self.disk.clone();
        self.ask(Box::new(move || {
            let read = match pick {
                None => read(&path, rate, &disk, None),
                Some(pick) => add_pick(&pick, rate, disk.pages),
            };
            Answer::New(path, what_for, generation, read)
        }));
    }

    fn ask(&mut self, job: Job<For>) {
        let (jobs, _) = self.readers.get_or_insert_with(|| {
            let ((jobs, asked), (tell, answers)) = (channel::<Job<For>>(), channel());
            let asked = Arc::new(Mutex::new(asked));
            for _ in 0..READERS {
                let (asked, tell) = (Arc::clone(&asked), tell.clone());
                thread::spawn(move || {
                    loop {
                        let next = asked.lock().unwrap_or_else(PoisonError::into_inner).recv();
                        let Ok(job) = next else { return };
                        if tell.send(job()).is_err() {
                            return;
                        }
                    }
                });
            }
            (jobs, answers)
        });
        let _gone = jobs.send(job);
    }

    pub(crate) fn news(&mut self) -> News<For> {
        let mut added = vec![];
        let mut previewed = false;
        let answers = self.readers.as_ref();
        let answers: Vec<_> = answers.map_or(vec![], |(_, answers)| answers.try_iter().collect());
        for answer in answers {
            match answer {
                Answer::Sample(ticket, result) => {
                    self.has_more |= self.samples.receive(&ticket, result);
                }
                Answer::Known(ticket, result) => {
                    previewed |= self.receive(&ticket, result);
                }
                Answer::New(path, what_for, generation, read) => {
                    // The same file can be there more than once.
                    if let Some(at) = self.coming.iter().position(|coming| *coming == path) {
                        self.coming.remove(at);
                    }
                    if let Ok((about, sound)) = &read {
                        self.origins.insert(about.hash.clone(), path.clone());
                        if Weak::ptr_eq(&generation, &Arc::downgrade(&self.generation)) {
                            self.lanes.remove(&about.hash);
                            let entry = self.known.entry(about.hash.clone()).or_default();
                            entry.dropped(sound, shape(about));
                        }
                    }
                    added.push((path, what_for, read));
                }
            }
        }
        for known in self.known.values_mut() {
            self.lacks_more |= known.has_failed();
        }
        let is_settled = !self.is_reading();
        News {
            added,
            previewed,
            lacks_more: is_settled && std::mem::take(&mut self.lacks_more),
            is_complete: is_settled && std::mem::take(&mut self.has_more),
        }
    }

    fn receive(&mut self, ticket: &Weak<Ticket>, result: Result<File, String>) -> bool {
        let Some(request) = ticket.upgrade() else {
            return false;
        };
        let Some(known) = self.known.get_mut(&request.hash) else {
            return false;
        };
        if !known
            .pending
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, &request))
        {
            return false;
        }
        let preview = self.lanes.contains(&request.hash)
            || (matches!(known.playback, Reading::Ready(_)) && !self.sped.contains(&request.id));
        match result {
            Ok(loaded) => *known = loaded,
            Err(why) => known.failed(why),
        }
        self.pressure |= known.full;
        if !preview {
            let wanted = self
                .sped
                .contains(&request.id)
                .then_some(request.wanted)
                .flatten();
            self.lacks_more |= matches!(known.reading(wanted), Reading::Missing(_));
            self.has_more |= matches!(known.playback, Reading::Ready(_));
        }
        preview
    }

    /// The hashes of all sounds to name because their disk was too slow, if any of them has
    /// its first gap now. Those that somebody has seen named already are left out.
    pub(crate) fn new_gaps(&mut self, are_shown: bool) -> Option<BTreeSet<String>> {
        // Look at each, and not only at the first one that has some.
        let known = self.known.iter_mut();
        let new = known.filter_map(|(hash, file)| file.has_first_gaps().then(|| hash.clone()));
        let new: Vec<_> = new.collect();
        if new.is_empty() {
            return None;
        }
        if !are_shown {
            self.gaps.clear();
        }
        self.gaps.extend(new);
        Some(self.gaps.clone())
    }

    pub(crate) fn has_long_files(&self) -> bool {
        self.disk.pages.has_files()
    }

    /// Device identity ignores offsets, the current bar and the tempo.
    /// Plan launches separately so an edit can move a start on its own.
    pub(crate) fn launches(
        &self,
        project: &Project,
        song: &model::Song,
        scenes: &[model::Scene],
        pads: &project::Pads,
        start: Option<timing::Quarters>,
    ) -> Option<Box<LaunchPages>> {
        if !self.has_long_files() {
            return None;
        }
        let mut pages =
            LaunchPages::new(&self.disk.pages, song, scenes, pads, &self.finder(project));
        if let Some(start) = start {
            pages.at_rest(song, start, project.looping());
        }
        Some(Box::new(pages))
    }

    /// Whether any sound of the song is on its way.
    pub(crate) fn is_reading(&self) -> bool {
        self.known
            .iter()
            .any(|(hash, file)| file.pending.is_some() && !self.lanes.contains(hash))
            || self.samples.waiting() != 0
    }

    /// How many files are being read, for the song or to be added to it.
    pub(crate) fn on_their_way(&self) -> usize {
        let known = self.known.values();
        let known = known.filter(|file| file.pending.is_some());
        self.coming.len() + known.count() + self.samples.waiting()
    }

    /// The files that are being read, but are not in the song yet, in the order in which
    /// somebody has asked for them.
    pub(crate) fn coming(&self) -> &[PathBuf] {
        &self.coming
    }

    /// How it is going with a sound of a song.
    pub(crate) fn reading(&self, project: &Project, sound: Id) -> Option<&Reading> {
        self.reading_file(project.sound(sound)?)
    }

    pub(crate) fn reading_file(&self, file: &project::Sound) -> Option<&Reading> {
        self.reading_for(file, self.sped.contains(&file.id))
    }

    pub(crate) fn reading_for(&self, file: &project::Sound, sped: bool) -> Option<&Reading> {
        let wanted = sped.then(|| shape(file));
        Some(self.known.get(&file.hash)?.reading(wanted))
    }

    /// Resolve each file once when a new rig needs the whole library.
    pub(crate) fn finder<'a>(&'a self, project: &'a Project) -> impl Fn(u64) -> Option<Sound> + 'a {
        let file = project.sound_index();
        let sped = project.sped_sounds();
        move |id| {
            let file = file(Id::numbered(id))?;
            let wanted = sped.contains(&file.id).then(|| shape(file));
            let known = self.known.get(&file.hash)?;
            match known.reading(wanted) {
                Reading::Ready(view) => Some(view.clone()),
                Reading::Begun | Reading::Missing(_) => known.playback_only(),
            }
        }
    }
}

/// An edit may still be refused by the running engine. Remember
/// exactly the entries it would have replaced until it is accepted.
pub(crate) struct Staged {
    replaced: bool,
    hash: String,
    file: Option<File>,
    origin: Option<PathBuf>,
}

impl<For: Send + 'static> Library<For> {
    pub(crate) fn stage(
        &mut self,
        about: &project::Sound,
        view: Sound,
        path: &Path,
        existing: Option<&Path>,
        song: Option<&Path>,
    ) -> Option<Staged> {
        let hash = &about.hash;
        if let Some(path) = existing
            && self.places(about, song).iter().any(|p| p == path)
            && let Some((known, size)) = self.known.get(hash).and_then(File::snapshot)
            && size == shape(about)
            && known.trouble().is_none()
        {
            return None;
        }
        let file = self
            .known
            .insert(hash.clone(), File::ready(view, shape(about)));
        let origin = self.origins.insert(hash.clone(), path.to_owned());
        Some(Staged {
            replaced: true,
            hash: hash.clone(),
            file,
            origin,
        })
    }

    pub(crate) fn unstage(&mut self, staged: Staged) {
        let Staged {
            hash,
            file,
            origin,
            replaced,
        } = staged;
        self.origins.remove(&hash);
        if replaced {
            self.known.remove(&hash);
            if let Some(old) = file {
                self.known.insert(hash.clone(), old);
            }
        }
        if let Some(path) = origin {
            self.origins.insert(hash, path);
        }
    }
}

/// An export owns the views and shares the same admission limits.
pub(crate) struct Offline {
    files: HashMap<String, Source>,
    originals: Originals,
    pages: Pages,
}

impl Offline {
    /// A second print of the same sound can use an existing file,
    /// provided the bytes are still there. Check on the worker.
    pub(crate) fn existing(&self, hash: &str) -> Option<PathBuf> {
        let checked = Checked::default();
        self.files
            .get(hash)?
            .places
            .iter()
            .find(|place| checked.hash_of(place).as_deref().ok() == Some(hash))
            .cloned()
    }

    /// A worker reads its own finished recording before the edit reaches
    /// the studio. It shares the ordinary limits on long sounds.
    pub(crate) fn recording(&self, path: &Path, rate: u32) -> Added {
        let disk = Disk {
            checked: Checked::default(),
            pages: self.pages.clone(),
        };
        read(path, rate, &disk, None)
    }
}

/// Every sound, by id, and why any that are missing couldn't be read.
pub(crate) fn all_of(
    project: &Project,
    rate: u32,
    known: &Offline,
) -> (HashMap<u64, Sound>, Vec<String>) {
    all_wanted(project, rate, known, &project.sped_sounds())
}

fn all_wanted(
    project: &Project,
    rate: u32,
    known: &Offline,
    sped: &BTreeSet<Id>,
) -> (HashMap<u64, Sound>, Vec<String>) {
    let (mut all, mut without) = (HashMap::new(), vec![]);
    let mut mixed = None;
    // Nobody goes by what was known of a file before.
    let disk = Disk {
        checked: Checked::default(),
        pages: known.pages.clone(),
    };
    for sound in project.heard_sounds() {
        let wanted = sped.contains(&sound.id).then(|| shape(sound));
        let read = match known.files.get(&sound.hash) {
            Some(source) => source.load(&sound.hash, rate, wanted, &disk, &known.originals),
            None => Err("nobody knows where it is".into()),
        };
        let why = match &read {
            Ok(file) => match file.reading(wanted) {
                Reading::Ready(view) => {
                    all.insert(sound.id.get(), view.clone());
                    continue;
                }
                Reading::Missing(why) => why.clone(),
                Reading::Begun => "the original sound is not ready".to_owned(),
            },
            Err(why) => why.clone(),
        };
        // Export keeps reporting the failed original. An ordinary piece
        // of the same file can still use the authenticated conversion.
        if wanted.is_some()
            && mixed
                .get_or_insert_with(|| mixed_files(project))
                .contains(&sound.id)
        {
            let old = || {
                let (view, _) = known.files.get(&sound.hash)?.ready.as_ref()?;
                (view.rate() == rate).then(|| view.playback_only())
            };
            if let Some(view) = read.ok().and_then(|file| file.playback_only()).or_else(old) {
                all.insert(sound.id.get(), view);
            }
        }
        without.push(format!("{}: {why}", sound.name));
    }
    (all, without)
}

/// Include either side of a join. The extra walk is needed only if
/// an original could not be prepared during export.
fn mixed_files(project: &Project) -> BTreeSet<Id> {
    // A request for original PCM alone cannot be met by an ordinary
    // reading. Keep that fallback only if the score uses both.
    let changed = project.sped_sounds();
    project
        .clips
        .iter()
        .flat_map(|clip| &clip.sounds)
        .flat_map(project::Cut::file_speeds)
        .filter_map(|(id, speed)| {
            (speed == model::Speed::NORMAL && changed.contains(&id)).then_some(id)
        })
        .collect()
}

impl<For: Send + 'static> Library<For> {
    /// What is known of the sounds of a song, for [`all_of`].
    pub(crate) fn offline(&self, project: &Project, song: Option<&Path>) -> Offline {
        let known = |sound: &project::Sound| {
            let ready = self.known.get(&sound.hash).and_then(File::snapshot);
            let places = self.places(sound, song);
            (sound.hash.clone(), Source { places, ready })
        };
        Offline {
            files: project.heard_sounds().map(known).collect(),
            originals: self.originals.clone(),
            pages: self.disk.pages.clone(),
        }
    }
}
