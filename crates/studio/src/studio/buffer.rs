//! What is asked of the sound card: how many frames at a time, for both sides,
//! and where the sound goes. It belongs to the computer and never goes into a
//! song or its history.

use std::fmt;

use super::{Ask, Studio};
use crate::{Destination, Output, problems::About};

/// Frames requested at a time. The device decides what it can supply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Buffer {
    Frames32 = 32,
    Frames64 = 64,
    Frames128 = 128,
    #[default]
    Frames256 = 256,
    Frames512 = 512,
    Frames1024 = 1024,
}

impl Buffer {
    pub const ALL: [Self; 6] = [
        Self::Frames32,
        Self::Frames64,
        Self::Frames128,
        Self::Frames256,
        Self::Frames512,
        Self::Frames1024,
    ];

    #[must_use]
    pub const fn frames(self) -> u32 {
        self as u32
    }
}

/// What the next stream is asked for. Only one of these changes at a time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Request {
    Buffer(Buffer),
    Output(Destination),
}

impl fmt::Display for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Buffer(buffer) => write!(f, "{} frames", buffer.frames()),
            Self::Output(output) => f.write_str(&output.name()),
        }
    }
}

/// What the present output stream has seen since it opened.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioHealth {
    /// The latest request, or zero before the first one.
    pub frames: u32,
    /// Calls that used up all their time.
    pub missed: u32,
    /// Gaps reported by the device. A missed deadline need not cause one.
    pub dropouts: u32,
}

impl Studio {
    #[must_use]
    pub fn buffer(&self) -> Buffer {
        self.venue.buffer()
    }

    #[must_use]
    pub fn audio_health(&self) -> AudioHealth {
        self.on
            .as_ref()
            .map_or_default(|_| self.venue.audio_health())
    }

    /// The outputs that there are now. Asking doesn't open any.
    #[must_use]
    pub fn outputs(&self) -> Vec<Output> {
        self.venue.outputs()
    }

    /// Where the sound was asked to go.
    #[must_use]
    pub fn output(&self) -> Destination {
        self.venue.output()
    }

    /// Where it goes. If what was asked for isn't there, that is the output of
    /// the system.
    #[must_use]
    pub fn goes_to(&self) -> Destination {
        self.venue.goes_to()
    }

    /// The same goes for the output. Even after Stop, a performance can still be
    /// handing back its take.
    #[must_use]
    pub fn can_change_buffer(&self) -> bool {
        !self.is_playing()
            && !self.is_capturing()
            && !self.finishing_recording()
            && !self.inputs.is_opening()
            && self.on.as_ref().is_none_or(|line| {
                line.stopping.is_none() && line.opening.is_none() && line.retry.is_none()
            })
    }

    /// The next stream is on its way. It can still turn out that it doesn't start.
    #[must_use]
    pub fn is_reopening(&self) -> bool {
        self.on.as_ref().is_some_and(|line| line.retry.is_some())
    }

    pub(super) fn change_buffer(&mut self, buffer: Buffer) {
        let before = self.buffer();
        if buffer == before || !self.can_change_buffer() {
            return;
        }
        self.change_request(Request::Buffer(buffer), Request::Buffer(before));
    }

    pub(super) fn change_output(&mut self, output: &Destination) {
        let before = self.output();
        // One that was missing can be there again.
        let is_there = self.goes_to() == before;
        if (*output == before && is_there && self.held_rate.is_none()) || !self.can_change_buffer()
        {
            return;
        }
        let Some(output) = output.among(&self.outputs()) else {
            // Leave alone what can be heard.
            let words = format!("Can't find {}", output.name());
            self.problems.say(About::Playing, words);
            return;
        };
        // What was said about the one before is over.
        self.problems.forget(About::Playing);
        self.change_request(Request::Output(output), Request::Output(before));
    }

    fn change_request(&mut self, request: Request, before: Request) {
        // A device may have disappeared or the feedback guard may have
        // tripped since the last time the window looked.
        self.tend_inputs();
        self.reopen(request, Some(before));
    }

    /// Fade out the old show. Its clock and readers belong to that stream.
    /// Leave the last take and the musician's input choices in place.
    pub(super) fn reopen(&mut self, request: Request, retry: Option<Request>) {
        self.ask(Ask::End);
        self.hang_up();
        self.inputs.close_streams();
        self.held_rate = Some(self.sample_rate());
        self.set_request(request);
        if !self.open_with(true, retry) {
            self.inputs.end_monitors();
            return;
        }
        self.tend_inputs();
        if self.on.as_ref().is_some_and(|line| !line.is_ready) {
            self.be_ready();
        }
    }

    fn set_request(&mut self, request: Request) {
        match request {
            Request::Buffer(buffer) => self.venue.set_buffer(buffer),
            Request::Output(output) => self.venue.set_output(output),
        }
    }

    /// Looking up a device does not commit its rate to the song. Until
    /// the workers have answered, edits still belong to the previous rate.
    pub(super) fn prepare_output(&mut self, retry: &mut Option<Request>) -> bool {
        let before = self.sample_rate();
        self.venue.look_again();
        let rate = self.venue.sample_rate();
        self.problems.forget_of(About::Plugin, "rate");
        if rate != before {
            self.held_rate = Some(before);
            self.listen();
            let mut silent = self.recall();
            if !silent.is_empty() {
                if let Some(previous) = retry.take() {
                    self.set_request(previous);
                    self.venue.look_again();
                }
                silent.sort();
                return self.keep_rate(&silent);
            }
        }
        self.held_rate = None;
        if rate != before {
            self.describe();
        }
        self.say_where(true);
        true
    }

    fn keep_rate(&mut self, silent: &[String]) -> bool {
        let ready = self.venue.sample_rate() == self.sample_rate();
        if ready {
            self.held_rate = None;
        }
        self.say_where(ready);
        let message = if ready {
            "Kept the previous rate. These plugins did not return their settings"
        } else {
            "Playback stopped. These plugins did not return their settings"
        };
        let mut words = super::files::some_of(message, silent);
        if !ready {
            words.push_str(". Try again, reconnect the previous output or remove the plugins. Removal may lose unsaved settings.");
        }
        self.problems.say_of(About::Plugin, "rate", words);
        self.news += 1;
        ready
    }

    /// Name an output that was asked for and isn't there.
    fn say_where(&mut self, connected: bool) {
        let wanted = self.output();
        if self.goes_to() == wanted {
            self.problems.forget(About::Output);
        } else {
            let name = wanted.name();
            let words = if connected {
                format!("Can't find {name}. Using System output")
            } else {
                format!("Can't find {name}")
            };
            self.problems.say(About::Output, words);
        }
    }
}
