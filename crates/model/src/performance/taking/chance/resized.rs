//! Across a change of cycle there is no single clip phase. A turn
//! starts under one version and ends on the next boundary of the last
//! version. Put both versions on the same beats before keeping keys.

use std::ops::Range;
use timing::{OutOfRange, Quarters, Rolls};

use super::{
    Clip, ClipId, Draws, Earlier, Note, NoteFields, Placement, Segment, add, combine, placement,
    subtract, turns,
};
use crate::{Cut, FileSource, segment::Window};

type Pieces = Vec<(Cut, Option<FileSource>)>;

fn active<'a>(current: &'a Clip, edits: &'a [Earlier]) -> &'a Clip {
    edits.first().map_or(current, |e| &e.clip)
}

fn boundary(origin: Quarters, at: Quarters, clip: &Clip) -> Result<Quarters, OutOfRange> {
    let length = clip.length();
    let visit = turns(subtract(at, origin)?, length)?;
    add(origin, length.times(visit)?)
}

impl Draws<'_> {
    pub(super) fn resized(
        &mut self,
        part: Segment<'_>,
        edits: &[Earlier],
        clips: &mut Vec<Clip>,
        out: &mut Vec<Placement>,
    ) -> Result<(), OutOfRange> {
        let origin = subtract(part.from, part.offset)?;
        let first = part.from.max(self.start);
        let end = part.to.ok_or(OutOfRange)?;
        let start = self.route.frame_at(first)?;
        let mut versions = &edits[edits.partition_point(|v| v.until <= start)..];
        let mut at = boundary(origin, first, active(part.clip, versions))?.max(part.from);
        if let Some(earlier) = part.between(None, Some(at))? {
            out.push(placement(earlier)?);
        }
        while at < end.min(self.until) {
            let edge = self.route.frame_at(at)?;
            versions = &versions[versions.partition_point(|v| v.until <= edge)..];
            if versions.is_empty() && !part.clip.has_chance() {
                break;
            }
            let mut source = active(part.clip, versions);
            let mut next = add(boundary(origin, at, source)?, source.length())?.min(end);
            for (i, edit) in versions.iter().enumerate() {
                let edge = self.route.frame_at(next)?;
                if edit.until > edge || (edit.until == edge && next == end) {
                    break;
                }
                // At the old boundary the new cycle may already be
                // in the middle of a note. Resolve its attack with
                // the old version, before cutting off that history.
                let changed = if edit.until == edge {
                    next
                } else {
                    self.route.quarters_at(edit.until)?
                };
                source = active(part.clip, &versions[i.saturating_add(1)..]);
                next = add(boundary(origin, changed, source)?, source.length())?.min(end);
            }
            let length = subtract(next, at)?;
            if length <= Quarters::ZERO {
                return Err(OutOfRange);
            }
            let clip = ClipId::new(u32::try_from(clips.len()).map_err(|_| OutOfRange)?);
            clips.push(self.across(part, at..next, versions)?);
            out.push(Placement {
                clip,
                at,
                length,
                offset: Quarters::ZERO,
                rolls: Rolls::default(),
            });
            at = next;
        }
        if let Some(rest) = part.between(Some(at), None)? {
            out.push(placement(rest)?);
        }
        Ok(())
    }

    fn across(
        &mut self,
        part: Segment<'_>,
        time: Range<Quarters>,
        edits: &[Earlier],
    ) -> Result<Clip, OutOfRange> {
        let mut prior = None;
        let mut cuts = vec![];
        let mut start = time.start;
        let mut earlier = edits;
        let mut edge = self.route.frame_at(start)?;
        let last = self.route.frame_at(time.end)?;
        loop {
            let version = match earlier.first() {
                Some(old) => old.segment(part, self.route)?,
                None => part,
            };
            let read = self.rebased(version, &time)?;
            let notes = match prior {
                None => read,
                Some(old) => combine(self.route, time.start, edge, &old, &read)?,
            };
            let change = earlier.first().filter(|e| e.until < last);
            let end = match change {
                Some(e) => self.route.quarters_at(e.until)?,
                None => time.end,
            };
            keep_cuts(version, time.start, start..end, &mut cuts)?;
            let Some(edit) = change else {
                return notes.with_sources(cuts).map_err(|_| OutOfRange);
            };
            prior = Some(notes);
            edge = edit.until;
            start = end;
            earlier = &earlier[1..];
        }
    }

    fn rebased(&mut self, part: Segment<'_>, time: &Range<Quarters>) -> Result<Clip, OutOfRange> {
        let length = subtract(time.end, time.start)?;
        let repeats = turns(length, part.clip.length())?
            .checked_add(2)
            .ok_or(OutOfRange)?;
        let count = usize::try_from(repeats).map_err(|_| OutOfRange)?;
        self.budget.expand(part.clip, count)?;
        let first = self.route.frame_at(time.start)?;
        let last = self.route.frame_at(time.end)?;
        let window = Window {
            from: time.start,
            to: time.end,
            frames: first..last,
        };
        let mut notes = vec![];
        let mut fields = NoteFields::new();
        part.visit(self.route, &window, |on, off, note, base| {
            if on >= last || off <= first {
                return Ok(());
            }
            let began = add(base, note.at)?;
            let end = add(began, note.length)?.min(time.end);
            let from = began.max(time.start);
            if from >= end {
                return Ok(());
            }
            let at = subtract(from, time.start)?;
            notes.push(Note {
                at,
                length: subtract(end, from)?,
                ..*note
            });
            if let Some(extra) = part.clip.note_fields(note) {
                fields.insert((note.key, at), extra.clone());
            }
            Ok(())
        })?;
        let shortest = Quarters::new(1, 64).ok_or(OutOfRange)?;
        let clip = Clip::new(length.max(shortest), notes).map_err(|_| OutOfRange)?;
        Ok(clip.with_note_fields(fields))
    }
}

fn keep_cuts(
    part: Segment<'_>,
    base: Quarters,
    time: Range<Quarters>,
    pieces: &mut Pieces,
) -> Result<(), OutOfRange> {
    let Some(piece) = part.between(Some(time.start), Some(time.end))? else {
        return Ok(());
    };
    piece.pieces(time.start, time.end, |(index, cut), (on, off), origin| {
        let kept = Cut {
            at: subtract(on, base)?,
            length: Some(subtract(off, on)?),
            offset: subtract(on, origin)?,
            ..cut.clone()
        };
        pieces.push((kept, piece.clip.file_source(index).cloned()));
        Ok(())
    })
}
