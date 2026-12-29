//! When a track plays which part of which sound.

mod following;
mod grains;

pub use grains::Phase;

use std::sync::Arc;

use timing::{Occurrence, OutOfRange, Quarters, Route};

use following::Clock;

use crate::{
    Cut, Follow, SoundWindow,
    cycle::{add, subtract, turns},
    prepared::Readings,
    segment::{MOST, Segment, Window},
};

impl crate::Song {
    /// The opening of a placement or a prospective launch. Count from
    /// its first sound, even after a gap. Use the scheduler's ages and
    /// polynomials, including the other side of a crossfade. A failure
    /// later in the preview must not cost the first frame.
    ///
    /// # Errors
    /// The placement or its first frame cannot be represented.
    pub fn opening(
        &self,
        route: &Route,
        placed: &crate::Placement,
        frames: u32,
    ) -> Result<Vec<(Occurrence, Cue)>, OutOfRange> {
        let clip = self.clip(placed.clip).ok_or(OutOfRange)?;
        let segment = Segment::of(clip, placed)?;
        let cuts = clip.cuts();
        let after = cuts.partition_point(|cut| cut.at <= placed.offset);
        let mut from = placed.at;
        if let Some(next) = cuts.get(after) {
            let previous = after.checked_sub(1).and_then(|i| cuts.get(i));
            let ended = match previous {
                None => true,
                Some(cut) => match cut.length {
                    Some(length) => cut.at.plus(length)? <= placed.offset,
                    None => false,
                },
            };
            if ended {
                from = from.plus(next.at.minus(placed.offset)?)?;
            }
        }
        let first = route.frame_at(from)?;
        let preview = |count: u32| {
            let last = first.get().checked_add(count.into()).ok_or(OutOfRange)?;
            let window = Window::new(route, first..Occurrence::new(last))?;
            let (events, _) = told(&[segment], route, &window, None, None)?;
            Ok::<_, OutOfRange>(events)
        };
        preview(frames.max(1)).or_else(|_| preview(1))
    }
}

/// What a track is told about sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    /// Whatever sounds ends here.
    Silence,
    /// This one is heard from here on, and nothing else.
    Sound {
        sound: u64,
        /// The frame of it that is heard here. It can be past its end.
        at: i64,
        /// Whether that is where its clip begins, and not somewhere in the middle.
        begins: bool,
    },
    /// A change of window on the same uninterrupted recording clock.
    Continue {
        sound: u64,
        window: SoundWindow,
        at: i64,
    },
    /// Prepared file motion, for either side of the current reading.
    /// None means this piece exceeds the speed limit.
    Motion {
        source: (u64, SoundWindow),
        outgoing: bool,
        duration: i64,
        elapsed: u16,
        motion: Option<timing::Motion>,
        grain: Option<timing::Grain>,
    },
    /// One fade between two readings. Advance them as one.
    Crossfade {
        incoming: (u64, SoundWindow),
        outgoing: (u64, Option<SoundWindow>),
        at: i64,
        other: i64,
    },
    /// An edited interval of a sound, in playback order.
    Window {
        sound: u64,
        window: SoundWindow,
        /// Frames since the interval began, including any skipped part.
        at: i64,
        /// True only on the first frame of the interval.
        begins: bool,
    },
}

/// A sound under way. Adjacent pieces can share the same origin. Even on a
/// common file frame a new direction, range or fade needs a new cue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sounding {
    sound: u64,
    window: Option<SoundWindow>,
    previous: Option<Previous>,
    clock: Option<Clock>,
    /// The frame on which its own first one would have been heard.
    began: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Previous {
    source: (u64, Option<SoundWindow>),
    began: i64,
    clock: Option<Clock>,
}

/// A piece of a sound, from when to when it is heard.
struct Turn {
    on: Occurrence,
    off: Occurrence,
    sounding: Sounding,
    maps: [Option<Arc<Follow>>; 2],
    /// The frame of the sound that its piece begins with.
    from: i64,
}

pub(crate) struct Span {
    pub(crate) on: Quarters,
    off: Quarters,
    pub(crate) base: Quarters,
}

impl Segment<'_> {
    /// The same bounds for a scheduled cut and for Capture. The file
    /// may have started before the gate that makes it audible.
    pub(crate) fn piece(&self, origin: Quarters, index: usize) -> Result<Option<Span>, OutOfRange> {
        let cuts = self.clip.cuts();
        let cut = &cuts[index];
        let mut last = self.clip.length();
        if let Some(next) = cuts.get(index.saturating_add(1)) {
            last = last.min(next.at);
        }
        if let Some(length) = cut.length {
            last = last.min(cut.at.plus(length)?);
        }
        let begins = add(origin, cut.at)?;
        let on = begins.max(self.from);
        let ends = add(origin, last)?;
        let off = self.to.map_or(ends, |to| to.min(ends));
        if on >= off {
            return Ok(None);
        }
        Ok(Some(Span {
            on,
            off,
            base: subtract(begins, cut.offset)?,
        }))
    }

    /// Every piece of a sound that it plays between two beats: where it is heard from and
    /// to, and where it would have begun if nothing of it was missing.
    pub(crate) fn pieces(
        &self,
        from: Quarters,
        to: Quarters,
        mut piece: impl FnMut((usize, &Cut), (Quarters, Quarters), Quarters) -> Result<(), OutOfRange>,
    ) -> Result<(), OutOfRange> {
        if self.clip.cuts().is_empty() {
            return Ok(());
        }
        let origin = subtract(self.from, self.offset)?;
        let length = self.clip.length();
        let repeats = |beat: Quarters| turns(subtract(beat, origin)?, length);
        for repeat in repeats(from.max(self.from))?..=repeats(to)? {
            let base = add(origin, length.times(repeat)?)?;
            for index in self
                .clip
                .cuts_around(subtract(from, base)?, subtract(to, base)?)
            {
                if let Some(span) = self.piece(base, index)? {
                    piece(
                        (index, &self.clip.cuts()[index]),
                        (span.on, span.off),
                        span.base,
                    )?;
                }
            }
        }
        Ok(())
    }

    /// The same as frames, for whatever is heard in a window.
    fn turns(
        &self,
        route: &Route,
        window: &Window,
        turns: &mut Vec<Turn>,
        mut readings: Option<&mut Readings<'_>>,
    ) -> Result<(), OutOfRange> {
        self.pieces(window.from, window.to, |(index, cut), (on, off), base| {
            let (on, off) = (route.frame_at(on)?, route.frame_at(off)?);
            if on >= off || off <= window.frames.start || on >= window.frames.end {
                return Ok(());
            }
            let old = readings
                .as_deref_mut()
                .and_then(|r| r.earlier(self.clip, index, cut));
            // The old and new file clocks can count from different
            // places in this same turn. Keep the old clock intact.
            let (cut, base) = if let Some(old) = old {
                (old, subtract(add(base, cut.offset)?, old.offset)?)
            } else {
                (cut, base)
            };
            // Its beginning was perhaps never played.
            let start = |base, skip| {
                let first = if base < self.from {
                    route.began(base, self.from)?
                } else {
                    route.frame_at(base)?
                };
                first.get().checked_sub(skip).ok_or(OutOfRange)
            };
            let began = start(base, cut.from)?;
            let previous = if let Some(old) = &cut.crossfade {
                let earlier = subtract(base, old.before)?;
                let began = start(earlier, old.from)?;
                Some(Previous {
                    source: (old.sound, old.window),
                    began,
                    clock: Clock::at(
                        route,
                        self.from,
                        earlier,
                        began,
                        old.window,
                        old.follow.as_deref(),
                    )?,
                })
            } else {
                None
            };
            let sound = cut.sound;
            turns.push(Turn {
                on,
                off,
                maps: [
                    cut.follow.clone(),
                    cut.crossfade.as_ref().and_then(|old| old.follow.clone()),
                ],
                sounding: Sounding {
                    clock: Clock::at(
                        route,
                        self.from,
                        base,
                        began,
                        cut.window(),
                        cut.follow.as_deref(),
                    )?,
                    previous,
                    sound,
                    began,
                    window: cut.window(),
                },
                from: cut.from,
            });
            if turns.len() > MOST {
                Err(OutOfRange)
            } else {
                Ok(())
            }
        })
    }
}

/// What a track is told, and what that leaves it with.
type Told = (Vec<(Occurrence, Cue)>, Option<Sounding>);

/// What a track has to be told over a window about the sounds in its segments, if this
/// is what it was told last, and what that leaves it with.
pub(crate) fn told(
    segments: &[Segment<'_>],
    route: &Route,
    window: &Window,
    mut now: Option<Sounding>,
    mut readings: Option<&mut Readings<'_>>,
) -> Result<Told, OutOfRange> {
    let (mut cues, mut turns) = (vec![], vec![]);
    if window.frames.is_empty() {
        return Ok((cues, now));
    }
    for segment in segments {
        segment.turns(route, window, &mut turns, readings.as_deref_mut())?;
    }
    turns.sort_unstable_by_key(|turn| turn.on);
    // Everything before this has been told.
    let mut from = window.frames.start;
    for Turn {
        on,
        off,
        mut sounding,
        maps,
        from: begins,
    } in turns
    {
        let on = on.max(from);
        if on > from && now.take().is_some() {
            cues.push((from, Cue::Silence));
        }
        if let Some(old) = now.filter(|old| old.without_paths() == sounding) {
            sounding = old;
        } else {
            let at = on.get().checked_sub(sounding.began).ok_or(OutOfRange)?;
            let sound = sounding.sound;
            let cue = match (sounding.window, sounding.previous) {
                (Some(window), Some(old)) => Cue::Crossfade {
                    incoming: (sound, window),
                    outgoing: old.source,
                    at,
                    other: on.get().checked_sub(old.began).ok_or(OutOfRange)?,
                },
                (Some(window), None) if now.is_some_and(|old| old.continues(sounding, on)) => {
                    Cue::Continue { sound, window, at }
                }
                (Some(window), None) => Cue::Window {
                    sound,
                    window,
                    at,
                    begins: at == 0,
                },
                (None, _) => Cue::Sound {
                    sound,
                    at,
                    begins: at == begins,
                },
            };
            cues.push((on, cue));
        }
        let end = off.min(window.frames.end);
        sounding.follow(route, on, end, maps, &mut cues)?;
        now = Some(sounding);
        from = off;
    }
    if from < window.frames.end && now.take().is_some() {
        cues.push((from, Cue::Silence));
    }
    Ok((cues, now))
}
