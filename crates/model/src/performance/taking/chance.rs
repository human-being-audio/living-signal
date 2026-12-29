//! Preserve each heard turn before an overdub can change its notes.
//! A silent turn still owns its length and any cuts in its clip.

use std::collections::HashMap;

use super::super::{Playing, Source, versions::Earlier};
mod budget;
mod resized;

use timing::{Occurrence, OutOfRange, Quarters, Rolls, Route};

use self::budget::Budget;
use super::{Clip, Placement, Segment, placement};
use crate::{
    ClipId, Note, NoteFields,
    cycle::{add, subtract, turns},
};

pub(super) struct Draws<'a> {
    route: &'a Route,
    start: Quarters,
    until: Quarters,
    pub(super) budget: Budget,
}

impl<'a> Draws<'a> {
    pub(super) fn new(route: &'a Route, start: Quarters, until: Quarters) -> Self {
        Self {
            route,
            start,
            until,
            budget: Budget::new(),
        }
    }

    pub(super) fn keep(
        &mut self,
        line: &mut Vec<Placement>,
        clips: &mut Vec<Clip>,
        playing: &Playing,
        arrangement: &[Placement],
    ) -> Result<(), OutOfRange> {
        self.budget.next_track();
        let edited = !playing.versions.is_empty();
        if self.start >= self.until
            || (!edited
                && !line.iter().any(|p| {
                    p.at < self.until && clips.get(p.clip.index()).is_some_and(Clip::has_chance)
                }))
        {
            return Ok(());
        }
        let mut out = Vec::with_capacity(line.len());
        for &p in line.iter() {
            let clip = clips.get(p.clip.index()).ok_or(OutOfRange)?;
            let launch = edited
                && playing
                    .switches
                    .binary_search_by_key(&p.at, |s| s.at)
                    .is_ok_and(|i| playing.switches[i].to != Source::Arrangement);
            let edits = if edited {
                let at = if launch {
                    None
                } else {
                    let place = self.route.place(p.at)?;
                    let index = arrangement.partition_point(|a| a.at <= place);
                    index
                        .checked_sub(1)
                        .and_then(|i| arrangement.get(i))
                        .map(|a| a.at)
                };
                playing.versions.edits(p.clip, clip, at)
            } else {
                &[]
            };
            if (!clip.has_chance() && edits.is_empty())
                || p.at >= self.until
                || p.end().ok_or(OutOfRange)? <= self.start
            {
                out.push(p);
                continue;
            }
            let clip = clip.clone();
            let mut part = Segment::of(&clip, &p)?;
            if !clip.has_chance() && launch {
                part.rolls =
                    Rolls::launch(clip.origin().unwrap_or_else(|| p.clip.get().into()), p.at);
            }
            if edits.iter().any(|v| v.clip.length() != clip.length()) {
                self.resized(part, edits, clips, &mut out)?;
            } else {
                self.turns(part, edits, clips, &mut out)?;
            }
        }
        *line = out;
        Ok(())
    }

    fn turns(
        &mut self,
        part: Segment<'_>,
        edits: &[Earlier],
        clips: &mut Vec<Clip>,
        out: &mut Vec<Placement>,
    ) -> Result<(), OutOfRange> {
        let cycle = part.clip.length();
        let end = part.to.ok_or(OutOfRange)?;
        let origin = subtract(part.from, part.offset)?;
        // Skip any untouched repeats in one step. At either edge a held
        // note must get a single decision for its entire duration.
        let before = turns(subtract(self.start.max(part.from), origin)?, cycle)?;
        let mut base = add(origin, cycle.times(before)?)?;
        if let Some(earlier) = part.between(None, Some(base))? {
            out.push(placement(earlier)?);
        }
        // A version count identifies a source only within this placement.
        let mut heard = HashMap::new();
        while base < end.min(self.until) {
            let next = add(base, cycle)?;
            let mut turn = part.between(Some(base), Some(next))?.ok_or(OutOfRange)?;
            let first = self.route.frame_at(turn.from)?;
            let earlier = &edits[edits.partition_point(|v| v.until <= first)..];
            if !turn.clip.has_chance() {
                if earlier.is_empty() {
                    break;
                }
                turn.rolls = part.rolls.after(turns(subtract(base, origin)?, cycle)?)?;
            }
            let id = ClipId::new(u32::try_from(clips.len()).map_err(|_| OutOfRange)?);
            let copy = self.realise(turn, base, next, earlier, &mut heard)?;
            clips.push(copy);
            out.push(Placement {
                clip: id,
                rolls: Rolls::default(),
                ..placement(turn)?
            });
            base = next;
        }
        if let Some(later) = part.between(Some(base), None)? {
            out.push(placement(later)?);
        }
        Ok(())
    }
}

impl Draws<'_> {
    fn realise(
        &mut self,
        part: Segment<'_>,
        base: Quarters,
        next: Quarters,
        edits: &[Earlier],
        heard: &mut HashMap<(usize, u64), Clip>,
    ) -> Result<Clip, OutOfRange> {
        if part.from == base && part.to == Some(next) {
            let stable = match edits.first() {
                Some(old) if old.until < self.route.frame_at(next)? => None,
                Some(old) => Some(old.segment(part, self.route)?),
                None => Some(part),
            };
            if let Some(turn) = stable
                && turn.offset == Quarters::ZERO
                && turn.clip.notes().len() <= 64
            {
                let notes = turn.clip.notes();
                // The draw changes only notes. Cuts and their file positions
                // stay paired until Ages corrects each loop return separately.
                let candidates = notes.len().saturating_add(turn.clip.cuts().len());
                self.budget.inspect(candidates.saturating_add(1))?;
                self.budget.keep(1)?;
                let mask = turn.survivors(self.route)?;
                let key = (edits.len(), mask);
                if let Some(copy) = heard.get(&key) {
                    return Ok(copy.clone());
                }
                self.budget.keep(candidates)?;
                let kept = notes
                    .iter()
                    .enumerate()
                    .filter_map(|(i, n)| (mask & (1 << i) != 0).then_some(*n));
                let copy = turn.clip.with_captured_notes(kept.collect())?;
                heard.insert(key, copy.clone());
                return Ok(copy);
            }
        }
        self.budget.expand(part.clip, 1)?;
        self.heard(part, base, edits)
    }

    fn heard(
        &mut self,
        part: Segment<'_>,
        base: Quarters,
        edits: &[Earlier],
    ) -> Result<Clip, OutOfRange> {
        let Some(old) = edits.first() else {
            return part.heard(self.route);
        };
        let end = self.route.frame_at(part.to.ok_or(OutOfRange)?)?;
        let mut heard = self.earlier(part, old)?;
        for (i, edit) in edits.iter().enumerate() {
            if edit.until >= end {
                return Ok(heard);
            }
            let next = if let Some(next) = edits.get(i.saturating_add(1)) {
                self.earlier(part, next)?
            } else {
                part.heard(self.route)?
            };
            heard = combine(self.route, base, edit.until, &heard, &next)?;
        }
        Ok(heard)
    }

    fn earlier(&mut self, part: Segment<'_>, version: &Earlier) -> Result<Clip, OutOfRange> {
        let clip = &version.clip;
        self.budget.expand(clip, 1)?;
        if clip.length() != part.clip.length() {
            return Err(OutOfRange);
        }
        version.segment(part, self.route)?.heard(self.route)
    }
}

fn add_note(source: &Clip, note: Note, notes: &mut Vec<Note>, fields: &mut NoteFields) {
    if let Some(extra) = source.note_fields(&note) {
        fields.insert((note.key, note.at), extra.clone());
    }
    notes.push(note);
}

/// Mirror a handover. Keep the strike of a key already down and
/// follow the replacement's release. It cannot add a past strike.
fn combine(
    route: &Route,
    base: Quarters,
    at: Occurrence,
    before: &Clip,
    after: &Clip,
) -> Result<Clip, OutOfRange> {
    let mut notes = vec![];
    let mut fields = NoteFields::new();
    let mut held = [None; touch::KEYS as usize];
    let mut attack = [None; touch::KEYS as usize];
    let on = |note: &Note| route.frame_at(add(base, note.at)?);
    let end = |note: &Note| add(note.at, note.length);
    let off = |note: &Note| -> Result<_, OutOfRange> {
        let release = route.frame_at(add(base, end(note)?)?)?;
        Ok(release.max(crate::segment::following(on(note)?)?))
    };
    for &note in after.notes() {
        let k = usize::from(note.key);
        if on(&note)? >= at {
            attack[k].get_or_insert(note.at);
            add_note(after, note, &mut notes, &mut fields);
        } else if off(&note)? >= at {
            held[k] = Some(note);
        }
    }
    let cut = subtract(route.quarters_at(at)?, base)?;
    for &old in before.notes() {
        if on(&old)? >= at {
            continue;
        }
        let mut note = old;
        if off(&old)? >= at {
            let k = usize::from(old.key);
            let to = if let Some(new) = held[k] {
                note.release = new.release;
                note.release_order = new.release_order;
                end(&new)?
            } else {
                note.release = touch::Velocity::NONE;
                note.release_order = None;
                attack[k].map_or(cut, |next| cut.min(next))
            };
            note.length = subtract(to, note.at)?;
        }
        add_note(before, note, &mut notes, &mut fields);
    }
    Ok(before.with_captured_notes(notes)?.with_note_fields(fields))
}
