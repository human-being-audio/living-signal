//! The marks of a phrase live in song time, even when they come from
//! different microphones. Only Apply creates clips or changes the song.

use project::{Edit, Id, PadBank, Placement};
use timing::{ProjectFrame, Quarters};

use super::{FULL, MOST, Point, RANGE, STALE, Studio, Transient, Transients};

const CLOSE: &str = "Leave at least a 256th note on either side of the mark";
const MANY: &str = "Use at most 128 slices";

/// A fresh set of suggested boundaries. Grid steps count from the selection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SliceBy {
    Transients,
    Anchors,
    Grid(Quarters),
}

/// An exact boundary in the song, with its frame at the current rate.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SliceMark {
    pub at: Quarters,
    pub frame: i64,
}

/// One preview, valid for the selection and sample rate that created it.
#[derive(Debug)]
pub struct SliceDraft {
    opened: u64,
    step: Option<Id>,
    selected: Vec<(usize, Placement)>,
    points: Transients,
    edges: [SliceMark; 2],
    marks: Vec<SliceMark>,
}

impl Studio {
    /// Prepare a preview, including the unmarked file intervals that a
    /// manual mark, a grid line or an anchor can fall in.
    ///
    /// # Errors
    /// The selection is stale or too large, or it has no readable sound.
    pub fn slices(&self, selected: &[(usize, Placement)]) -> Result<SliceDraft, &'static str> {
        let points = self.transients(selected)?;
        if points.spans.is_empty() {
            return Err("Select clips with sound to slice");
        }
        let first = selected.iter().map(|(_, p)| p.at).min().ok_or(STALE)?;
        let mut last = first;
        for (_, p) in selected {
            last = last.max(p.at.plus(p.length).map_err(|_| RANGE)?);
        }
        let mark = |at| {
            let frame = points.tempo.frame_at(at).map_err(|_| RANGE)?.get();
            Ok::<_, &'static str>(SliceMark { at, frame })
        };
        let edges = [mark(first)?, mark(last)?];
        if !model::Clip::long_enough(last.minus(first).map_err(|_| RANGE)?) {
            return Err(CLOSE);
        }
        Ok(SliceDraft {
            opened: self.opened(),
            step: self.undo_step(),
            selected: selected.to_vec(),
            edges,
            points,
            marks: Vec::new(),
        })
    }
}

impl SliceDraft {
    /// The first boundary is the start of pad one. The last is its bank's end.
    #[must_use]
    pub const fn edges(&self) -> [SliceMark; 2] {
        self.edges
    }

    /// The editable boundaries, in playing order.
    #[must_use]
    pub fn marks(&self) -> &[SliceMark] {
        &self.marks
    }

    /// All tracks share one line. At a gap there is no waveform.
    #[must_use]
    pub fn detail(&self, frame: i64) -> Option<Transient<'_>> {
        let covers = |(_, span): &(usize, &super::Span)| (span.on..span.off).contains(&frame);
        let spans = self.points.spans.iter().enumerate().filter(covers);
        let (span, _) = spans.min_by_key(|(_, s)| s.track)?;
        self.points.locate(&Point { frame, span }, 0)
    }

    /// Replace the editable marks together. Coalesce attacks closer than
    /// a playable clip length and report how many were left out.
    ///
    /// # Errors
    /// The grid is too fine or the budget for finding anchors ran out.
    pub fn suggest(&mut self, by: SliceBy) -> Result<usize, &'static str> {
        let mut candidates = match by {
            SliceBy::Transients => self
                .points
                .points
                .iter()
                .map(|point| {
                    self.points
                        .locate(point, 0)
                        .map(|hit| SliceMark {
                            at: hit.at,
                            frame: hit.frame,
                        })
                        .ok_or(RANGE)
                })
                .collect::<Result<Vec<_>, _>>()?,
            SliceBy::Anchors => self.anchors()?,
            SliceBy::Grid(step) => self.grid(step)?,
        };
        let [first, last] = self.edges;
        candidates.retain(|m| first.frame < m.frame && m.frame < last.frame);
        candidates.sort_unstable_by_key(|m| m.at);
        candidates.dedup_by_key(|m| m.frame);
        let total = candidates.len();
        let mut prior = first;
        self.marks.clear();
        for mark in candidates {
            if apart(prior, mark) && apart(mark, last) {
                self.marks.push(mark);
                prior = mark;
                if self.marks.len() == PadBank::MOST - 1 {
                    break;
                }
            }
        }
        Ok(total - self.marks.len())
    }

    fn mark(&self, at: Quarters) -> Result<SliceMark, &'static str> {
        let frame = self.points.tempo.frame_at(at).map_err(|_| RANGE)?.get();
        Ok(SliceMark { at, frame })
    }

    fn anchors(&self) -> Result<Vec<SliceMark>, &'static str> {
        let mut found = Vec::new();
        let mut room = MOST;
        for span in &self.points.spans {
            let Some((follow, base)) = &span.clock else {
                continue;
            };
            let reverse = span.window.ok_or(RANGE)?.reverse;
            let zero = follow.zero(*base, reverse).map_err(|_| RANGE)?;
            let line = follow.map.points();
            let first = line.partition_point(|a| a.beat < follow.from);
            let last = line.partition_point(|a| a.beat <= follow.to);
            room = room.checked_sub(last - first).ok_or(FULL)?;
            for anchor in &line[first..last] {
                let at = if reverse {
                    zero.minus(anchor.beat)
                } else {
                    zero.plus(anchor.beat)
                };
                let mark = self.mark(at.map_err(|_| RANGE)?)?;
                if (span.on..span.off).contains(&mark.frame) {
                    found.push(mark);
                }
            }
        }
        Ok(found)
    }

    fn grid(&self, step: Quarters) -> Result<Vec<SliceMark>, &'static str> {
        if !model::Clip::long_enough(step) {
            return Err(CLOSE);
        }
        let [first, last] = self.edges;
        let mut marks = Vec::new();
        let mut at = first.at;
        loop {
            at = at.plus(step).map_err(|_| RANGE)?;
            if at >= last.at {
                return Ok(marks);
            }
            if marks.len() >= PadBank::MOST - 1 {
                return Err(MANY);
            }
            marks.push(self.mark(at)?);
        }
    }

    fn on_frame(&self, frame: i64) -> Result<SliceMark, &'static str> {
        if frame <= self.edges[0].frame || frame >= self.edges[1].frame {
            return Err(CLOSE);
        }
        let at = self.points.tempo.quarters_at(ProjectFrame::new(frame));
        let mark = self.mark(at)?;
        if frame != mark.frame {
            return Err(RANGE);
        }
        Ok(mark)
    }

    /// Add a boundary at a project frame and return its index.
    ///
    /// # Errors
    /// The mark is too close to another one or the bank is full.
    pub fn add(&mut self, frame: i64) -> Result<usize, &'static str> {
        if self.marks.len() >= PadBank::MOST - 1 {
            return Err(MANY);
        }
        let mark = self.on_frame(frame)?;
        let i = self.marks.partition_point(|m| m.frame < frame);
        self.fit(i, i, mark)?;
        self.marks.insert(i, mark);
        Ok(i)
    }

    fn fit(&self, left: usize, right: usize, mark: SliceMark) -> Result<(), &'static str> {
        let from = self.marks[..left].last().copied().unwrap_or(self.edges[0]);
        let to = self.marks.get(right).copied().unwrap_or(self.edges[1]);
        if apart(from, mark) && apart(mark, to) {
            Ok(())
        } else {
            Err(CLOSE)
        }
    }

    /// Change one line without moving a neighbour.
    ///
    /// # Errors
    /// No such mark, or the move would leave a short slice.
    pub fn move_to(&mut self, index: usize, frame: i64) -> Result<(), &'static str> {
        let mark = self.marks.get(index).ok_or(STALE)?;
        if frame == mark.frame {
            return Ok(());
        }
        let mark = self.on_frame(frame)?;
        self.fit(index, index + 1, mark)?;
        self.marks[index] = mark;
        Ok(())
    }

    /// Restore a mark at its exact beat, for example after cancelling a drag.
    ///
    /// # Errors
    /// No such mark, or its neighbours no longer leave room.
    pub fn restore(&mut self, index: usize, at: Quarters) -> Result<(), &'static str> {
        self.marks.get(index).ok_or(STALE)?;
        let mark = self.mark(at)?;
        self.fit(index, index + 1, mark)?;
        self.marks[index] = mark;
        Ok(())
    }

    /// Remove the chosen mark and join its neighbours.
    pub fn remove(&mut self, index: usize) {
        if index < self.marks.len() {
            self.marks.remove(index);
        }
    }

    /// Plan both halves of the edit without touching the selection.
    ///
    /// # Errors
    /// The source has changed, there are no marks or the work is too large.
    pub fn edit(&self, studio: &Studio) -> Result<Edit, &'static str> {
        if self.opened != studio.opened()
            || self.step != studio.undo_step()
            || self.points.tempo.sample_rate() != studio.sample_rate()
        {
            return Err(STALE);
        }
        let marks: Vec<_> = self.marks.iter().map(|m| m.at).collect();
        studio
            .project()
            .slice(&self.selected, &marks, studio.sample_rate())
    }
}

fn apart(a: SliceMark, b: SliceMark) -> bool {
    a.frame < b.frame && b.at.minus(a.at).is_ok_and(model::Clip::long_enough)
}
