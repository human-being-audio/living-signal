//! Optional extra buses. The test host asks for one stereo and one
//! mono pair each way and must leave the middle stereo pair alone.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub(crate) struct Routes {
    pub(crate) mode: String,
    active: [AtomicU32; 2],
}

pub(crate) const NAMES: [&str; 4] = ["Main", "Stereo", "Spare", "Mono"];
pub(crate) const WIDTH: [u32; 4] = [2, 2, 2, 1];

impl Routes {
    pub(crate) fn open(initial: u32) -> Option<Self> {
        let mode = std::env::var("EXACT_ROUTES").ok()?;
        Some(Self {
            mode,
            active: std::array::from_fn(|_| AtomicU32::new(initial)),
        })
    }

    /// Numbers in the test oracle. The CLAP lists these in opposite
    /// orders, then another instance changes the order on each side.
    pub(crate) fn bus(&self, input: bool, index: usize) -> usize {
        if input && self.mode == "alone" {
            3
        } else if (self.mode == "swapped") == input && matches!(index, 1 | 3) {
            4 - index
        } else {
            index
        }
    }

    pub(crate) fn count(&self, input: bool) -> usize {
        if input && self.mode == "alone" { 1 } else { 4 }
    }

    pub(crate) fn set(&self, input: bool, index: usize, active: bool) -> bool {
        if index >= self.count(input) || self.mode == "refuse" {
            return false;
        }
        let mask = &self.active[usize::from(input)];
        if active {
            mask.fetch_or(1 << index, Relaxed);
        } else {
            mask.fetch_and(!(1 << index), Relaxed);
        }
        true
    }

    pub(crate) fn connected(&self, bus: usize) -> bool {
        bus == 0 || (bus != 2 && self.mode != "off")
    }

    pub(crate) fn ready(&self, input: bool, index: usize, bus: usize, mask: u64) -> bool {
        let on = self.active[usize::from(input)].load(Relaxed) & (1 << index) != 0;
        let active = self.connected(bus);
        let expected = if active {
            0
        } else if bus == 3 {
            1
        } else {
            3
        };
        on == (active || self.mode == "always") && mask == expected
    }
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Sample(pub(crate) [[f32; 2]; 4]);

impl Sample {
    pub(crate) fn out(self, bus: usize, side: usize) -> f32 {
        let [main, stereo, _, [mono, _]] = self.0;
        match bus {
            0 => main[side] + stereo[side] * 0.5 + mono * 0.25,
            1 => main[1 - side] - mono * 0.25,
            3 => stereo[0] - stereo[1] * 0.25,
            _ => 0.0,
        }
    }
}
