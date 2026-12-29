//! Capture each stretch of recording once. A change of input inside a
//! bar changes the file at that frame. It cannot replace the whole bar.

use timing::{MeterMap, Nudge, Occurrence, OutOfRange, Quarters, Route};

use super::{Performance, Recorded};
use crate::{Clip, Cut, Placement, Song, SongError, cycle::subtract, keys, segment::MOST, written};

#[derive(Clone, Copy)]
pub(super) enum Target {
    Arrangement,
    Passes,
}

/// The previous punch needed an entire held note. Every pass still
/// inside it would replace the very same placement again.
struct Held {
    end: Quarters,
    room: usize,
}

impl Held {
    fn after(track: &[Placement], clips: &[Clip], at: Quarters) -> Option<Self> {
        let placed = track.iter().find(|p| p.at < at && p.end() > Some(at))?;
        let end = placed.end()?;
        let clip = clips.get(placed.clip.index())?;
        let spans = |note: &crate::Note| note.at == Quarters::ZERO && note.length == placed.length;
        if !clip.notes().iter().any(spans) {
            return None;
        }
        // Even if every old cut survives, the next write must still
        // check the existing limit before we group any more passes.
        let room = MOST.saturating_sub(clip.cuts().len());
        Some(Self { end, room })
    }
}

/// The part of the track being recorded, and the room around it.
struct Punch {
    begins: Quarters,
    ends: Quarters,
    left: Quarters,
    right: Quarters,
}

impl Recorded {
    fn punch(
        &self,
        route: &Route,
        bars: &MeterMap,
        until: Quarters,
    ) -> Result<Option<Punch>, OutOfRange> {
        let from = route.quarters_at(self.from)?;
        let to = self.to.map(|to| route.quarters_at(to)).transpose()?;
        let to = to.map_or(until, |at| at.min(until));
        if from >= to {
            return Ok(None);
        }
        let (left, right) = keys::whole_bars_around(bars, from, to)?;
        if self.nudge == Nudge::default() {
            return Ok(Some(Punch {
                begins: from,
                ends: to,
                left,
                right,
            }));
        }
        // Move the frames, not a duration in beats. A tempo change can
        // separate the moment heard from the one the track is playing.
        let on_track = |heard: Occurrence| {
            let frame = heard.in_song(self.nudge)?;
            let beat = route.quarters_at(frame)?;
            if route.frame_at(beat)? != frame {
                return Err(OutOfRange);
            }
            Ok(beat)
        };
        let begins = on_track(self.from)?.max(Quarters::ZERO);
        let ends = on_track(route.frame_at(to)?)?;
        if begins >= ends {
            // The entire recording would precede the song. Keep the tape.
            return Err(OutOfRange);
        }
        // A small nudge over a bar line must not erase another bar.
        // An early track can play before the first frame of the tape.
        let first = on_track(Occurrence::new(0))?;
        let left = left.min(begins).max(first);
        let right = right.max(ends);
        Ok(Some(Punch {
            begins,
            ends,
            left,
            right,
        }))
    }

    fn cut(&self, route: &Route, start: Quarters) -> Result<Cut, OutOfRange> {
        // Start with this frame of the file. An offset inside the
        // cut would fade the first 64 frames as if joining mid-sound.
        Ok(Cut {
            sound: self.sound,
            from: route.frame_at(start)?.nudged(self.nudge)?.get(),
            ..Cut::default()
        })
    }
}

/// Recordings that share a bar, or consecutive passes held in one clip.
struct Span {
    start: Quarters,
    end: Quarters,
    /// Where the last recording ended, before adding room to finish a bar.
    through: Quarters,
    cuts: Vec<Cut>,
}

impl Span {
    fn new(
        route: &Route,
        recorded: &Recorded,
        start: Quarters,
        end: Quarters,
        through: Quarters,
        resumed_at: Option<Quarters>,
    ) -> Result<Self, OutOfRange> {
        // A clip can begin at the bar line. An input cannot begin
        // before a deleted track came back.
        let begins = resumed_at.map_or(start, |at| at.max(start));
        let mut cut = recorded.cut(route, begins)?;
        cut.at = subtract(begins, start)?;
        let cuts = vec![cut];
        Ok(Self {
            start,
            end,
            through,
            cuts,
        })
    }

    fn end_input(&mut self) -> Result<(), OutOfRange> {
        let last = self.cuts.last_mut().ok_or(OutOfRange)?;
        last.length = Some(self.through.minus(self.start)?.minus(last.at)?);
        Ok(())
    }

    fn next_pass(
        &mut self,
        mut cut: Cut,
        through: Quarters,
        end: Quarters,
    ) -> Result<(), OutOfRange> {
        cut.at = subtract(self.end, self.start)?;
        // A later replacement would give each retained cut an explicit end.
        let previous = self.cuts.last_mut().ok_or(OutOfRange)?;
        previous.length = Some(subtract(cut.at, previous.at)?);
        self.cuts.push(cut);
        self.through = through;
        self.end = end;
        Ok(())
    }

    fn switch(
        &mut self,
        mut cut: Cut,
        at: Quarters,
        through: Quarters,
        end: Quarters,
    ) -> Result<(), OutOfRange> {
        // A following cut stops its predecessor. With a gap, stop the
        // earlier cut explicitly and leave silence until the new input.
        if self.through < at {
            self.end_input()?;
        }
        cut.at = at.minus(self.start)?;
        self.cuts.push(cut);
        self.through = through;
        self.end = end;
        Ok(())
    }
}

impl Performance {
    pub(super) fn write_sound(
        &self,
        song: &Song,
        track: usize,
        until: Quarters,
        clips: &mut keys::Clips,
        line: &mut Vec<Placement>,
        target: Target,
    ) -> Result<(), SongError> {
        let recordings = &self.tracks[track].recorded;
        if recordings.is_empty() {
            return Ok(());
        }
        let route = &self.route;
        let bars = written::meters(route, song.meters(), until)?;
        let mut rest = std::mem::take(line).into_iter().peekable();
        let mut overlap = vec![];
        // Only temporary lines can omit a superseded clip. The whole
        // Arrangement exposes every one. With one continuous recording
        // we know each pass adds exactly one cut at the return.
        let group = matches!(target, Target::Passes) && recordings.len() == 1;
        let mut put = |span: Span| -> Result<Option<Held>, SongError> {
            // Placements and spans are each in order and never overlap
            // their neighbors. A held note can grow the span only as far
            // as the edge of its placement. Keep that piece for the next
            // punch, without revisiting each earlier pass of the loop.
            while let Some(placed) = rest.next_if(|placed| placed.at < span.end) {
                overlap.push(placed);
            }
            let done = overlap.partition_point(|placed| placed.end() <= Some(span.start));
            line.extend(overlap.drain(..done));
            keys::write_sound(
                clips,
                &mut overlap,
                (route, &bars),
                (span.start, span.end),
                span.cuts,
            )?;
            Ok(if group {
                Held::after(&overlap, &clips.all, span.end)
            } else {
                None
            })
        };
        let mut held: Option<Held> = None;
        let mut current: Option<Span> = None;
        let mut removed = false;
        for recorded in recordings {
            let resumed = removed;
            removed = recorded.removed;
            let Some(Punch {
                begins,
                ends,
                left,
                right,
            }) = recorded.punch(route, &bars, until)?
            else {
                continue;
            };
            // An early track can put a short input entirely beyond the
            // final pass. Never return a successful take without its tape.
            if matches!(target, Target::Passes) && begins >= until {
                return Err(OutOfRange.into());
            }
            // Choose passes from the actual recording. A bar may contain
            // several passes that were never recorded.
            for number in route.pass_at(begins)?.. {
                let pass = route.pass(number)?;
                let start = pass.from.map_or(left, |at| at.max(left));
                let end = pass.to.map_or(right, |at| at.min(right));
                let through = end.min(ends);
                if let Some(span) = current.as_mut().filter(|old| start < old.end) {
                    let cut = recorded.cut(route, begins)?;
                    span.switch(cut, begins, through, end)?;
                } else if let Some(span) = current.as_mut().filter(|old| {
                    old.end == start
                        && held
                            .as_ref()
                            .is_some_and(|note| end <= note.end && old.cuts.len() < note.room)
                }) {
                    let cut = recorded.cut(route, start)?;
                    span.next_pass(cut, through, end)?;
                } else {
                    if let Some(span) = current.take() {
                        held = put(span)?;
                    }
                    let resumed_at = resumed.then_some(begins);
                    current = Some(Span::new(route, recorded, start, end, through, resumed_at)?);
                }
                if through >= ends {
                    if removed && through < end {
                        current.as_mut().ok_or(OutOfRange)?.end_input()?;
                    }
                    break;
                }
            }
        }
        if let Some(span) = current {
            put(span)?;
        }
        line.extend(overlap);
        line.extend(rest);
        Ok(())
    }
}
