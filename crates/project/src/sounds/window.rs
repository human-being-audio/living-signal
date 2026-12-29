//! What a reading plays at one sample rate.

use model::{ClipGain, OriginalFrames, SoundWindow, Speed};

use super::{Exact, FURTHEST, Reading, Sound};

impl Reading {
    /// The frame that is heard first at a sample rate, and the window. A window has its
    /// own first frame, so beside it the other one is zero.
    pub(crate) fn resolve(&self, file: &Sound, rate: u32) -> Option<(i64, Option<SoundWindow>)> {
        if !self.is_open() {
            return Some((0, Some(self.window(file, rate)?)));
        }
        // Behind the end there is nothing to hear.
        let last = Exact::whole(file.frames.min(FURTHEST));
        let first = self.from.min(last).frame(rate, file.rate)?;
        if self.gain == ClipGain::UNITY {
            return Some((first, None));
        }
        let window = SoundWindow {
            gain: self.gain,
            map_rate: None,
            original: None,
            first,
            end: file.end_at(rate)?,
            reverse: false,
            fade_in: 0,
            fade_out: 0,
        };
        Some((0, Some(window)))
    }

    /// The same as a window, whether it is open or not. `None` if that is nothing at every
    /// rate. At a low one a short window can be empty, and then it is silent.
    pub(crate) fn window(&self, file: &Sound, rate: u32) -> Option<SoundWindow> {
        if self.map.is_some() {
            return None;
        }
        let frames = Exact::whole(file.frames);
        let has_place = file.frames <= FURTHEST
            && rate > 0
            && self.from < self.to.unwrap_or(frames).min(frames);
        // Only the file itself has a rate that is the same for everybody.
        let has_rest = || {
            let own = self.window_at(file, file.rate);
            own.is_some_and(|own| own.first < own.end)
        };
        (has_place
            && self.limit.is_none_or(|limit| limit > self.advance)
            && ((self.advance == Exact::ZERO && self.limit.is_none()) || has_rest()))
        .then(|| self.window_at(file, rate))?
    }

    /// Every number here fits. A place is never behind the end of the file, and a time is
    /// never longer than what there is to hear.
    fn window_at(&self, file: &Sound, rate: u32) -> Option<SoundWindow> {
        let direct = self.speed == Speed::NORMAL;
        // Another speed goes by the frames of the file. A fractional step has to see both
        // sides of its place, and nothing that isn't in the window.
        let grid = if direct { rate } else { file.rate };
        let eof = file.end_at(grid)?;
        let place = |at: Exact| at.frame(grid, file.rate).map_or(eof, |at| at.min(eof));
        let first = place(self.from);
        let inside = self.to.filter(|to| *to < Exact::whole(file.frames));
        let end = inside.map_or(eof, place);
        let original = OriginalFrames {
            first: first.unsigned_abs(),
            end: end.unsigned_abs(),
            rate: file.rate,
            output: rate,
            speed: self.speed,
        };
        let (mut first, mut end) = if direct {
            (first, end)
        } else {
            (0, original.duration()?)
        };
        let up_to =
            |time: Exact, most: i64| time.frame(rate, 1).map_or(most, |time| time.min(most));
        let advance = up_to(self.advance, end - first);
        if let Some(limit) = self.limit {
            let count = up_to(limit, end - first);
            if direct && self.backwards {
                first = end - count;
            } else {
                end = first + count;
            }
        }
        if direct && self.backwards {
            end -= advance;
        } else {
            first += advance;
        }
        let fade_in = up_to(self.fade_in, end - first);
        Some(SoundWindow {
            gain: self.gain,
            map_rate: None,
            original: (!direct).then_some(original),
            first,
            end,
            reverse: self.backwards,
            fade_in,
            fade_out: up_to(self.fade_out, end - first - fade_in),
        })
    }
}

/// Prepare an original for the player or for a close view of its samples.
/// Call before playback. A missing or incompatible source has no reading.
#[must_use]
pub fn speed_reader(file: &sound::Sound, window: SoundWindow) -> Option<sound::varispeed::Reading> {
    let range = window.original?;
    // A slip can round up to the very end after a rate change.
    // The physical interval stays valid. No sample is exposed.
    if file.rate() != range.output || window.first < 0 || window.end < window.first {
        return None;
    }
    let file = file.original(range.rate)?;
    let plan = sound::varispeed::Plan::new(range.rate, range.output, range.speed.ratio()).ok()?;
    let first = usize::try_from(range.first).ok()?;
    let end = usize::try_from(range.end).ok()?;
    let reading = plan.prepare(file, first..end, window.reverse).ok()?;
    (window.end <= reading.duration()).then_some(reading)
}

impl Sound {
    /// The converter keeps one output for each position before the end.
    pub(crate) fn end_at(&self, rate: u32) -> Option<i64> {
        if self.frames > FURTHEST || self.rate == 0 {
            return None;
        }
        let frames = u128::from(self.frames) * u128::from(rate);
        i64::try_from(frames.div_ceil(u128::from(self.rate))).ok()
    }
}
