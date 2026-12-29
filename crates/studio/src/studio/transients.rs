//! Look up attacks in the file that actually plays. An attack in a
//! repeated clip has a different musical position on each turn.

mod slicing;
pub use slicing::{SliceBy, SliceDraft, SliceMark};

use super::Studio;
use crate::Reading;
use model::{Cut, SoundWindow};
use project::Placement;
use sound::Sound;
use std::sync::Arc;
use timing::{OutOfRange, ProjectFrame, Quarters, TempoMap};

/// Keep both the number of source intervals examined and the number of
/// candidate frames bounded. A tiny clip can play millions of times.
const MOST: usize = 65_536;
const FULL: &str = "Choose a smaller stretch of music to find transients";
const RANGE: &str = "The selection is too precise to locate transients";
const STALE: &str = "Select the clips again";

/// An attack in a particular turn of the selected music, possibly adjusted
/// by hand. The frame counts from the beginning of the song.
#[derive(Debug)]
pub struct Transient<'a> {
    pub at: Quarters,
    pub frame: i64,
    pub track: usize,
    pub clip: usize,
    pub file: project::Id,
    pub sound: &'a Sound,
    pub window: Option<SoundWindow>,
    pub beat: Option<model::BeatReading<'a>>,
    /// Frame in the sound, or age inside a window in playback order.
    pub age: i64,
    /// The part of the file that plays here, in the same units as age.
    pub ages: [i64; 2],
    /// How far the marker has moved from the detected attack in frames.
    pub adjustment: i64,
}

/// A shared set of attacks. Simultaneous hits make one point.
#[derive(Debug)]
pub struct Transients {
    tempo: TempoMap,
    points: Vec<Point>,
    spans: Vec<Span>,
}

#[derive(Debug)]
struct Point {
    frame: i64,
    span: usize,
}

/// A file or a window on it as heard during one turn of a placement.
#[derive(Debug)]
struct Span {
    clip: usize,
    track: usize,
    sound: Sound,
    file: project::Id,
    window: Option<SoundWindow>,
    clock: Option<(Arc<model::Follow>, Quarters)>,
    begins: Quarters,
    zero: i64,
    on: i64,
    off: i64,
}

#[derive(Clone, Copy)]
struct Interval {
    clip: usize,
    track: usize,
    begin: Quarters,
    end: Quarters,
    base: Quarters,
}

impl Transients {
    #[must_use]
    pub fn len(&self) -> usize {
        self.points.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// The first attack on or after the cursor, or the last if all are earlier.
    /// For an empty selection, index zero gives no point.
    #[must_use]
    pub fn index_at(&self, at: Quarters) -> usize {
        let frame = self.tempo.frame_at(at).map_or(0, ProjectFrame::get);
        self.points
            .partition_point(|p| p.frame < frame)
            .min(self.len().saturating_sub(1))
    }

    /// A manual correction stays in the same exposed part of the same file.
    #[must_use]
    pub fn get(&self, index: usize, adjustment: i64) -> Option<Transient<'_>> {
        self.locate(self.points.get(index)?, adjustment)
    }

    fn locate(&self, p: &Point, adjustment: i64) -> Option<Transient<'_>> {
        let span = &self.spans[p.span];
        let frame = p
            .frame
            .saturating_add(adjustment)
            .clamp(span.on, span.off - 1);
        // A beat between frames may share its first frame with a later
        // beat. Keep this exact boundary, so a split leaves no sliver.
        let at = if frame == span.on && self.tempo.frame_at(span.begins).ok()?.get() == frame {
            span.begins
        } else {
            self.tempo.quarters_at(ProjectFrame::new(frame))
        };
        if self.tempo.frame_at(at).ok()?.get() != frame {
            return None;
        }
        let beat = match &span.clock {
            Some((follow, base)) => Some(
                follow
                    .playing(&self.tempo, *base, span.window?.reverse)
                    .ok()?,
            ),
            None => None,
        };
        Some(Transient {
            beat,
            at,
            frame,
            track: span.track,
            clip: span.clip,
            sound: &span.sound,
            file: span.file,
            window: span.window,
            age: frame - span.zero,
            ages: [span.on - span.zero, span.off - span.zero],
            adjustment: frame - p.frame,
        })
    }

    fn collect(
        &mut self,
        interval: Interval,
        sound: &Sound,
        cut: &Cut,
    ) -> Result<(), &'static str> {
        let Interval {
            clip,
            track,
            begin,
            end,
            base,
        } = interval;
        let from = cut.from;
        let window = cut.window();
        let beat = match &cut.follow {
            Some(f) => Some(
                f.playing(&self.tempo, base, window.ok_or(RANGE)?.reverse)
                    .map_err(|_| RANGE)?,
            ),
            None => None,
        };
        let window = window.map(|w| beat.map_or(w, |b| w.timed(b.length)));
        let frame = |beat| {
            self.tempo
                .frame_at(beat)
                .map(ProjectFrame::get)
                .map_err(|_| RANGE)
        };
        let zero = frame(base)?.checked_sub(from).ok_or(RANGE)?;
        let frames = i64::try_from(sound.length()).map_err(|_| RANGE)?;
        let (first, last, reverse) =
            window.map_or((0, frames, false), |w| (w.first, w.end, w.reverse));
        let original = window.and_then(|w| w.original);
        if first < 0 || (beat.is_none() && original.is_none() && last > frames) || last <= first {
            return Ok(());
        }
        let on = frame(begin)?.max(zero);
        let off = frame(end)?.min(zero.saturating_add(last - first));
        if on >= off {
            return Ok(());
        }
        let left = on - zero;
        let right = off - zero;
        let (file, lo, hi) = file_interval(sound, window, beat, (first, last), (left, right))?;
        let attacks = file.attacks(reverse);
        let index =
            |at| attacks.partition_point(|&f| f < usize::try_from(at).unwrap_or(usize::MAX));
        let found = &attacks[index(lo)..index(hi)];
        if found.len() > MOST - self.points.len() {
            return Err(FULL);
        }
        let span = self.spans.len();
        self.spans.push(Span {
            clip,
            track,
            sound: sound.clone(),
            file: project::Id::numbered(cut.sound),
            clock: cut.follow.clone().map(|f| (f, base)),
            window,
            begins: begin,
            zero,
            on,
            off,
        });
        for &sample in found {
            let age = if let Some(b) = beat {
                // Backwards the boundary after the sample arrives first.
                let frame = u64::try_from(sample).map_err(|_| RANGE)?;
                b.age(frame.saturating_add(u64::from(reverse)))
                    .ok_or(RANGE)?
            } else if let Some(source) = original {
                source.nearest_age(sample as u64, reverse).ok_or(RANGE)? - first
            } else {
                let frame = i64::try_from(sample).map_err(|_| RANGE)?;
                if reverse {
                    last - 1 - frame
                } else {
                    frame - first
                }
            };
            let frame = zero.checked_add(age).ok_or(RANGE)?;
            if (on..off).contains(&frame) {
                self.points.push(Point { frame, span });
            }
        }
        Ok(())
    }
}

fn file_interval<'a>(
    sound: &'a Sound,
    window: Option<SoundWindow>,
    beat: Option<model::BeatReading<'_>>,
    (first, last): (i64, i64),
    (left, right): (i64, i64),
) -> Result<(&'a Sound, u64, u64), &'static str> {
    let reverse = window.is_some_and(|w| w.reverse);
    let original = window.and_then(|w| w.original);
    Ok(if let Some(b) = beat {
        let file = sound
            .original(b.follow.map.rate())
            .ok_or("Wait for the original sound")?;
        let frames = b.frames(left..right).ok_or(RANGE)?;
        (file, frames.start, frames.end)
    } else if let Some(source) = original {
        let file = sound
            .original(source.rate)
            .ok_or("Wait for the original sound")?;
        let range = source
            .samples_at(first + left..first + right, reverse)
            .ok_or(RANGE)?;
        (file, range.start, range.end)
    } else if reverse {
        (
            sound,
            (last - right).unsigned_abs(),
            (last - left).unsigned_abs(),
        )
    } else {
        (
            sound,
            (first + left).unsigned_abs(),
            (first + right).unsigned_abs(),
        )
    })
}

struct CutInClip<'a> {
    cut: Cut,
    sound: Option<&'a Sound>,
}

fn interval(
    track: usize,
    p: Placement,
    turn: Quarters,
    clip_end: Quarters,
    cut: &Cut,
    next: Quarters,
) -> Result<Option<Interval>, OutOfRange> {
    let start = turn.plus(cut.at)?;
    let begin = start.max(p.at);
    let mut end = turn.plus(next)?.min(clip_end);
    if let Some(length) = cut.length {
        end = end.min(start.plus(length)?);
    }
    if end <= begin {
        return Ok(None);
    }
    Ok(Some(Interval {
        clip: p.clip as usize,
        track,
        begin,
        end,
        base: start.minus(cut.offset)?,
    }))
}

impl Studio {
    /// Find the transients in selected placements on the Arrangement.
    /// Use project time before manual track offsets, as for the waveform.
    ///
    /// # Errors
    /// A placement is stale, the tempo or interval does not fit, or more
    /// than 65,536 cuts or candidate attacks would have to be considered.
    pub fn transients(&self, selected: &[(usize, Placement)]) -> Result<Transients, &'static str> {
        if selected.len() > MOST {
            return Err(FULL);
        }
        let project = self.project();
        if !project.still_selected(selected) {
            return Err(STALE);
        }
        let tempo = self.pulse.as_ref().ok_or(RANGE)?.tempo.clone();
        let rate = tempo.sample_rate();
        let resolve = project.prepare_cuts(rate);
        let mut seen = Transients {
            tempo,
            spans: vec![],
            points: vec![],
        };
        let mut remaining = MOST;
        for &(track, p) in selected {
            let clip = project.clips.get(p.clip as usize).ok_or(STALE)?;
            if clip.sounds.is_empty() {
                continue;
            }
            if clip.length <= Quarters::ZERO {
                return Err(RANGE);
            }
            // Reject a long run of a short loop before walking every turn.
            // If the product cannot be represented, count as we go below.
            let turns = i64::try_from(remaining / clip.sounds.len()).map_err(|_| FULL)?;
            if let (Ok(need), Ok(limit)) = (p.offset.plus(p.length), clip.length.times(turns))
                && need > limit
            {
                return Err(FULL);
            }
            let mut cuts = Vec::with_capacity(clip.sounds.len());
            for cut in &clip.sounds {
                let (cut, file) = resolve(cut).ok_or(RANGE)?;
                let sped =
                    cut.follow.is_some() || cut.window().is_some_and(|w| w.original.is_some());
                let sound = match self.library.reading_for(file, sped) {
                    Some(Reading::Ready(s)) if s.rate() == rate => Some(s),
                    Some(Reading::Missing(_)) => None,
                    _ => return Err("Wait for the sounds to finish loading"),
                };
                cuts.push(CutInClip { cut, sound });
            }
            cuts.sort_by_key(|c| c.cut.at);
            let end = p.at.plus(p.length).map_err(|_| RANGE)?;
            let mut turn = p.at.minus(p.offset).map_err(|_| RANGE)?;
            while turn < end {
                remaining = remaining.checked_sub(cuts.len()).ok_or(FULL)?;
                for (i, c) in cuts.iter().enumerate() {
                    let Some(sound) = c.sound else {
                        continue;
                    };
                    let next = cuts
                        .get(i + 1)
                        .map_or(clip.length, |n| n.cut.at.min(clip.length));
                    let span = interval(track, p, turn, end, &c.cut, next).map_err(|_| RANGE)?;
                    if let Some(span) = span {
                        seen.collect(span, sound, &c.cut)?;
                    }
                }
                turn = turn.plus(clip.length).map_err(|_| RANGE)?;
            }
        }
        seen.points
            .sort_unstable_by_key(|p| (p.frame, seen.spans[p.span].track));
        seen.points.dedup_by_key(|p| p.frame);
        Ok(seen)
    }
}
