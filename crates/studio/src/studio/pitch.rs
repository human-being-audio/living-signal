//! Searches for an anchor draft never enter the playback graph.
//! One running search and space for the newest request. In particular
//! an unresponsive disk cannot make repeated clicks start more threads.

use std::{
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, TryRecvError, sync_channel},
    },
};

use project::{AnchorDraft, Id};
use sound::Periods;

use super::Studio;

const STOPPED: &str = "Keep pitch stopped before it finished";

#[derive(Debug)]
pub enum Pitch {
    /// No more work for this selection.
    Ready,
    /// Ask again when the library changes.
    Loading,
    /// Poll this handle until decisions arrive. Drop it to cancel.
    Measuring(PitchSearch),
}

type Answer = Result<Periods, &'static str>;

#[derive(Debug)]
pub struct PitchSearch {
    ids: BTreeSet<Id>,
    cancelled: Arc<AtomicBool>,
    answer: Receiver<Answer>,
}

impl PitchSearch {
    /// Install the result in the draft only. Apply remains one edit.
    /// A finished search is consumed, even on error.
    pub fn finish(&mut self, draft: &mut AnchorDraft) -> Option<Result<(), &'static str>> {
        match self.answer.try_recv() {
            Ok(answer) => {
                Some(answer.and_then(|p| {
                    draft.periods(std::mem::take(&mut self.ids), p.forward, p.reverse)
                }))
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(STOPPED)),
        }
    }
}

impl Drop for PitchSearch {
    fn drop(&mut self) {
        self.cancelled.store(true, Relaxed);
    }
}

impl Studio {
    /// Start one search across all the microphones chosen for this draft.
    /// Use the library's verified originals even when the playback rate
    /// differs. The next request can supersede a queued one.
    ///
    /// # Errors
    /// An original is missing or changed, the group is too large or
    /// the worker could not start.
    pub fn prepare_pitch(&mut self, draft: &AnchorDraft) -> Result<Pitch, String> {
        let Some(ids) = draft.pitch_originals() else {
            return Ok(Pitch::Ready);
        };
        if ids.len() > Periods::MICS {
            return Err(format!(
                "Choose at most {} recordings for Keep pitch",
                Periods::MICS
            ));
        }
        if !draft.same_originals(self.project()) {
            return Err("The recordings for Keep pitch changed".to_owned());
        }
        if !self.prepare_originals(&ids)? {
            return Ok(Pitch::Loading);
        }
        let mut files = Vec::with_capacity(ids.len());
        for &id in &ids {
            let Some(file) = self.prepare_original(id)? else {
                return Ok(Pitch::Loading);
            };
            files.push(file);
        }
        let (tell, answer) = sync_channel(1);
        let cancelled = Arc::new(AtomicBool::new(false));
        let done = Arc::clone(&cancelled);
        self.pitch.ask("Keep pitch", move || {
            let stop = || done.load(Relaxed);
            if !stop() {
                let result = Periods::find(&files, stop);
                let _gone = tell.try_send(result);
            }
        })?;
        Ok(Pitch::Measuring(PitchSearch {
            ids,
            cancelled,
            answer,
        }))
    }
}
