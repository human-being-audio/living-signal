//! Each pass of a loop can be captured by itself. The run is over by then, and somebody
//! else cuts it, because that can take a moment.

use std::{
    collections::BTreeSet,
    sync::mpsc::{Receiver, TryRecvError, channel},
    thread,
    time::Duration,
};

use project::{Id, LostSound, OnePass};
use timing::Quarters;

use super::Studio;
use crate::{
    passes::{Cut, Looped, MOST, own},
    problems::About,
};

/// One pass of a take that waits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pass {
    /// Chosen one of the run it is. The first is 0. It stays the same when the program
    /// starts again, so with the id of its take it means this pass for as long as there is
    /// one.
    pub number: u64,
    /// From the first thing that it changes in the song to the end of the last.
    pub length: Quarters,
    /// The same at the tempo that it was played at.
    pub lasts: Duration,
    /// How long the song was played for it.
    pub ran: Duration,
    /// What the tracks are called that it changes.
    pub tracks: Vec<String>,
    /// What of it never arrived, as for the take.
    pub lost: Option<LostSound>,
    /// The song has come to the end of it. The last one stops wherever the song did.
    pub is_whole: bool,
    /// Capturing the take means this one.
    pub is_own: bool,
    /// It was captured by itself, and the song still has it.
    pub is_in_song: bool,
}

/// A take, or one pass of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Chosen {
    pub(super) take: Id,
    pub(super) pass: Option<u64>,
}

/// A run that is being cut into its passes.
#[derive(Debug)]
pub(super) struct Cutting {
    take: Id,
    told: Receiver<Cut>,
    capture: bool,
}

pub(super) fn listed(labels: &[OnePass], name: impl Fn(&(Id, String)) -> String) -> Vec<Pass> {
    let own = own(labels);
    let pass = |label: &OnePass| Pass {
        number: label.number,
        length: label.length,
        lasts: Duration::from_millis(label.milliseconds),
        ran: Duration::from_millis(label.ran),
        tracks: label.tracks.iter().map(&name).collect(),
        lost: label.lost,
        is_whole: label.is_whole,
        is_own: own == Some(label.number),
        is_in_song: label.captured.is_some(),
    };
    labels.iter().map(pass).collect()
}

impl Studio {
    /// Have the passes of a run cut. The take waits already, and gets them as soon as they
    /// are there.
    pub(super) fn cut(&mut self, take: Id, looped: Box<Looped>) {
        let on = looped.base.as_deref().unwrap_or_else(|| self.project());
        let (mut on, mut memories) = (on.clone(), self.memories.clone());
        memories.extend(on.plug_in(&mut self.next));
        let tapes: BTreeSet<_> = self.inputs.tapes.keys().copied().collect();
        let (tell, told) = channel();
        let cut = move || {
            let _nobody_waits = tell.send(looped.cut(on, memories, &tapes, MOST));
        };
        if cfg!(target_family = "wasm") {
            // There is nobody else here.
            cut();
        } else {
            thread::spawn(cut);
        }
        self.cutting.push(Cutting {
            take,
            told,
            capture: false,
        });
    }

    /// A Capture just after Stop must wait for the alternatives,
    /// without making the window wait or filling the history twice.
    pub(super) fn after_cut(&mut self, id: Id) -> bool {
        let Some(cutting) = self.cutting.iter_mut().find(|c| c.take == id) else {
            return false;
        };
        cutting.capture = true;
        self.news += 1;
        true
    }

    pub(super) fn queued_capture(&self) -> Option<Id> {
        self.cutting.iter().find(|c| c.capture).map(|c| c.take)
    }

    /// See if any are there.
    pub(super) fn hear_cutting(&mut self) {
        let chosen = self.queued_capture();
        self.have_cut(Receiver::try_recv);
        if let Some(take) = chosen
            && self.queued_capture().is_none()
        {
            self.capture_take(Chosen { take, pass: None });
        }
    }

    /// Wait for all of them.
    pub(super) fn finish_cutting(&mut self) {
        self.have_cut(|told| told.recv().map_err(|_| TryRecvError::Disconnected));
    }

    fn have_cut(&mut self, hear: impl Fn(&Receiver<Cut>) -> Result<Cut, TryRecvError>) {
        if self.cutting.is_empty() {
            return;
        }
        for cutting in std::mem::take(&mut self.cutting) {
            let mut cut = match hear(&cutting.told) {
                Err(TryRecvError::Empty) => {
                    self.cutting.push(cutting);
                    continue;
                }
                Err(TryRecvError::Disconnected) => Cut::failed("it broke off".into()),
                Ok(cut) => cut,
            };
            if let Some(why) = &cut.failed {
                let words = format!("Some passes of the loop can't be captured: {why}");
                self.problems.say_of(About::Recording, "passes", words);
            }
            let borrowed = self.borrowed_files(&cut.passes.on, cut.files.iter().copied());
            self.takes.cut(cutting.take, &cut, borrowed);
            for (number, heard) in std::mem::take(&mut cut.heard) {
                let (take, pass) = (cutting.take, Some(number));
                self.looking.wait(Chosen { take, pass }, Some(heard));
            }
            self.news += 1;
        }
        self.forget_tapes();
    }
}
