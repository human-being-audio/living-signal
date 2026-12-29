use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::{self, ErrorKind},
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use model::{Performance, Song};
use project::{Id, KeptTake, PendingTake, Project, Recorded, Taken, Unsaved, Vault};
use timing::Quarters;

mod copies;

use crate::takes::{Finished, Held, Waiting, under_way};
use copies::{Copies, SongCopy, Unwritten};

/// How long after something changed it is written down, with whatever else has
/// changed by then.
const PAUSE: Duration = Duration::from_millis(300);

/// An untouched run leaves no take. A refused take must stay distinct from that.
pub(crate) type Take = Result<Song, String>;

pub(crate) fn take_at(
    song: &Song,
    performance: &Performance,
    base: Option<&Project>,
    until: Quarters,
) -> Take {
    let current = performance.take(song, until).map_err(refused)?;
    let Some(base) = base else { return Ok(current) };
    let (original, copy) = restored(song, performance, base)?;
    let restored = copy.take(&original, until).map_err(refused)?;
    let needed = restored
        .changed_tracks()
        .any(|id| song.track_called(id).is_none())
        || restored
            .changed_controls()
            .any(|id| song.control_called(id).is_none());
    if !needed {
        return Ok(current);
    }
    base.check_take_destinations(&current).map_err(refused)?;
    Ok(restored)
}

/// Bring removed parts back in a copy of the performance only. The
/// player and all the devices currently sounding stay where they are.
pub(crate) fn restored(
    song: &Song,
    performance: &Performance,
    base: &Project,
) -> Result<(Song, Performance), String> {
    let original = base
        .song(song.tempo().sample_rate())
        .map_err(refused)?
        .at_pulse(song.pulse().clone());
    let mut copy = performance.clone();
    copy.follow(song, &original, performance.furthest())
        .map_err(refused)?;
    Ok((original, copy))
}

pub(crate) fn refused(why: impl std::fmt::Display) -> String {
    format!("This take can't be captured ({why})")
}

/// Something that would be gone if the program stopped now.
pub(crate) enum Keep {
    Project {
        project: Box<Project>,
        base: Option<Arc<Project>>,
        path: Option<PathBuf>,
        revision: Option<project::SongRevision>,
        unsaved: bool,
        /// Where its sounds came from.
        sounds: BTreeMap<String, PathBuf>,
        /// The takes that aren't in it. One that was just captured is gone from there, so
        /// both are written down together.
        takes: Waiting,
        /// Recordings that the previous copy might still need.
        retired: Vec<PathBuf>,
    },
    /// What has been played by hand in a run up to some beat, and for how many milliseconds
    /// the song was played until then.
    Playing(
        u64,
        Box<(Song, Performance)>,
        Quarters,
        Option<Arc<Project>>,
        Option<u64>,
    ),
    /// The same, because somebody has asked for it.
    Captured(u64, Take),
    /// A run has ended. What was played in it is one of these now, if anything was.
    Ended(u64, Waiting),
    /// There is no longer a running performance to retry. A later
    /// recording needs a separate place in the recovery folder.
    Preserve,
    /// Where the recordings of takes are, by the numbers that those have for them.
    Tapes(BTreeMap<u64, PathBuf>),
    /// Write down whatever there is, and say so.
    Settle(Sender<bool>),
    /// Write down whatever is left, and go.
    Done,
}

/// A complete checkpoint for this run can coexist with an older take
/// which could not be written. Tell the studio both.
pub(crate) struct Report {
    pub(crate) warning: Option<u64>,
    pub(crate) result: Result<(), String>,
    pub(crate) cleanup: Option<&'static str>,
}

/// Writes unsaved work down on a thread of its own, because a disk can take its
/// time.
pub(crate) struct Keeper {
    tell: Sender<Keep>,
    ends: Receiver<Report>,
    thread: Option<JoinHandle<()>>,
}

impl Keeper {
    pub(crate) fn new(mut vault: Vault, source: Option<project::RecoverySource>) -> Self {
        let ((tell, told), (report, ends)) = (channel(), channel());
        let thread = thread::spawn(move || {
            let mut work = Work {
                source,
                ..Work::default()
            };
            while let Ok(keep) = told.recv() {
                let mut next = work.add(keep);
                let due = Instant::now() + PAUSE;
                while next == Next::More {
                    match told.recv_timeout(due.saturating_duration_since(Instant::now())) {
                        Ok(keep) => next = work.add(keep),
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => next = Next::Go,
                    }
                }
                let done = work.write(&mut vault);
                let end = match &done {
                    Ok(record) => {
                        work.retire(&vault, next != Next::More);
                        Report {
                            cleanup: work.cleanup,
                            warning: record.warning,
                            result: work.left_out(),
                        }
                    }
                    Err(error) => Report {
                        cleanup: work.cleanup,
                        warning: None,
                        result: Err(error.to_string()),
                    },
                };
                let _nobody_listening = report.send(end);
                let kept = done.is_ok_and(|record| record.kept);
                for waiting in work.waiting.drain(..) {
                    let _nobody_listening = waiting.send(kept);
                }
                if next == Next::Go {
                    break;
                }
            }
        });
        Self {
            tell,
            ends,
            thread: Some(thread),
        }
    }

    /// For anyone who has something to keep.
    pub(crate) fn line(&self) -> Sender<Keep> {
        self.tell.clone()
    }

    pub(crate) fn keep(&self, keep: Keep) {
        let _over = self.tell.send(keep);
    }

    /// Wait until everything so far is written down.
    pub(crate) fn settle(&self) -> bool {
        let (tell, told) = channel();
        self.keep(Keep::Settle(tell));
        told.recv().unwrap_or(false)
    }

    /// Whether things are kept, or why not. `None` if nothing has happened since the last
    /// time.
    pub(crate) fn ended(&self) -> Option<Report> {
        self.ends.try_iter().last()
    }

    pub(crate) fn finish(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.keep(Keep::Done);
            let _panicked = thread.join();
        }
    }
}

impl Drop for Keeper {
    /// Whatever has been said is written down before this returns.
    fn drop(&mut self) {
        self.finish();
    }
}

/// Only a successful write can warn, and only for the run it kept.
#[derive(Debug, Default)]
struct Receipt {
    kept: bool,
    warning: Option<u64>,
}

#[derive(Default)]
struct Work {
    /// Only this writer can replace the recovered song, even after a retry.
    source: Option<project::RecoverySource>,
    song: Arc<SongCopy>,
    copies: Copies,
    base: Option<Arc<Project>>,
    unsaved: bool,
    /// What is being played by hand, and in which run.
    playing: Option<(u64, Take, Option<Taken>)>,
    takes: Waiting,
    /// Those that can have a file of their own.
    filed: HashSet<Id>,
    /// Those whose file has none of their passes, because they were not cut yet.
    without_passes: HashSet<Id>,
    /// Those that are kept without their passes for good, and why. As long as the program
    /// runs the studio still has the passes.
    only_take: HashMap<Id, String>,
    /// Those that nobody could read back, and why.
    unwritable: HashMap<Id, Unwritten>,
    tapes: BTreeMap<u64, PathBuf>,
    waiting: Vec<Sender<bool>>,
    retired: Vec<PathBuf>,
    // After a failed stop leave the last complete record and its media
    // together. Keep its lock until this session ends.
    separate: bool,
    earlier: Vec<Vault>,
    protected: HashSet<PathBuf>,
    protected_takes: HashSet<Id>,
    review: bool,
    cleanup: Option<&'static str>,
}

/// What to do once something has been taken in.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Next {
    /// Wait a moment for more.
    More,
    Write,
    /// Write, and go.
    Go,
}

impl Work {
    fn add(&mut self, keep: Keep) -> Next {
        match keep {
            Keep::Project {
                project,
                base,
                path,
                revision,
                unsaved,
                sounds,
                takes,
                retired,
            } => {
                let first = self.song.project.is_none();
                self.song = Arc::new(SongCopy {
                    project: Some(*project),
                    path,
                    revision,
                    sounds,
                });
                if first && self.source.is_some() {
                    self.copies.restored = Some(self.song.clone());
                }
                self.unsaved = unsaved;
                self.base = base;
                self.wait_for(takes);
                if !retired.is_empty() {
                    self.retired.extend(retired);
                    return Next::Write;
                }
            }
            Keep::Playing(run, playing, until, base, ran) => {
                let (song, performance) = *playing;
                let take = take_at(&song, &performance, base.as_deref(), until);
                self.playing = Some((run, take, ran.map(under_way)));
            }
            Keep::Captured(run, take) => self.playing = Some((run, take, None)),
            Keep::Ended(ended, takes) => {
                self.wait_for(takes);
                // Another can have begun since.
                self.playing.take_if(|(run, ..)| *run <= ended);
                if self.song.project.is_some() {
                    return Next::Write;
                }
            }
            Keep::Preserve => self.preserve(),
            Keep::Tapes(tapes) => self.tapes = tapes,
            Keep::Settle(waiting) => {
                self.waiting.push(waiting);
                return Next::Write;
            }
            Keep::Done => return Next::Go,
        }
        Next::More
    }

    fn wait_for(&mut self, takes: Waiting) {
        self.filed
            .extend(takes.all.iter().map(|take| take.label.id));
        // Check a new Discard or Redo now, while Undo still owns it.
        self.review |= takes.discarded > self.takes.discarded;
        self.takes = takes;
    }

    /// Leave the copy that there is as it is, with everything that it needs.
    fn preserve(&mut self) {
        self.separate = true;
        self.protected.extend(
            self.tapes
                .values()
                .chain(self.song.sounds.values())
                .cloned(),
        );
        self.protected.extend(self.retired.drain(..));
        self.protected_takes.extend(&self.filed);
    }

    fn write(&mut self, vault: &mut Vault) -> io::Result<Receipt> {
        match self.complete(vault) {
            Ok(record) => {
                self.copies
                    .complete(record.kept.then(|| self.song.clone()))?;
                Ok(record)
            }
            Err(error) => {
                // A take can fail while being made or while being written.
                // Keeping the song alone never clears that error or retires a tape.
                let has_take = self.playing.is_some()
                    || self.takes.failed.is_some()
                    || !self.takes.all.is_empty();
                if has_take
                    && let Err(why) = self.copies.song_alone(
                        vault,
                        &self.song,
                        self.unsaved,
                        self.source.as_ref(),
                    )
                {
                    return Err(io::Error::other(format!(
                        "{error}. The song also could not be kept ({why})"
                    )));
                }
                Err(error)
            }
        }
    }

    fn complete(&mut self, vault: &mut Vault) -> io::Result<Receipt> {
        let next = self.unsaved(vault)?;
        if self.separate {
            let fresh = vault.beside()?;
            self.earlier.push(std::mem::replace(vault, fresh));
            self.separate = false;
        }
        let Some((next, near_limit)) = next else {
            vault.forget()?;
            return Ok(Receipt::default());
        };
        let near_bytes = self.keep(vault, next)?;
        let warning = self
            .playing
            .as_ref()
            .and_then(|(run, ..)| (near_limit || near_bytes).then_some(*run));
        Ok(Receipt {
            kept: true,
            warning,
        })
    }

    /// The record says something about every pass of every take. If that is what makes it too
    /// large, the takes and the song are still kept.
    fn keep(&mut self, vault: &Vault, mut next: Unsaved) -> io::Result<bool> {
        let error = match vault.keep_and_check_size(&next) {
            Ok(near) => return Ok(near),
            Err(error) => error,
        };
        let mut shorter = vec![];
        for KeptTake { label, .. } in &mut next.takes {
            if !std::mem::take(&mut label.passes).is_empty() {
                shorter.push(label.id);
            }
        }
        let is_about_it = matches!(
            error.kind(),
            ErrorKind::FileTooLarge | ErrorKind::InvalidData
        );
        if !is_about_it || shorter.is_empty() {
            return Err(error);
        }
        let near = vault.keep_and_check_size(&next)?;
        let why = error.to_string();
        self.only_take
            .extend(shorter.into_iter().map(|id| (id, why.clone())));
        Ok(near)
    }

    /// Called only after replacing or removing the previous copy. A failed
    /// write leaves both it and all of its files in place for the next try.
    fn retire(&mut self, vault: &Vault, retry: bool) {
        const UNCHECKED: &str =
            "Private files may stay on disk. A recovery record can’t be checked.";
        const LEFT: &str = "Private files are still on disk. They couldn’t be removed.";
        let waiting: HashSet<_> = self.takes.all.iter().map(|take| take.label.id).collect();
        self.unwritable.retain(|id, _| waiting.contains(id));
        self.without_passes.retain(|id| waiting.contains(id));
        self.only_take.retain(|id, _| waiting.contains(id));
        let review = std::mem::take(&mut self.review);
        let defer = self.cleanup.is_some() && !review && !retry;
        // A write can also mean the song is saved and there is nothing
        // to keep. First wait for the song itself and all its takes.
        if self.source.is_some()
            && (defer
                || self.song.project.is_none()
                || self.unwritable.values().any(|take| !take.same_file)
                || !self.only_take.is_empty())
        {
            return;
        }
        // Retire the recovered record before checking which private files
        // are still in use. Keep the lock on failure for an explicit retry.
        if let Some(old) = self.source.take()
            && let Err(still) = old.retire()
        {
            self.source = Some(still);
            self.cleanup =
                Some("The earlier recovery copy couldn't be removed. It may appear again.");
            return;
        }
        let nothing_due = self.retired.is_empty() && self.filed.len() == waiting.len();
        if nothing_due && self.takes.discarded == 0 {
            self.cleanup = None;
            return;
        }
        // A failed check might involve large files. Tidy the take state
        // as usual, but wait for an explicit retry before scanning again.
        if defer {
            return;
        }
        if nothing_due {
            if review || self.cleanup.is_some() {
                self.cleanup = (!vault.can_check_files()).then_some(UNCHECKED);
            }
            return;
        }
        let files = self.retired.iter().filter(|p| !self.protected.contains(*p));
        let ended = self
            .filed
            .difference(&waiting)
            .filter(|id| !self.protected_takes.contains(*id));
        let Some((files, ended)) =
            vault.unshared(files.cloned().collect(), ended.copied().collect())
        else {
            self.cleanup = Some(UNCHECKED);
            return;
        };
        let mut failed = false;
        self.filed.retain(|id| {
            let stays = ended.contains(id) && vault.forget_take(*id).is_err();
            failed |= stays;
            waiting.contains(id) || stays
        });
        self.retired.retain(|path| {
            if !files.contains(path) {
                return false;
            }
            if self
                .tapes
                .values()
                .chain(self.song.sounds.values())
                .any(|place| place == path)
            {
                return true;
            }
            let removed = if path.extension().is_some_and(|ext| ext == "tape") {
                tape::Tape::forget(path)
            } else {
                std::fs::remove_file(path)
            };
            let stays = removed.is_err_and(|error| error.kind() != ErrorKind::NotFound);
            failed |= stays;
            stays
        });
        self.cleanup = failed.then_some(LEFT);
    }

    /// Everything else is kept, but somebody has to know.
    fn left_out(&self) -> Result<(), String> {
        if let Some(Unwritten { why, .. }) = self.unwritable.values().next() {
            return Err(format!("a take can't be written down: {why}"));
        }
        if let Some(why) = self.only_take.values().next() {
            return Err(format!("a take was written down without its passes: {why}"));
        }
        Ok(())
    }

    /// Everything that would be gone. The files that it names are written first, so that no
    /// record names one that isn't there.
    fn unsaved(&mut self, vault: &Vault) -> io::Result<Option<(Unsaved, bool)>> {
        let Some(project) = self.song.project.clone() else {
            return Ok(None);
        };
        let mut near_limit = false;
        let (mut take, mut before, mut taken) = (None, None, None);
        if let Some((_, playing, which)) = &self.playing {
            let playing = playing
                .as_ref()
                .map_err(|why| io::Error::other(why.as_str()))?;
            let result = self.beside(&project, playing).map_err(io::Error::other)?;
            near_limit = result.near_limit;
            (take, before, taken) = (Some(result.project), result.before, *which);
        } else if let Some(why) = &self.takes.failed {
            return Err(io::Error::other(why.as_str()));
        } else if let Some(newest) = self.takes.newest() {
            let label = &newest.label;
            taken = Some(Taken {
                id: label.id,
                played: label.played,
                ran: label.ran,
            });
            // One that doesn't fit the song as it is now has a file, like the older ones,
            // and so does one that is in the song or has passes.
            if label.captured.is_none()
                && label.passes.is_empty()
                && let Held::Here(played) = &newest.held
                && let Ok(result) = self.beside(&project, &played.song)
            {
                (take, before) = (Some(result.project), result.before);
            }
        }
        // A saved song has all of a take that was captured, except for the tapes. Without a
        // record nobody would ever delete those.
        let needs_record =
            |take: &Arc<Finished>| take.label.captured.is_none() || !take.label.tapes.is_empty();
        if !self.unsaved && take.is_none() && !self.takes.all.iter().any(needs_record) {
            return Ok(None);
        }
        let has_own = taken.filter(|_| take.is_some()).map(|taken| taken.id);
        let others = self.write_takes(vault, has_own)?;
        Ok(Some((
            Unsaved {
                path: self.song.path.clone(),
                revision: self.song.revision.clone(),
                project,
                before,
                take,
                taken,
                takes: others,
                sounds: self.song.sounds.clone(),
                tapes: self.tapes.clone(),
            },
            near_limit,
        )))
    }

    /// The song with a take in it. If a later edit is in the way, also what `Undo` would
    /// have to lead to.
    fn beside(&self, project: &Project, take: &Song) -> Result<PendingTake, String> {
        let rate = take.tempo().sample_rate();
        let tapes = self.tapes.keys();
        let tapes = tapes.map(|&tape| (tape, Recorded::tape(tape, rate)));
        let recordings = tapes.collect();
        let removed = project.check_take_destinations(take).is_err();
        let written = if removed {
            let base = self
                .base
                .as_deref()
                .ok_or("Undo the removal to keep this take")?;
            let mut result = base.take_checkpoint(take, &recordings)?;
            result.before.get_or_insert_with(|| base.clone());
            result
        } else {
            match project.take_checkpoint(take, &recordings) {
                Ok(result) => result,
                Err(why) => {
                    let Some(base) = self.base.as_deref().filter(|b| !project.keeps_sources(b))
                    else {
                        return Err(why.into());
                    };
                    let mut full = project.clone();
                    full.include_sources(base);
                    let mut result = full.take_checkpoint(take, &recordings)?;
                    result.before.get_or_insert(full);
                    result
                }
            }
        };
        if let Some(original) = &written.before {
            original.song(48_000).map_err(refused)?;
        }
        // Leave the previous copy intact if this one could not be played.
        written.project.song(48_000).map_err(refused)?;
        Ok(written)
    }

    /// Every take that isn't in the record itself, each in a file that is there now.
    fn write_takes(&mut self, vault: &Vault, has_own: Option<Id>) -> io::Result<Vec<KeptTake>> {
        for take in &self.takes.all.clone() {
            let id = take.label.id;
            if has_own == Some(id) {
                continue;
            }
            let is_whole = take.passes.all.is_empty() || !self.without_passes.contains(&id);
            if self.unwritable.contains_key(&id) || vault.has_take(id) && is_whole {
                continue;
            }
            let written = match &take.held {
                Held::Here(played) => played
                    .written(&take.label.tapes)
                    .map_err(|why| io::Error::new(ErrorKind::InvalidData, why))
                    .and_then(|(before, song)| {
                        let passes = &take.passes;
                        let on = passes.on.with_memories(&passes.memories);
                        vault.keep_passes(id, &before, &song, (&on, &passes.all))
                    }),
                Held::File(path) => {
                    let label = take.label.clone();
                    let path = path.clone();
                    vault.bring_take(&KeptTake { label, path }).map(|()| None)
                }
            };
            let is_here = matches!(take.held, Held::Here(_));
            // The newest finished take may still need Undo. Once a new
            // performance has something to keep, it gets its own record.
            let is_newest = self.playing.is_none()
                && self.takes.newest == Some(id)
                && take.label.captured.is_none();
            let is_hopeless = |error: &io::Error| match error.kind() {
                // Like one that failed, the newest leaves the copy that there is alone. An
                // older one must not be in the way of whatever has happened since.
                ErrorKind::InvalidData | ErrorKind::FileTooLarge => !(is_here && is_newest),
                // Its file is gone. For the others it is the folder that is.
                ErrorKind::NotFound => !is_here,
                _ => false,
            };
            match written {
                // It stays in the list, so that its recordings stay as well.
                Err(error) if is_hopeless(&error) => {
                    let lost = Unwritten::new(vault, take, &error);
                    if !lost.same_file {
                        self.preserve();
                    }
                    self.unwritable.insert(id, lost);
                }
                // Another try would end like this one.
                written => self.only_take.extend(written?.map(|why| (id, why))),
            }
            if take.passes.all.is_empty() {
                self.without_passes.insert(id);
            } else {
                self.without_passes.remove(&id);
            }
        }
        let others = self.takes.all.iter().map(|take| &take.label);
        let others = others.filter(|label| has_own != Some(label.id));
        let named = others.map(|label| {
            let mut label = label.clone();
            // Nobody should be offered what isn't there.
            if self.only_take.contains_key(&label.id) {
                label.passes.clear();
            }
            vault.kept_take(label)
        });
        Ok(named.collect())
    }
}

/// `WebAssembly` has no files to try this on.
#[cfg(all(test, not(target_family = "wasm")))]
mod checks;
