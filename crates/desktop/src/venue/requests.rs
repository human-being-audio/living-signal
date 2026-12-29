//! What is asked of the sound card, and which of that has worked.

use std::path::Path;

use studio::{Buffer, Destination, Output};

use super::preference::Preference;

#[derive(Debug, Default)]
pub(super) struct Requests {
    pub(super) buffer: Preference<Buffer>,
    pub(super) output: Preference<Destination>,
    /// Where the sound goes. What was asked for may not be there.
    pub(super) goes: Destination,
}

impl Requests {
    pub(super) fn read(folder: &Path) -> Self {
        Self {
            buffer: Preference::read(folder.join("Buffer")),
            output: Preference::read(folder.join("Output")),
            goes: Destination::System,
        }
    }

    /// The stream has asked for this many frames, or for none so far.
    pub(super) fn confirm(&mut self, frames: u32) {
        self.buffer.confirm(frames);
        // Another output that stands in for it proves nothing about it.
        if self.goes == self.output.request {
            self.output.confirm(frames);
        }
    }

    /// Find where the next stream goes. The one before had asked for this many frames.
    pub(super) fn look(&mut self, frames: u32, outputs: impl FnOnce() -> Vec<Output>) {
        self.confirm(frames);
        self.goes = match &self.output.request {
            Destination::System => Destination::System,
            wanted @ Destination::Pair(_) => wanted.among(&outputs()).unwrap_or_default(),
        };
    }

    /// Only at quit.
    pub(super) fn save(&self) {
        let _kept_if_possible = (self.buffer.save(), self.output.save());
    }
}
