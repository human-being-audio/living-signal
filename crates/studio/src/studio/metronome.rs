//! A click on every beat, for whoever plays. It is a wish of theirs and no part of the
//! song, so it stays as it is when another song is opened, and is no step to undo. A
//! program begins without it, because nobody should be surprised by it on a stage.

use super::{Ask, Studio};

/// What the player wants of it. The part that sounds is on the stage.
#[derive(Debug, Default)]
pub(super) struct Metronome {
    is_on: bool,
}

impl Studio {
    /// Whether every beat of a song that plays is clicked along with it.
    #[must_use]
    pub const fn has_metronome(&self) -> bool {
        self.metronome.is_on
    }

    /// Whatever plays goes on, and hears of it at once. The next run is told when it
    /// begins.
    pub(super) fn click_along(&mut self, is_on: bool) {
        self.metronome = Metronome { is_on };
        self.ask(Ask::Metronome(is_on));
    }
}
