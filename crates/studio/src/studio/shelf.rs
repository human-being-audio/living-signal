//! Where each take of a song is: it waits, it is in the song, or somebody has discarded it.
//! Until the song is closed that can change again, so nothing goes before.

mod recordings;

use std::{collections::HashSet, sync::Arc};

use project::{Captured, Id, Label, LostSound, Project, Recorded};

use super::passes::Chosen;
use crate::{
    passes::Cut,
    takes::{Finished, Waiting, now},
};

/// Where the steps of the history have put it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Waiting,
    Captured,
    Discarded,
}

#[derive(Clone, Debug)]
struct Shelved {
    take: Arc<Finished>,
    place: Place,
    /// What each capture of it has put into the song.
    parts: Vec<Captured>,
    /// The part of those that the song has now.
    in_song: Option<Captured>,
    /// The same for each capture of one pass.
    passes: Vec<OfPass>,
}

/// What a step has put into the song from one pass.
#[derive(Clone, Debug)]
struct OfPass {
    number: u64,
    /// `None` until the program has started again, and knows which step has done that.
    step: Option<Id>,
    /// It was not undone.
    is_captured: bool,
    part: Captured,
}

impl Shelved {
    fn new(take: Finished) -> Self {
        Self {
            take: Arc::new(take),
            place: Place::Waiting,
            parts: vec![],
            in_song: None,
            passes: vec![],
        }
    }

    /// Nobody has discarded a take by taking its clip out of the song, so it waits again
    /// then, whatever has done that.
    fn is_waiting(&self) -> bool {
        self.place != Place::Discarded && self.in_song.is_none()
    }

    fn look(&mut self, song: &InSong) {
        let is_captured = self.place == Place::Captured;
        let mut parts = self.parts.iter().rev();
        self.in_song = parts.find(|part| song.has(part, is_captured)).cloned();
        if self.passes.is_empty() {
            return;
        }
        let mut take = Finished::clone(&self.take);
        for pass in &mut take.label.passes {
            let mut parts = self.passes.iter().rev();
            let part =
                parts.find(|of| of.number == pass.number && song.has(&of.part, of.is_captured));
            pass.captured = part.map(|of| of.part.clone());
        }
        self.take = Arc::new(take);
    }

    /// Nobody has captured any of it since it was played, or since the program started.
    fn is_new(&self) -> bool {
        self.is_waiting() && self.parts.is_empty() && self.passes.is_empty()
    }
}

/// Build this once for all waiting takes and passes after an edit.
/// A clip can still keep a recording after its last placement goes.
struct InSong {
    clips: HashSet<Id>,
    recordings: HashSet<Id>,
}

impl InSong {
    fn has(&self, part: &Captured, is_captured: bool) -> bool {
        // A take can put a recording in a clip that was already
        // there. A capture of launches can also add no clips.
        let has_clip = part.clips.iter().any(|id| self.clips.contains(id));
        let kept =
            has_clip || is_captured && (!part.recordings.is_empty() || part.clips.is_empty());
        kept && part
            .recordings
            .iter()
            .all(|id| self.recordings.contains(id))
    }
}

/// A step that has moved some, and where they were before.
#[derive(Clone, Debug)]
struct Step {
    id: Id,
    before: Vec<(Id, Place)>,
    after: Place,
}

#[derive(Clone, Debug, Default)]
pub(super) struct Shelf {
    /// The newest first.
    all: Vec<Shelved>,
    unavailable: HashSet<Id>,
    /// The take of the last run. It means nothing while that one doesn't wait.
    newest: Option<Id>,
    /// Why the last run has left nothing, although something was played in it.
    pub(super) failed: Option<String>,
    steps: Vec<Step>,
    /// When each run began that has not ended yet.
    began: Vec<(u64, u64)>,
}

impl Shelf {
    /// Also those that only Undo can bring back.
    pub(super) fn all(&self) -> impl Iterator<Item = &Arc<Finished>> + Clone {
        self.all.iter().map(|shelved| &shelved.take)
    }

    /// Each label and whether its take still waits for Capture.
    pub(super) fn labels(&self) -> impl Iterator<Item = (&Label, bool)> {
        self.all
            .iter()
            .map(|item| (&item.take.label, item.is_waiting()))
    }

    pub(super) fn waiting(&self) -> impl Iterator<Item = &Arc<Finished>> {
        let waiting = self.all.iter().filter(|shelved| shelved.is_waiting());
        waiting.map(|shelved| &shelved.take)
    }

    pub(super) fn get(&self, id: Id) -> Option<&Arc<Finished>> {
        self.waiting().find(|take| take.label.id == id)
    }

    /// The one that `Capture` means.
    pub(super) fn newest(&self) -> Option<&Arc<Finished>> {
        self.get(self.newest?)
    }

    /// Whether the last run has left one that nobody has done anything about. Undo of its
    /// Capture is an answer too: that one stays with the song, like the older ones.
    pub(super) fn is_new(&self) -> bool {
        let mut all = self.all.iter();
        let newest = all.find(|shelved| Some(shelved.take.label.id) == self.newest);
        newest.is_some_and(Shelved::is_new)
    }

    /// For whoever writes them down. After a crash the history has gone. The discarded ones
    /// wait again then. Those in the song are named too, because the song that was saved
    /// may not have them.
    pub(super) fn told(&self) -> Waiting {
        let told = |shelved: &Shelved| match &shelved.in_song {
            Some(captured) if shelved.place != Place::Discarded => {
                let mut take = Finished::clone(&shelved.take);
                take.label.captured = Some(captured.clone());
                Arc::new(take)
            }
            _ => Arc::clone(&shelved.take),
        };
        Waiting {
            all: self.all.iter().map(told).collect(),
            discarded: self
                .all
                .iter()
                .filter(|s| s.place == Place::Discarded)
                .count(),
            newest: self.newest,
            failed: self.failed.clone(),
        }
    }

    /// Whether any of them has a recording, also if only Undo can bring that take back.
    pub(super) fn has_tape(&self, tape: u64) -> bool {
        let tape = Id::numbered(tape);
        self.all().any(|take| take.label.tapes.contains(&tape))
    }

    pub(super) fn begins(&mut self, run: u64) {
        self.began.push((run, now()));
    }

    /// When a run began that has ended now.
    pub(super) fn ends(&mut self, run: u64) -> u64 {
        let began = self.began.iter().find(|(its, _)| *its == run);
        let began = began.map_or_else(now, |(_, began)| *began);
        self.began.retain(|(its, _)| *its > run);
        began
    }

    /// The last run has left one.
    pub(super) fn add(&mut self, take: Finished) {
        (self.newest, self.failed) = (Some(take.label.id), None);
        self.all.insert(0, Shelved::new(take));
    }

    /// The last run has left none, and an earlier one can't stand in for it.
    pub(super) fn fail(&mut self, why: String) {
        (self.newest, self.failed) = (None, Some(why));
    }

    /// One from an earlier start of the program, older than those that are here.
    pub(super) fn recover(&mut self, mut take: Finished, is_newest: bool) {
        if is_newest {
            self.newest = Some(take.label.id);
        }
        let captured = take.label.captured.take();
        let passes = take.label.passes.iter_mut();
        let passes = passes.filter_map(|pass| {
            Some(OfPass {
                number: pass.number,
                step: None,
                is_captured: true,
                part: pass.captured.take()?,
            })
        });
        let passes = passes.collect();
        let mut shelved = Shelved::new(take);
        shelved.passes = passes;
        if let Some(part) = captured {
            shelved.place = Place::Captured;
            shelved.parts.push(part);
        }
        self.all.push(shelved);
    }

    /// All that was captured before the program stopped is one step now.
    pub(super) fn recovered(&mut self, step: Option<Id>, song: &Project) {
        let all = self.all.iter();
        let captured = all.filter(|shelved| shelved.place == Place::Captured);
        let captured = captured.map(|shelved| (shelved.take.label.id, Place::Waiting));
        self.steps.extend(step.map(|id| Step {
            id,
            before: captured.collect(),
            after: Place::Captured,
        }));
        for shelved in &mut self.all {
            for of in &mut shelved.passes {
                of.step = step;
            }
        }
        self.look(song);
    }

    /// The song is another now.
    pub(super) fn look(&mut self, song: &Project) {
        if self
            .all
            .iter()
            .all(|s| s.parts.is_empty() && s.passes.is_empty())
        {
            return;
        }
        let kept = InSong {
            clips: song.clips.iter().map(|clip| clip.id).collect(),
            // A key can borrow the take's sound without keeping its performance.
            recordings: song
                .clips
                .iter()
                .flat_map(|clip| &clip.sounds)
                .flat_map(project::Cut::files)
                .filter(|id| !self.unavailable.contains(id))
                .collect(),
        };
        for shelved in &mut self.all {
            shelved.look(&kept);
        }
    }

    /// These are its passes.
    pub(super) fn cut(&mut self, id: Id, cut: &Cut, borrowed: impl IntoIterator<Item = String>) {
        let mut all = self.all.iter_mut();
        if let Some(shelved) = all.find(|shelved| shelved.take.label.id == id) {
            let mut whole = shelved.take.with(cut);
            whole.label.borrowed.extend(borrowed);
            shelved.take = Arc::new(whole);
        }
    }

    /// The file was read successfully, even if the song has changed.
    pub(super) fn read_again(&mut self, id: Id) {
        let mut all = self.all.iter_mut();
        if let Some(shelved) = all.find(|shelved| shelved.take.label.id == id) {
            Arc::make_mut(&mut shelved.take).label.refused = None;
        }
    }

    /// Somebody has found that something of it is missing.
    pub(super) fn lost(&mut self, Chosen { take, pass }: Chosen, lost: LostSound) {
        let mut all = self.all.iter_mut();
        let Some(shelved) = all.find(|shelved| shelved.take.label.id == take) else {
            return;
        };
        let take = Arc::make_mut(&mut shelved.take);
        let place = match pass {
            None => Some(&mut take.label.lost),
            Some(number) => {
                let mut passes = take.label.passes.iter_mut();
                let pass = passes.find(|pass| pass.number == number);
                pass.map(|pass| &mut pass.lost)
            }
        };
        if let Some(place) = place {
            *place = Some(lost);
        }
    }

    /// A step has put it into the song. With just one pass there, the take still waits,
    /// because nobody has said anything about the others.
    pub(super) fn capture<'a>(
        &mut self,
        chosen: Chosen,
        step: Id,
        (before, after): (&Project, &Project),
        recorded: impl Iterator<Item = &'a Recorded>,
    ) {
        let known: HashSet<_> = before.clips.iter().map(|clip| clip.id).collect();
        let clips = after.clips.iter().map(|clip| clip.id);
        let part = Captured {
            recordings: recorded.map(|made| made.sound.id).collect(),
            clips: clips.filter(|clip| !known.contains(clip)).collect(),
        };
        let shelved = self.all.iter_mut();
        let mut shelved = shelved.filter(|shelved| shelved.take.label.id == chosen.take);
        match (shelved.next(), chosen.pass) {
            (None, _) => {}
            (Some(shelved), Some(number)) => shelved.passes.push(OfPass {
                number,
                step: Some(step),
                is_captured: true,
                part,
            }),
            (Some(shelved), None) => {
                shelved.parts.push(part);
                self.step(step, &[chosen.take], Place::Captured);
            }
        }
        self.look(after);
    }

    pub(super) fn discard(&mut self, ids: &[Id], step: Id) {
        self.step(step, ids, Place::Discarded);
    }

    fn step(&mut self, id: Id, takes: &[Id], after: Place) {
        let mut before = vec![];
        for shelved in &mut self.all {
            if takes.contains(&shelved.take.label.id) {
                before.push((shelved.take.label.id, shelved.place));
                shelved.place = after;
            }
        }
        self.steps.push(Step { id, before, after });
    }

    /// A step of the history was undone.
    pub(super) fn undo(&mut self, step: Option<Id>, song: &Project) {
        self.go(step, |_, before| before);
        self.go_passes(step, false);
        self.look(song);
    }

    /// A step of the history was done again.
    pub(super) fn redo(&mut self, step: Option<Id>, song: &Project) {
        self.go(step, |step, _| step.after);
        self.go_passes(step, true);
        self.look(song);
    }

    fn go(&mut self, id: Option<Id>, to: impl Fn(&Step, Place) -> Place) {
        let Some(step) = self.steps.iter().find(|step| Some(step.id) == id) else {
            return;
        };
        for shelved in &mut self.all {
            let mut before = step.before.iter();
            if let Some((_, before)) = before.find(|(take, _)| *take == shelved.take.label.id) {
                shelved.place = to(step, *before);
            }
        }
    }

    fn go_passes(&mut self, step: Option<Id>, is_captured: bool) {
        let passes = self.all.iter_mut().flat_map(|shelved| &mut shelved.passes);
        for of in passes.filter(|of| step.is_some() && of.step == step) {
            of.is_captured = is_captured;
        }
    }

    /// The song is closed, so Undo can't bring any back.
    pub(super) fn close(&mut self) {
        self.all.retain(Shelved::is_waiting);
        self.steps.clear();
    }

    /// Whether one of them has to be written down before anybody leaves the song. Without a
    /// recording, Undo of its Capture is enough of an answer where nothing can be written.
    pub(super) fn has_to_stay(&self) -> bool {
        let has_to =
            |shelved: &Shelved| shelved.parts.is_empty() || !shelved.take.label.tapes.is_empty();
        self.all.iter().any(has_to)
    }

    pub(super) fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
}
