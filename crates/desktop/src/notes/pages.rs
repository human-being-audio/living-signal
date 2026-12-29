//! Lay out a few bars beyond the visible ones. Keep the next keyboard
//! stop even when there are many empty bars or the file is out of order.

use project::{Clip, Hit, Note};
use rune::{ScrollPos, Tx};

use super::{Open, Window, beats};

use crate::selection::{NoteKey, key};

#[derive(Clone, Copy)]
pub(super) struct Page {
    left: f32,
    right: f32,
}

impl Page {
    pub(super) fn shows(self, note: &Note, beat: f32) -> bool {
        let x = beats(note.at) * beat;
        x <= self.right && x + (beats(note.length) * beat).max(12.0) >= self.left
    }
}

#[derive(Default)]
pub(super) struct Pages {
    start: f32,
    focus: Option<NoteKey>,
    pressed: Option<NoteKey>,
}

// Rebuild in steps while scrolling. The roll spans the window.
const STEP: f32 = 192.0;

impl Pages {
    pub(super) fn visible(&self, width: f32) -> Page {
        Page {
            left: self.start - STEP,
            right: self.start + width + STEP * 2.0,
        }
    }

    pub(super) fn scroll(window: &mut Window, at: ScrollPos, tx: &mut Tx) {
        let Some(open) = &mut window.open else { return };
        if !open.prepare_scroll(at.offset[0]) {
            tx.live_only();
        }
    }

    pub(super) fn press(&mut self, hit: &Hit) {
        self.pressed = Some(key(hit));
    }

    pub(super) fn following(&self, hit: &Hit) -> bool {
        let at = key(hit);
        self.pressed == Some(at) || self.focus == Some(at)
    }

    pub(super) fn focus(&mut self, at: NoteKey, focused: bool) {
        if focused {
            self.focus = Some(at);
        } else if self.focus == Some(at) {
            self.focus = None;
        }
    }

    /// The first and last notes let Tab enter from either end. The
    /// neighbours of the focused note cover both directions within it.
    pub(super) fn stops(&self, clip: &Clip) -> impl Fn(usize) -> bool {
        let focus = self
            .focus
            .filter(|at| at.0 == clip.id)
            .and_then(|at| clip.notes.iter().position(|n| n.number == at.1));
        let end = clip.notes.len();
        move |i| i == 0 || i + 1 == end || focus.is_some_and(|j| j.abs_diff(i) <= 1)
    }
}

impl Open {
    /// A jump or a zoom can cross many pages in a single frame.
    /// Build the destination in the same frame as the scroll request.
    pub(crate) fn prepare_scroll(&mut self, x: f32) -> bool {
        let start = (x.max(0.0) / STEP).floor() * STEP;
        let changed = self.pages.start.to_bits() != start.to_bits();
        self.pages.start = start;
        changed
    }
}
