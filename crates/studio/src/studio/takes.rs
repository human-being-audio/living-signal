//! The takes that nobody has captured yet. Each is kept until somebody captures or discards
//! it, however many come after it.

use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::Path,
    sync::Arc,
    time::Duration,
};

use model::Song;
use project::{Id, KeptTake, LostSound, Project, Recorded, Taken};
use timing::Quarters;

use super::{
    Studio,
    inputs::Folder,
    passes::{Chosen, Pass, listed},
    shelf::Shelf,
};
use crate::{
    keeper::Keep,
    lost::{Heard, offsets},
    passes::Left,
    problems::About,
    takes::{Finished, Held, Played},
};

const WAIT: &str = "Wait until your take is captured";

/// The takes of this song that are in no clip yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Takes {
    /// The newest first.
    pub list: Vec<Uncaptured>,
    /// What they take on disk together, also those that Undo can still bring back. A
    /// recording that two of them use counts once.
    pub bytes: u64,
}

/// A take that can be captured or discarded.
#[derive(Clone, Debug, PartialEq)]
pub struct Uncaptured {
    /// It stays the same when others come and go, and when the program starts again.
    pub id: Id,
    /// When somebody pressed Play for it, in milliseconds since 1970.
    pub played: u64,
    /// How long the song was played for it, from Play to Stop. Every time round a loop
    /// counts. `None` if the program was gone right after a Capture.
    pub ran: Option<Duration>,
    /// From the first thing that it changes in the song to the end of the last.
    pub length: Quarters,
    /// The same at the tempo that it was played at.
    pub lasts: Duration,
    /// What the tracks are called that it changes.
    pub tracks: Vec<String>,
    /// What it takes on disk, with all of its recordings.
    pub bytes: u64,
    /// What of it never arrived. It is known up to two seconds after Stop.
    pub lost: Option<LostSound>,
    /// `Command::Capture` means this one.
    pub is_newest: bool,
    /// Why the whole take could not be saved and which earlier part was verified.
    pub refusal: Option<String>,
    /// If the song looped, each pass in which something was played, the newest first. They
    /// are there a moment after the take. `Command::CapturePass` captures one of them.
    pub passes: Vec<Pass>,
}

impl Studio {
    /// The takes that wait to be captured or discarded. This asks the disk how large they
    /// are, so ask when something has changed, and not for every frame that is drawn.
    #[must_use]
    pub fn takes(&self) -> Takes {
        self.measured_takes(|path| fs::metadata(path).map_or(0, |about| about.len()))
    }

    fn measured_takes(&self, mut size: impl FnMut(&Path) -> u64) -> Takes {
        let folder = self.inputs.folder.as_ref().map(Folder::path);
        let newest = self.takes.newest().map(|take| take.label.id);
        let mut tapes = BTreeMap::new();
        let mut take_bytes = 0;
        let mut list = Vec::new();
        for (label, waiting) in self.takes.labels() {
            // The keeper can finish writing between the row and the total.
            // Use one measurement of each file for this refresh.
            let kept = folder.map(|folder| KeptTake::within(folder, label.clone()));
            let mut bytes = kept.map_or(0, |kept| size(&kept.path));
            take_bytes += bytes;
            for tape in &label.tapes {
                bytes += *tapes.entry(*tape).or_insert_with(|| {
                    let Some(path) = self.inputs.tapes.get(&tape.get()) else {
                        return 0;
                    };
                    size(path) + size(&path.with_extension("tape.moments"))
                });
            }
            if !waiting {
                continue;
            }
            // It can have another name by now, or be gone.
            let name = |(id, name): &(Id, String)| {
                let mut strips = self.project().strips();
                let strip = strips.find(|strip| strip.id == *id);
                strip.map_or_else(|| name.clone(), |strip| strip.name.clone())
            };
            list.push(Uncaptured {
                id: label.id,
                played: label.played,
                ran: label.ran.map(Duration::from_millis),
                length: label.length,
                lasts: Duration::from_millis(label.milliseconds),
                tracks: label.tracks.iter().map(name).collect(),
                bytes,
                lost: label.lost,
                is_newest: newest == Some(label.id),
                refusal: label.refused.map(|hint| crate::takes::refusal(label, hint)),
                passes: listed(&label.passes, name),
            });
        }
        Takes {
            list,
            bytes: take_bytes + tapes.values().sum::<u64>(),
        }
    }

    /// A run is over. This is what was played by hand in it, if anything was.
    pub(super) fn finished_take(&mut self, run: u64, left: Option<Left>) {
        let played = self.takes.ends(run);
        let ran = left.as_ref().and_then(|left| left.ran);
        let (take, looped) = left.map_or((None, None), |left| (Some(left.take), left.looped));
        let failed = matches!(take, Some(Err(_)));
        let mut finished = None;
        match take {
            Some(Ok(song)) => {
                let taken = Taken {
                    id: Id::new(),
                    played,
                    ran,
                };
                let base = if self.project().check_take_destinations(&song).is_ok() {
                    let mut full = self.project().clone();
                    if let Some(earlier) = self.take_base.take() {
                        full.include_sources(&earlier);
                    }
                    full
                } else {
                    self.take_base
                        .as_deref()
                        .unwrap_or_else(|| self.project())
                        .clone()
                };
                // Own the whole run before asking a worker to cut it.
                // A pass list can never account for a truncated beginning.
                let tapes = looped.iter().flat_map(|run| run.performance.recordings());
                self.add_take(taken, song, base, tapes);
                finished = Some(taken.id);
                if let Some(looped) = looped {
                    self.cut(taken.id, looped);
                }
            }
            Some(Err(why)) => self.fail_take(why),
            None => {}
        }
        if let Some(keeper) = &self.keeper {
            keeper.keep(Keep::Ended(run, self.takes.told(), finished));
            if failed {
                keeper.keep(Keep::Preserve);
            }
        }
    }

    /// Another take waits, and `Capture` means this one now. Later edits don't change the
    /// version of the song that it was played on.
    pub(super) fn add_take(
        &mut self,
        taken: Taken,
        song: Song,
        mut base: Project,
        tapes: impl Iterator<Item = u64>,
    ) {
        let mut memories = self.memories.clone();
        memories.extend(base.plug_in(&mut self.next));
        let played = Played {
            song,
            base,
            memories,
        };
        let is_tape = |sound| self.inputs.tapes.contains_key(&sound);
        let chosen = Chosen {
            take: taken.id,
            pass: None,
        };
        let nudges = offsets(&played.base, played.song.tempo().sample_rate());
        self.looking
            .wait(chosen, Heard::of(&played.song, &nudges, is_tape));
        let borrowed = self.borrowed_files(&played.base, crate::takes::used(&played.song));
        let mut take = Finished::new(taken, played, is_tape);
        take.label.borrowed = borrowed;
        take.label
            .tapes
            .extend(tapes.filter(|&sound| is_tape(sound)).map(Id::numbered));
        self.takes.add(take);
        self.problems.forget_of(About::Recording, "take");
    }

    pub(super) fn fail_take(&mut self, why: String) {
        self.problems.say_of(About::Recording, "take", why.as_str());
        self.takes.fail(why);
    }

    /// Take over what waited when the program stopped.
    pub(super) fn recover_takes(&mut self, older: Vec<KeptTake>, newest: Option<Id>) {
        for KeptTake { mut label, path } in older {
            if label.refused.is_some() {
                if matches!(path.try_exists(), Ok(false)) {
                    label.passes.clear();
                } else {
                    label.refused = None;
                }
            }
            let (is_newest, held) = (newest == Some(label.id), Held::File(path));
            let passes = Arc::default();
            let take = Finished {
                label,
                held,
                passes,
            };
            self.takes.recover(take, is_newest);
        }
    }

    /// Once the song itself is safe, a failed take stays with its last
    /// recovery copy. It cannot be put into a different song.
    pub(super) fn leave_failed_take(&mut self) {
        if !self.is_playing()
            && self.on.as_ref().is_none_or(|line| line.stopping.is_none())
            && self.takes.failed.take().is_some()
        {
            self.news += 1;
            self.forget_tapes();
        }
    }

    /// Before another song is opened: the takes stay with this one, in the record that it
    /// has now. `false` if there is none.
    pub(super) fn leave_takes(&mut self) -> bool {
        self.leave_failed_take();
        self.finish_cutting();
        self.finish_looking();
        let before = self.takes.clone();
        self.close_takes(super::saving::PATIENCE);
        self.news += 1;
        let are_left = !self.takes.is_empty();
        if are_left && !self.settle() && self.takes.has_to_stay() {
            self.takes = before;
            let why = "Capture or discard your takes first";
            self.problems.say_of(About::Opening, "takes", why);
            return false;
        }
        self.problems.forget_of(About::Opening, "takes");
        // The others go before the rest is out of reach.
        self.forget_tapes();
        self.guard();
        if let Some(keeper) = self.keeper.as_ref().filter(|_| are_left) {
            keeper.keep(Keep::Preserve);
        }
        self.takes = Shelf::default();
        self.news += 1;
        self.forget_tapes();
        true
    }

    /// Capture one of the list, or one pass of it.
    pub(super) fn capture_take(&mut self, chosen: Chosen) {
        let Some(take) = self.takes.get(chosen.take).cloned() else {
            return;
        };
        let has = |number| take.label.passes.iter().any(|pass| pass.number == number);
        if chosen.pass.is_some_and(|number| !has(number)) {
            return;
        }
        if self.is_capturing() {
            self.problems.say_of(About::Recording, "capture", WAIT);
            return;
        }
        if chosen.pass.is_none() && !take.label.tapes.is_empty() && self.after_cut(chosen.take) {
            return;
        }
        match take.played(chosen.pass, self.venue.sample_rate(), &mut self.next) {
            Ok(played) => {
                if take.label.refused.is_some() && chosen.pass.is_none() {
                    self.takes.read_again(chosen.take);
                    self.problems.forget_takes(|id| id == chosen.take);
                    self.news += 1;
                }
                for (number, memory) in &played.memories {
                    // What a plugin remembers now is newer.
                    let known = self.memories.entry(*number);
                    known.or_insert_with(|| memory.clone());
                }
                self.keep(&played.song, Some((chosen, &played.base)));
            }
            Err(why) => {
                self.problems
                    .for_take(About::Recording, "capture", chosen.take, why);
            }
        }
    }

    /// Whether a take fits the song as it is now. If not, say why, and see that Undo leads
    /// to a version that it fits.
    pub(super) fn fits(&mut self, take: &Song, of: Option<(Chosen, &Project)>) -> bool {
        let rate = take.tempo().sample_rate();
        let mut tapes = HashMap::new();
        if !self.inputs.tapes.is_empty() {
            for id in crate::takes::used(take).map(Id::get) {
                if self.inputs.tapes.contains_key(&id) {
                    tapes.entry(id).or_insert_with(|| Recorded::tape(id, rate));
                }
            }
        }
        let earlier = of.map(|(_, base)| base).or(self.take_base.as_deref());
        let try_on = |project: &Project| {
            project
                .capture_from(earlier.unwrap_or(project), take, &tapes)
                .map(drop)
        };
        let newest = self.takes.newest().map(|take| take.label.id);
        let is_newest = of.is_none_or(|(chosen, _)| newest == Some(chosen.take));
        let problem = match self.project().check_take_destinations(take) {
            Err(problem) if is_newest && self.take_base.is_some() => {
                if let Some(base) = &self.take_base {
                    self.history.offer_take(base, take);
                }
                problem
            }
            _ => {
                let Err(problem) = try_on(self.project()) else {
                    return true;
                };
                if let Some((_, base)) = of {
                    self.history.offer(base, |project| try_on(project).is_ok());
                }
                problem
            }
        };
        self.problems.say_of(About::Recording, "capture", problem);
        false
    }

    /// The last step has put it into the song.
    pub(super) fn is_captured(&mut self, chosen: Chosen, recorded: &HashMap<u64, Recorded>) {
        if let (Some(step), Some(before)) = (self.history.undo_step(), self.history.before()) {
            let both = (before, self.history.now());
            self.takes.capture(chosen, step, both, recorded.values());
            self.problems.forget_takes(|id| id == chosen.take);
        }
    }

    /// Discard one, or all of them, as one step.
    pub(super) fn discard_takes(&mut self, only: Option<Id>) {
        let ids = self.takes.waiting().map(|take| take.label.id);
        let ids: Vec<_> = ids
            .filter(|id| only.is_none_or(|only| only == *id))
            .collect();
        if ids.is_empty() {
            return;
        }
        if self
            .take_on_its_way()
            .is_some_and(|take| ids.contains(&take))
        {
            self.problems.say_of(About::Recording, "capture", WAIT);
            return;
        }
        let name = if only.is_some() {
            "Discard take"
        } else {
            "Discard takes"
        };
        let step = self.history.note(name);
        self.takes.discard(&ids, step);
        self.problems.forget_takes(|id| ids.contains(&id));
        // A new Discard asks about a new set of files. If the previous
        // warning is still visible, let a successful check clear it.
        if self.problems.of(About::Keeping, "cleanup").is_none() {
            self.said_cleanup = None;
        }
    }

    pub(super) fn undo(&mut self) {
        if let Some(before) = self.history.before().cloned() {
            let step = self.history.undo_step();
            self.change(&before, |history| {
                history.undo();
            });
            if self.history.redo_step() == step {
                self.takes.undo(step, self.history.now());
                self.news += 1;
            }
        }
    }

    pub(super) fn redo(&mut self) {
        if let Some(after) = self.history.after().cloned() {
            let step = self.history.redo_step();
            self.change(&after, |history| {
                history.redo();
            });
            if self.history.undo_step() == step {
                self.takes.redo(step, self.history.now());
                self.problems
                    .forget_takes(|id| self.takes.get(id).is_none());
                self.news += 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use project::Label;

    use super::*;
    use crate::Rehearsal;

    // Each number is the recording used by one take. Sizes come from the test.
    fn recorded(tapes: &[u64]) -> Studio {
        let mut studio = Studio::new(Project::default(), Box::new(Rehearsal::default()));
        let folder = Path::new("kept");
        studio.inputs.folder = Some(Folder::Kept(folder.to_owned()));
        for &tape in tapes {
            let path = folder.join(format!("{tape}.tape"));
            studio.inputs.tapes.insert(tape, path);
            let label = Label {
                id: Id::new(),
                played: 0,
                ran: Some(500),
                length: Quarters::whole(1),
                milliseconds: 500,
                tracks: vec![],
                tapes: BTreeSet::from([Id::numbered(tape)]),
                borrowed: BTreeSet::new(),
                lost: None,
                refused: None,
                captured: None,
                passes: vec![],
            };
            studio.recover_takes(vec![KeptTake::within(folder, label)], None);
        }
        studio
    }

    #[test]
    fn a_take_file_that_arrives_during_a_refresh_counts_on_the_next_one() {
        let studio = recorded(&[11]);
        let mut written = false;
        let mut size = |path: &Path| {
            if path.extension().is_some_and(|ext| ext == "take") {
                let bytes = if written { 2437 } else { 0 };
                written = true;
                bytes
            } else {
                100
            }
        };
        let first = studio.measured_takes(&mut size);
        assert_eq!((first.list[0].bytes, first.bytes), (200, 200));
        let next = studio.measured_takes(size);
        assert_eq!((next.list[0].bytes, next.bytes), (2637, 2637));
    }

    #[test]
    fn shared_tapes_are_measured_once_and_undo_still_needs_discarded_files() {
        let mut studio = recorded(&[11, 11, 12]);
        let last = studio.takes.all().last().unwrap().label.id;
        studio.takes.discard(&[last], Id::new());
        let mut seen = BTreeSet::new();
        let takes = studio.measured_takes(|path| {
            assert!(seen.insert(path.to_owned()), "measured {path:?} twice");
            match path.extension().and_then(|ext| ext.to_str()) {
                Some("take") => 10,
                Some("tape") => 100,
                Some("moments") => 5,
                _ => panic!("unexpected file {path:?}"),
            }
        });
        assert_eq!(takes.list.len(), 2);
        assert_eq!((takes.list[0].bytes, takes.list[1].bytes), (115, 115));
        // Three take files, two recordings and their two clocks.
        assert_eq!(takes.bytes, 240);
        assert_eq!(seen.len(), 7);
    }
}
