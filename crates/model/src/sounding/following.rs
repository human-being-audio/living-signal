//! Move either side of a reading by the beats played. A new piece
//! of motion does not by itself start or retire a voice.

use std::sync::Arc;

use timing::{Occurrence, OutOfRange, Path, Quarters, Route};

use super::{Cue, Follow, MOST, SoundWindow, Sounding};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Clock {
    map: u64,
    pub(super) zero: Quarters,
    pub(super) since: Quarters,
    duration: i64,
    last: Option<(Path, Option<timing::Grain>)>,
}

impl Clock {
    pub(super) fn at(
        route: &Route,
        since: Quarters,
        base: Quarters,
        began: i64,
        window: Option<SoundWindow>,
        follow: Option<&Follow>,
    ) -> Result<Option<Self>, OutOfRange> {
        let Some(follow) = follow else {
            return Ok(None);
        };
        let reverse = window.ok_or(OutOfRange)?.reverse;
        let zero = follow.zero(base, reverse)?;
        let end = route.frame_at(follow.end(base)?)?;
        let duration = end.get().checked_sub(began).ok_or(OutOfRange)?;
        Ok(Some(Self {
            map: follow.id,
            zero,
            since: if follow.map.pitch().is_some() {
                since
            } else {
                Quarters::ZERO
            },
            duration,
            last: None,
        }))
    }

    fn send(
        &mut self,
        route: &Route,
        mut at: Occurrence,
        end: Occurrence,
        reading: &Reading<'_>,
        cues: &mut Vec<(Occurrence, Cue)>,
    ) -> Result<(), OutOfRange> {
        let window = reading.source.1;
        while at < end {
            let mut path = reading
                .follow
                .map
                .path(route, at, self.zero, window.reverse)?;
            let grain = self.grain(route, at, &mut path, reading.follow, window.reverse)?;
            if self.last != Some((path, grain)) {
                if cues.len() >= MOST {
                    return Err(OutOfRange);
                }
                let elapsed = at.get().checked_sub(path.first.get()).ok_or(OutOfRange)?;
                let elapsed = u16::try_from(elapsed).map_err(|_| OutOfRange)?;
                cues.push((
                    at,
                    Cue::Motion {
                        source: reading.source,
                        outgoing: reading.outgoing,
                        duration: self.duration,
                        elapsed,
                        motion: path.motion,
                        grain,
                    },
                ));
                self.last = Some((path, grain));
            }
            at = path.end;
        }
        Ok(())
    }
}

struct Reading<'a> {
    source: (u64, SoundWindow),
    outgoing: bool,
    follow: &'a Follow,
}

impl Sounding {
    pub(super) fn without_paths(mut self) -> Self {
        if let Some(clock) = &mut self.clock {
            clock.last = None;
        }
        if let Some(clock) = self.previous.as_mut().and_then(|old| old.clock.as_mut()) {
            clock.last = None;
        }
        self
    }

    /// A shared source frame alone doesn't tell us if the beats
    /// agree. Compare the two transforms at recording beat zero.
    pub(super) fn continues(self, next: Self, at: Occurrence) -> bool {
        let (Some(a), Some(b)) = (self.clock, next.clock) else {
            return false;
        };
        let (Some(left), Some(right)) = (self.window, next.window) else {
            return false;
        };
        // A fade elsewhere in either cut is not a fade at this
        // boundary. In particular the outgoing voice of a completed
        // crossfade must not trigger a second safety tail.
        let clear = |first: i64, window: SoundWindow, duration| {
            let window = window.timed(duration);
            let age = at.get().saturating_sub(first);
            (window.fade_in..=duration.saturating_sub(window.fade_out)).contains(&age)
        };
        self.sound == next.sound
            && a.map == b.map
            && a.zero == b.zero
            && left.reverse == right.reverse
            && left.gain == right.gain
            && clear(self.began, left, a.duration)
            && clear(next.began, right, b.duration)
    }

    pub(super) fn follow(
        &mut self,
        route: &Route,
        at: Occurrence,
        end: Occurrence,
        maps: [Option<Arc<Follow>>; 2],
        cues: &mut Vec<(Occurrence, Cue)>,
    ) -> Result<(), OutOfRange> {
        let first = cues.len();
        let [current, other] = maps;
        if let (Some(clock), Some(follow)) = (&mut self.clock, current) {
            let reading = Reading {
                source: (self.sound, self.window.ok_or(OutOfRange)?),
                outgoing: false,
                follow: &follow,
            };
            let end = end.min(Occurrence::new(self.began.saturating_add(clock.duration)));
            clock.send(route, at, end, &reading, cues)?;
        }
        if let (Some(old), Some(follow)) = (&mut self.previous, other) {
            let clock = old.clock.as_mut().ok_or(OutOfRange)?;
            let reading = Reading {
                source: (old.source.0, old.source.1.ok_or(OutOfRange)?),
                outgoing: true,
                follow: &follow,
            };
            let fade = self.window.ok_or(OutOfRange)?.fade_in;
            let until = old
                .began
                .saturating_add(clock.duration)
                .min(self.began.saturating_add(fade));
            clock.send(route, at, end.min(Occurrence::new(until)), &reading, cues)?;
            // Preserve onset before both curves on the first frame.
            cues[first..].sort_by_key(|(frame, _)| *frame);
        }
        Ok(())
    }
}
