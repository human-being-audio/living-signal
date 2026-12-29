//! Showing a plugin only works on macOS so far.

use std::{thread, time::Duration};

use plugins::Press;

use crate::{
    Anything,
    plugin::{Plugin, Size},
};

/// There never is one, so nothing below runs. A reference to it can't be looked through to
/// say so: that alone is undefined.
pub(crate) enum Editor {}

#[expect(clippy::unused_self, reason = "the editor on macOS needs it")]
impl Editor {
    pub(crate) const CAN_BE: bool = false;

    pub(crate) fn open<P: Plugin>(_: &mut P, _: &str) -> Result<Self, Anything> {
        Err("it can't be shown on this system".into())
    }

    pub(crate) const fn bring_to_front(&mut self, _: &str) {
        unreachable!()
    }

    pub(crate) const fn resize(&self, _: Size) {
        unreachable!()
    }

    pub(crate) const fn look_after<P: Plugin>(&mut self, _: &mut P) -> bool {
        unreachable!()
    }

    pub(crate) const fn take_presses(&self) -> Vec<Press> {
        unreachable!()
    }

    pub(crate) const fn close<P: Plugin>(self, _: &mut P) {
        match self {}
    }
}

pub(crate) fn settle(longest: Duration, _: Option<&Editor>) {
    thread::sleep(longest);
}
