//! The audio side knows small, local setting numbers. A program
//! belongs to just one device even when its sources reach many.

use crate::{Parameter, parameter::AMOUNT};

/// The first setting number reserved for a source. The control
/// numbers of a built-in device start at zero.
pub const FIRST: u32 = 256;

#[derive(Clone, Copy, Debug)]
pub(super) struct Term {
    pub at: usize,
    pub low: f64,
    pub high: f64,
}

impl Term {
    pub(super) fn by(self, position: f64) -> f64 {
        if position <= 0.0 {
            self.low
        } else if position >= 1.0 {
            self.high
        } else {
            self.low + (self.high - self.low) * position
        }
    }
}

#[derive(Debug)]
pub(super) struct Cell {
    knob: Parameter,
    held: f64,
    heard: Option<f64>,
    terms: Vec<Term>,
}

impl Cell {
    pub(super) fn new(knob: Parameter, held: f64, terms: Vec<Term>) -> Self {
        Self {
            knob,
            held,
            heard: None,
            terms,
        }
    }

    fn value(&self, earlier: &[Self]) -> f64 {
        let mut sum = self.held;
        for &term in &self.terms {
            sum += term.by(earlier[term.at].heard.unwrap_or(AMOUNT.usual));
        }
        self.knob.limited(sum)
    }
}

/// All the arithmetic to do before a built-in sees its settings.
#[derive(Debug)]
pub struct Program {
    pub(super) inputs: Vec<Cell>,
    pub(super) outputs: Vec<Cell>,
}

impl Program {
    /// Collect all turns on one frame, including changes of base.
    pub fn set(&mut self, setting: u32, value: f64) {
        let cell = if let Some(at) = setting.checked_sub(FIRST) {
            self.inputs.get_mut(at as usize)
        } else {
            self.outputs.get_mut(setting as usize)
        };
        if let Some(cell) = cell {
            cell.held = value;
        }
    }

    /// How many emissions can follow a single turn.
    #[must_use]
    pub fn width(&self) -> usize {
        self.outputs.len()
    }

    /// Work outside in. Do not re-trigger a device for a movement
    /// that did not change its sound.
    pub fn resolve(&mut self, mut say: impl FnMut(u32, f64)) {
        for at in 0..self.inputs.len() {
            let value = self.inputs[at].value(&self.inputs[..at]);
            self.inputs[at].heard = Some(value);
        }
        for cell in &mut self.outputs {
            let next = cell.value(&self.inputs);
            if cell
                .heard
                .is_none_or(|last| last.to_bits() != next.to_bits())
            {
                cell.heard = Some(next);
                say(cell.knob.id, next);
            }
        }
    }
}
