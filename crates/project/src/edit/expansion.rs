//! Bound the work of expanding short sources into ordinary notes and cuts.

use serde_json::Value;
use timing::OutOfRange;

use crate::document::Unknown;

/// A tiny source can repeat for years. Bound the work of expanding it, even
/// if no note or sound would end up in the copy.
const MOST: usize = 262_144;

#[derive(Default)]
pub(crate) struct Expansion {
    work: usize,
}

impl Expansion {
    /// The same charge that can refuse a later copy, including parsed fields.
    pub(crate) const fn near_limit(&self) -> bool {
        self.work >= MOST - MOST / 4
    }

    /// What was spent so far.
    pub(crate) const fn spent(&self) -> usize {
        self.work
    }

    pub(crate) fn spend(&mut self, count: usize) -> Result<(), OutOfRange> {
        if count > MOST - self.work {
            return Err(OutOfRange);
        }
        self.work += count;
        Ok(())
    }

    // An unknown field is copied along with every note or cut that carries
    // it. Count each value and each 64 bytes of text before cloning it.
    pub(crate) fn fields(&mut self, fields: &Unknown) -> Result<(), OutOfRange> {
        for (name, value) in fields {
            self.spend(name.len().div_ceil(64))?;
            self.value(value)?;
        }
        Ok(())
    }

    /// A whole clip with everything in it.
    pub(crate) fn clip(&mut self, clip: &crate::Clip) -> Result<(), OutOfRange> {
        self.spend(1 + clip.name.len().div_ceil(64))?;
        self.spend(clip.notes.len())?;
        self.spend(clip.sounds.len())?;
        self.fields(&clip.unknown)?;
        for note in &clip.notes {
            self.note_fields(note)?;
        }
        clip.sounds.iter().try_for_each(|cut| self.cut(cut))
    }

    pub(crate) fn note_fields(&mut self, note: &crate::Note) -> Result<(), OutOfRange> {
        if let Some(fields) = note.unknown() {
            self.fields(fields)?;
        }
        if let Some(old) = note.original_roll() {
            self.fields(&old.unknown)?;
        }
        Ok(())
    }

    pub(crate) fn cut(&mut self, cut: &crate::Cut) -> Result<(), OutOfRange> {
        self.fields(&cut.unknown)?;
        if let Some(other) = &cut.crossfade {
            other.charge(self)?;
        }
        cut.reading.charge(self)
    }

    fn value(&mut self, value: &Value) -> Result<(), OutOfRange> {
        self.spend(1)?;
        match value {
            Value::Number(n) => self.spend(n.as_str().len().div_ceil(64)),
            Value::String(s) => self.spend(s.len().div_ceil(64)),
            Value::Array(items) => items.iter().try_for_each(|item| self.value(item)),
            Value::Object(map) => self.fields(map),
            _ => Ok(()),
        }
    }

    /// Refuse a long repetition before starting on even the first turn.
    pub(super) fn check(&self, turns: i64, cost: usize) -> Result<(), OutOfRange> {
        let turns = usize::try_from(turns).map_err(|_| OutOfRange)?;
        if turns.max(1) > (MOST - self.work) / cost.max(1) {
            return Err(OutOfRange);
        }
        Ok(())
    }
}

#[test]
fn the_warning_includes_the_first_unit_of_the_last_quarter() {
    let mut budget = Expansion::default();
    budget.spend(196_607).unwrap();
    assert!(!budget.near_limit());
    budget.spend(1).unwrap();
    assert!(budget.near_limit());
    budget.spend(65_536).unwrap();
    assert!(budget.near_limit());
    assert!(budget.spend(1).is_err());
}
