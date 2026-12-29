//! Only the editor understands file fields. A performance carries them
//! through note merges and repeated cuts as shared, opaque text.

use std::sync::Arc;

use crate::{Note, document::Unknown, edit::expansion::Expansion};

pub(crate) const LIMIT: &str = "Capture would repeat too many extra fields on notes or sounds.";

pub(crate) fn pack(fields: &Unknown) -> Option<Arc<str>> {
    if fields.is_empty() {
        return None;
    }
    Some(serde_json::Value::Object(fields.clone()).to_string().into())
}

pub(crate) fn unpack(text: &str, budget: &mut Expansion) -> Result<Unknown, &'static str> {
    // Limit the bytes before allocating, then charge for each parsed value.
    budget.spend(text.len().div_ceil(64)).map_err(|_| LIMIT)?;
    crate::json::check_names(text)?;
    let fields =
        serde_json::from_str(text).map_err(|_| "The extra fields in the take cannot be read.")?;
    budget.fields(&fields).map_err(|_| LIMIT)?;
    Ok(fields)
}

pub(crate) fn notes(clip: &model::Clip, budget: &mut Expansion) -> Result<Vec<Note>, &'static str> {
    clip.notes()
        .iter()
        .enumerate()
        .map(|(index, played)| {
            let mut note = Note::from(*played);
            if let Some(draw) = clip.chance(index) {
                note.chance = draw.thousandths;
                note.rolls_as = Some(draw.number);
                if draw.turn != 0 {
                    note.extra.get_or_insert_with(Default::default).from_roll =
                        Some(crate::note::FromRoll {
                            number: draw.number,
                            turn: draw.turn,
                            unknown: Unknown::new(),
                        });
                }
            }
            if let Some(text) = clip.note_fields(played) {
                note.extra.get_or_insert_with(Default::default).unknown = unpack(text, budget)?;
            }
            Ok(note)
        })
        .collect()
}
