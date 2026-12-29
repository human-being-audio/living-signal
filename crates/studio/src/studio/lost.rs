//! A tape knows what it has lost once it is complete, and that is up to two seconds after
//! Stop. Somebody else reads it then.

use std::{
    sync::mpsc::{Receiver, TryRecvError, channel},
    thread,
};

use project::LostSound;
use tape::Line;

use super::{Studio, passes::Chosen};
use crate::lost::{Heard, look};

type Found = Vec<(Chosen, LostSound)>;

/// Takes and passes that nobody has asked their tapes about yet.
#[derive(Debug, Default)]
pub(super) struct Looking {
    waiting: Vec<(Chosen, Heard)>,
    told: Option<Receiver<Found>>,
}

impl Looking {
    pub(super) fn wait(&mut self, chosen: Chosen, heard: Option<Heard>) {
        self.waiting.extend(heard.map(|heard| (chosen, heard)));
    }
}

impl Studio {
    /// See if somebody has found what is missing, and ask about the next ones.
    pub(super) fn look_for_lost(&mut self) {
        self.hear_of_lost(Receiver::try_recv);
        if !self.finishing_recording() {
            self.ask_the_tapes();
        }
    }

    /// Wait for all of them. A tape that is still being recorded is asked as it is.
    pub(super) fn finish_looking(&mut self) {
        let wait = |told: &Receiver<_>| told.recv().map_err(|_| TryRecvError::Disconnected);
        self.hear_of_lost(wait);
        self.ask_the_tapes();
        self.hear_of_lost(wait);
    }

    fn ask_the_tapes(&mut self) {
        if self.looking.told.is_some() || self.looking.waiting.is_empty() {
            return;
        }
        let waiting = std::mem::take(&mut self.looking.waiting);
        let (tapes, lines) = (self.inputs.tapes.clone(), self.lines());
        let (tell, told) = channel();
        thread::spawn(move || {
            lines.iter().for_each(Line::settle);
            let all: Vec<_> = waiting.iter().map(|(_, heard)| heard).collect();
            let found = look(&all, &tapes).into_iter().zip(&waiting);
            let found = found.filter_map(|(lost, (chosen, _))| Some((*chosen, lost?)));
            let _nobody_waits = tell.send(found.collect());
        });
        self.looking.told = Some(told);
    }

    fn hear_of_lost(&mut self, hear: impl Fn(&Receiver<Found>) -> Result<Found, TryRecvError>) {
        let Some(told) = &self.looking.told else {
            return;
        };
        let found = match hear(told) {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => vec![],
            Ok(found) => found,
        };
        self.looking.told = None;
        self.news += u64::from(!found.is_empty());
        for (chosen, lost) in found {
            self.takes.lost(chosen, lost);
        }
    }
}
