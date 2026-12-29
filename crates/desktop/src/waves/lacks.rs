//! Most of a long sound is on the disk. Drawing never waits for that. It shows the overview,
//! and notes what it would need to do better.

use std::ops::Range;

use sound::{Frame, Patience, STEP, Sound};

/// What wasn't in memory for a picture. It is on its way.
#[derive(Default)]
pub(super) struct Lacks(Vec<(Sound, Range<usize>)>);

impl Lacks {
    pub(super) const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// How many frames that is.
    #[cfg(test)]
    pub(super) fn frames(&self) -> usize {
        self.0.iter().map(|(_, frames)| frames.len()).sum()
    }

    /// Whether all of it is there now, or never comes. If not, it is asked for again.
    pub(super) fn are_over(&self) -> bool {
        let is_open = |(sound, frames): &&(Sound, Range<usize>)| {
            !sound.has(frames.clone()) && sound.trouble().is_none()
        };
        // Ask for every part, and not only for the first one that isn't there.
        self.0.iter().filter(is_open).count() == 0
    }

    /// Whether these frames can be drawn one by one.
    pub(super) fn has(&mut self, sound: &Sound, frames: Range<usize>) -> bool {
        if sound.has(frames.clone()) {
            return true;
        }
        if sound.trouble().is_some() {
            return false;
        }
        // Columns follow one another, in either direction.
        if let Some((last, lacks)) = self.0.last_mut()
            && last.id() == sound.id()
            && frames.start <= lacks.end
            && lacks.start <= frames.end
        {
            *lacks = lacks.start.min(frames.start)..lacks.end.max(frames.end);
        } else {
            self.0.push((sound.clone(), frames));
        }
        false
    }

    /// The frames from one on, if they are there.
    pub(super) fn read(&mut self, sound: &Sound, from: usize, out: &mut [Frame]) -> bool {
        let frames = from..from + out.len();
        if !self.has(sound, frames.clone()) {
            return false;
        }
        sound.read(from, out, Patience::Glance);
        // Something that is heard can have taken their place just now.
        self.has(sound, frames)
    }

    /// As [`Sound::peak`], which needs the frames themselves for less than a step.
    pub(super) fn peak(&mut self, sound: &Sound, from: usize, to: usize) -> [f32; 2] {
        if to.saturating_sub(from) < STEP {
            self.has(sound, from..to);
        }
        sound.peak(from, to)
    }
}
