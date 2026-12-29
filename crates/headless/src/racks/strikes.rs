//! A direct selector edit has no lane to replay at handover.
//! Save one choice per held key in the old split. The new one
//! reads a fixed snapshot prepared on the control thread.

use std::sync::{
    OnceLock,
    atomic::{
        AtomicBool, AtomicI64, AtomicU8,
        Ordering::{Relaxed, SeqCst},
    },
};
use timing::Occurrence;

const UP: u8 = 128;

#[derive(Debug)]
struct Key {
    start: AtomicI64,
    selector: AtomicU8,
    // Used only by the one writer.
    picked_up: AtomicBool,
}

impl Key {
    // One writer. It marks the key up before changing its start,
    // then publishes the new position. Read at one point in that
    // order, never combining two strikes at different times.
    fn held(&self) -> Option<(i64, u8)> {
        loop {
            let from = self.start.load(SeqCst);
            let selector = self.selector.load(SeqCst);
            if selector == UP {
                return None;
            }
            if from == self.start.load(SeqCst) {
                return Some((from, selector));
            }
        }
    }
}

#[derive(Debug)]
struct Picks {
    through: i64,
    held: [Option<(i64, u8)>; 128],
}

#[derive(Debug)]
pub(crate) struct Strikes {
    shift: i64,
    down: [Key; 128],
    before: OnceLock<Picks>,
}

impl Strikes {
    pub(crate) fn new(shift: i64) -> Self {
        Self {
            shift,
            down: std::array::from_fn(|_| Key {
                start: AtomicI64::new(0),
                selector: AtomicU8::new(UP),
                picked_up: AtomicBool::new(false),
            }),
            before: OnceLock::new(),
        }
    }

    /// Before preparing the engine, never on the audio thread.
    pub(crate) fn inherit(&self, old: &Self, next: i64) {
        let held = std::array::from_fn(|i| old.down[i].held());
        let through = next.saturating_sub(old.shift);
        self.before.get_or_init(|| Picks { through, held });
    }

    pub(super) fn up(&self, key: u8) {
        self.down[usize::from(key)].selector.store(UP, SeqCst);
    }

    /// The old strike can be reissued on the first frame of a
    /// shorter warm-up. Use its original start again at the next edit.
    pub(super) fn strike(&self, key: u8, frame: Occurrence, position: u8) -> u8 {
        let at = frame.get().saturating_sub(self.shift);
        let index = usize::from(key);
        let earlier = self.before.get().and_then(|picks| {
            let pair = picks.held[index]?;
            (pair.0 <= at && at <= picks.through && !self.down[index].picked_up.swap(true, Relaxed))
                .then_some(pair)
        });
        let (from, selector) = earlier.unwrap_or((at, position));
        self.down[index].start.store(from, SeqCst);
        self.down[index].selector.store(selector, SeqCst);
        selector
    }
}

#[test]
fn picking_up_and_striking_again_at_the_handover_share_a_frame_but_not_a_choice() {
    let old = Strikes::new(0);
    old.strike(60, Occurrence::new(11_264), 0);
    let new = Strikes::new(3000);
    new.inherit(&old, 16_640);
    let at = Occurrence::new(19_640);
    assert_eq!(new.strike(60, at, 100), 0);
    new.up(60);
    assert_eq!(new.strike(60, at, 100), 100);
}
