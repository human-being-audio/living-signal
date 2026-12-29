//! Inputs of the computer, and one that is open.

use std::{
    fmt,
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::Duration,
};

use tape::Inlet;

/// An input that a track can listen to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    /// What tells it from the others.
    pub id: String,
    pub name: String,
    pub channels: u16,
}

/// An input that is open, or on its way. It closes when this is dropped.
pub struct Listener {
    news: Receiver<Result<Inlet, String>>,
    _open: Sender<()>,
}

/// The side of whoever opens it.
pub struct Opening {
    tell: Sender<Result<Inlet, String>>,
    over: Receiver<()>,
}

impl fmt::Debug for Listener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Listener").finish_non_exhaustive()
    }
}

impl fmt::Debug for Opening {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opening").finish_non_exhaustive()
    }
}

impl Listener {
    /// Both sides of one that isn't open yet.
    #[must_use]
    pub fn new() -> (Self, Opening) {
        let ((tell, news), (open, over)) = (channel(), channel());
        (Self { news, _open: open }, Opening { tell, over })
    }

    /// One that will never be.
    #[must_use]
    pub fn never(why: &str) -> Self {
        let (listener, opening) = Self::new();
        opening.fail(why.into());
        listener
    }

    /// What comes in, once it is open, or why nothing does any more.
    pub(crate) fn news(&self) -> Option<Result<Inlet, String>> {
        self.news.try_recv().ok()
    }
}

impl Opening {
    /// It is open, and this is where to get what comes in.
    pub fn open(&self, inlet: Inlet) {
        let _nobody_waits = self.tell.send(Ok(inlet));
    }

    /// Nothing comes in any more, or it never did.
    pub fn fail(&self, why: String) {
        let _nobody_waits = self.tell.send(Err(why));
    }

    /// Wait for so long. `false` as soon as nobody wants it any more.
    #[must_use]
    pub fn is_wanted_after(&self, time: Duration) -> bool {
        self.over.recv_timeout(time) != Err(RecvTimeoutError::Disconnected)
    }
}
