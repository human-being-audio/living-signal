//! Close up, a long recording has thousands of pictures, and each takes frames from the
//! disk. So only those near what is on screen are drawn.

use rune::{ScrollPos, Tx};

use super::{Arranged, HEADER, Window};

/// Draw again in steps while scrolling. A picture is about as wide.
const STEP: f32 = 512.0;

/// From where to where waves are drawn, in points from where the song or a clip begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Seen {
    pub(crate) left: f32,
    pub(crate) right: f32,
}

impl Seen {
    /// For something that is small enough to be drawn as a whole.
    pub(crate) const ALL: Self = Self {
        left: f32::NEG_INFINITY,
        right: f32::INFINITY,
    };

    fn at(x: f32, room: f32) -> Self {
        let start = (x.max(0.0) / STEP).floor() * STEP - HEADER;
        Self {
            left: start - STEP,
            right: start + (room / STEP).ceil() * STEP + STEP * 2.0,
        }
    }

    fn covers(self, other: Self) -> bool {
        self.left <= other.left && other.right <= self.right
    }

    /// The same for a clip that begins there.
    pub(crate) fn within(self, x: f32) -> Self {
        Self {
            left: self.left - x,
            right: self.right - x,
        }
    }
}

impl Default for Seen {
    /// Nobody knows how wide the window is before it is laid out.
    fn default() -> Self {
        Self::at(0.0, 2_048.0)
    }
}

impl Arranged {
    /// A jump or a zoom can go far in a single frame. Draw what is there in the same one.
    /// Returns whether anything else is drawn now.
    pub(crate) fn prepare_scroll(&mut self, x: f32, room: f32) -> bool {
        let seen = Seen::at(x, room);
        let is_new = !self.seen.covers(seen);
        if is_new {
            self.seen = seen;
        }
        is_new
    }
}

pub(super) fn scroll(window: &mut Window, at: ScrollPos, tx: &mut Tx) {
    let is_new = window.arranged.prepare_scroll(at.offset[0], at.viewport[0]);
    if !is_new || window.studio.project().sounds.is_empty() {
        tx.live_only();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_that_is_drawn_already_is_not_drawn_again() {
        let mut arranged = Arranged::default();
        // The window is laid out, and scrolled a little.
        assert!(!arranged.prepare_scroll(0.0, 1_100.0));
        assert!(!arranged.prepare_scroll(300.0, 1_100.0));
        assert!(arranged.prepare_scroll(9_000.0, 1_100.0));
        assert!(!arranged.prepare_scroll(9_000.0, 1_100.0));
        assert!(arranged.prepare_scroll(0.0, 1_100.0));
        assert_eq!(arranged.seen, Seen::at(0.0, 1_100.0));
    }

    #[test]
    fn what_is_on_screen_is_always_drawn_and_little_else() {
        for x in [0.0, 1.0, 511.0, 512.0, 100_000.0] {
            for room in [300.0, 1_100.0, 2_560.0] {
                let Seen { left, right } = Seen::at(x, room);
                // The lanes begin to the right of their names.
                let (from, to) = (x - 180.0, x + room - 180.0);
                assert!(left <= from && to <= right, "{x} {room}");
                assert!(right - left <= room + 2_048.0, "{x} {room}");
            }
        }
    }
}
