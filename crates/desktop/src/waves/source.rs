//! Pictures always run left to right in playback time, even for a reversed file.

mod changed;
mod mapped;
pub(super) use mapped::Key as ClockKey;

use std::ops::Range;

use model::SoundWindow;
use sound::{STEP, Sound};

use super::{ROWS, lacks::Lacks};

/// Both pictures use ages in the incoming window. The outgoing file
/// has already played this far when the shared ramp starts.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Outgoing {
    ahead: usize,
    fade_in: i64,
}

#[derive(Clone, Copy)]
pub(super) struct Source<'a> {
    pub clock: Option<(model::BeatReading<'a>, u64)>,
    pub sound: &'a Sound,
    pub window: Option<SoundWindow>,
    pub outgoing: Option<Outgoing>,
    /// What the song says about it, which has the places where nothing arrived.
    pub file: Option<&'a project::Sound>,
}

impl<'a> Source<'a> {
    pub(super) fn new(sound: &'a Sound, window: Option<SoundWindow>) -> Self {
        Self {
            sound,
            window,
            outgoing: None,
            file: None,
            clock: None,
        }
    }

    pub(super) fn with(mut self, file: Option<&'a project::Sound>) -> Self {
        self.file = file;
        self
    }

    /// How many frames of its window were heard before the first one here.
    pub(super) fn ahead(self) -> i64 {
        let ahead = self.outgoing.map_or(0, |old| old.ahead);
        i64::try_from(ahead).unwrap_or(i64::MAX)
    }

    pub(super) fn identity(self) -> u64 {
        self.clock
            .map(|(clock, _)| clock.follow.map.rate())
            .or_else(|| self.window.and_then(|w| w.original).map(|o| o.rate))
            .and_then(|rate| self.sound.original(rate))
            .unwrap_or(self.sound)
            .id()
    }

    /// The last column of the overlap must not borrow a later peak
    /// from the full-height part of this same sound.
    pub(super) fn incoming(mut self) -> Self {
        if let Some(window) = &mut self.window {
            if window.reverse && window.original.is_none() && self.clock.is_none() {
                window.first = window.end - window.fade_in;
            } else {
                window.end = window.first + window.fade_in;
            }
            // The original fade out begins at or after the end of the ramp.
            window.fade_out = 0;
        }
        self
    }

    pub(super) fn outgoing(
        sound: &'a Sound,
        window: Option<SoundWindow>,
        ahead: i64,
        incoming: SoundWindow,
    ) -> Option<Self> {
        let ahead = usize::try_from(ahead).ok()?;
        let window = window.unwrap_or(SoundWindow {
            gain: model::ClipGain::UNITY,
            map_rate: None,
            original: None,
            first: 0,
            end: i64::try_from(sound.length()).ok()?,
            reverse: false,
            fade_in: 0,
            fade_out: 0,
        });
        Some(Self {
            sound,
            window: Some(window),
            outgoing: Some(Outgoing {
                ahead,
                fade_in: incoming.fade_in,
            }),
            file: None,
            clock: None,
        })
    }

    /// At overview scales start the first column just before the window,
    /// so all the interior columns can use the file's existing peak table.
    /// A window that fits in a single column needs no alignment.
    pub(super) fn lead(self, step: usize) -> usize {
        let Some(window) = self.window else {
            return 0;
        };
        if self.clock.is_some() || window.original.is_some() || step < STEP || self.len() <= step {
            return 0;
        }
        let ahead = self.outgoing.map_or(0, |old| old.ahead);
        if window.reverse {
            let end = usize::try_from(window.end).unwrap_or_default() - ahead;
            end.next_multiple_of(STEP) - end
        } else {
            (usize::try_from(window.first).unwrap_or_default() + ahead) % STEP
        }
    }

    pub(super) fn len(self) -> usize {
        let frames = self.sound.length();
        let Some(window) = self.window else {
            return frames;
        };
        let (Ok(first), Ok(end)) = (usize::try_from(window.first), usize::try_from(window.end))
        else {
            return 0;
        };
        if let Some((clock, _)) = self.clock {
            if window.end > clock.length || self.sound.original(clock.follow.map.rate()).is_none() {
                return 0;
            }
        } else if window.map_rate.is_some() {
            return 0;
        } else if let Some(o) = window.original {
            if o.output != self.sound.rate()
                || o.duration().is_none_or(|n| window.end > n)
                || self
                    .sound
                    .original(o.rate)
                    .is_none_or(|s| o.end > s.length() as u64)
            {
                return 0;
            }
        } else if end > frames {
            return 0;
        }
        let len = end.saturating_sub(first);
        self.outgoing.map_or(len, |old| {
            let ramp = usize::try_from(old.fade_in).unwrap_or_default();
            len.saturating_sub(old.ahead).min(ramp)
        })
    }

    /// Prepare a close reading once for the whole picture.
    pub(super) fn peaks(
        self,
        step: usize,
    ) -> impl FnMut(&mut Lacks, usize, usize) -> [f32; 2] + 'a {
        let level = self.window.map_or(1.0, |w| project::sound_level(w.gain));
        let mut mapped = mapped::Peaks::new(self, step);
        let mut reading = self
            .window
            .filter(|w| step <= changed::DETAIL && w.original.is_some())
            .and_then(|w| project::speed_reader(self.sound, w));
        move |lacks, from, to| {
            let Some(window) = self.window else {
                return lacks.peak(self.sound, from, to);
            };
            if level == 0.0 {
                return [0.0; 2];
            }
            if self.clock.is_some() {
                mapped
                    .as_mut()
                    .and_then(|p| p.column(self, level, lacks, from..to))
                    .unwrap_or_default()
            } else if window.original.is_some() {
                changed::peak(self, window, level, reading.as_mut(), lacks, from..to)
                    .unwrap_or_default()
            } else {
                peak(self, window, level, lacks, from..to).unwrap_or_default()
            }
        }
    }

    #[cfg(test)]
    pub(super) fn peak(self, from: usize, to: usize) -> [f32; 2] {
        self.peaks(to - from)(&mut Lacks::default(), from, to)
    }
}

/// A long request to `Sound::peak` rounds out to whole overview steps. Never
/// let that bring in a peak on the other side of a cut. Take partial steps
/// directly from the file. A full step can use the overview when the gain
/// changes by at most 1/64 across it. Use the gain at its middle then.
fn peak(
    source: Source<'_>,
    window: SoundWindow,
    level: f32,
    lacks: &mut Lacks,
    columns: Range<usize>,
) -> Option<[f32; 2]> {
    let Source {
        sound, outgoing, ..
    } = source;
    let ahead = i64::try_from(outgoing.map_or(0, |old| old.ahead)).ok()?;
    let mut age = i64::try_from(columns.start).ok()?.checked_add(ahead)?;
    let end = i64::try_from(columns.end).ok()?.checked_add(ahead)?;
    let gain_at = |age| {
        let gain = window.gain_at(age);
        outgoing.map_or(gain, |old| {
            gain * (1.0 - SoundWindow::blend(age - ahead, old.fade_in))
        })
    };
    let gradual = i64::try_from(STEP * ROWS).ok()?;
    let length = window.end.checked_sub(window.first)?;
    let fade_out = length.saturating_sub(window.fade_out);
    let mut low = 0.0_f32;
    let mut high = 0.0_f32;
    while age < end {
        let at = usize::try_from(window.frame_at(age)?).ok()?;
        let available = if window.reverse {
            at % STEP + 1
        } else {
            STEP - at % STEP
        };
        let mut count = available.min(usize::try_from(end - age).ok()?);
        let rising = age < window.fade_in;
        // Away from a ramp, read every complete step in one lookup.
        if outgoing.is_none() && !rising && count == STEP && age < fade_out {
            let flat = usize::try_from(end.min(fade_out) - age).ok()?;
            count = count.max(flat / STEP * STEP);
        }
        let first = if window.reverse { at + 1 - count } else { at };
        let next = age + i64::try_from(count).ok()?;
        let falling = next > fade_out;
        // Two simultaneous gains can change twice as fast as one.
        let gradual = if outgoing.is_some() && (rising || falling) {
            gradual * 2
        } else {
            gradual
        };
        let slow = (!rising || window.fade_in > gradual)
            && (!falling || window.fade_out > gradual)
            && outgoing.is_none_or(|old| old.fade_in > gradual);
        let is_even = (outgoing.is_none() && !rising && !falling) || (count == STEP && slow);
        let mut near = [[0.0; 2]; STEP];
        if is_even || !lacks.read(sound, first, near.get_mut(..count)?) {
            let [bottom, top] = lacks.peak(sound, first, first + count);
            let gain = gain_at(age.midpoint(next));
            low = low.min(bottom * level * gain);
            high = high.max(top * level * gain);
        } else {
            for frame in age..next {
                let index = usize::try_from(window.frame_at(frame)?).ok()?;
                let [left, right] = near[index.checked_sub(first)?];
                let gain = gain_at(frame);
                low = low.min(left.min(right) * level * gain);
                high = high.max(left.max(right) * level * gain);
            }
        }
        age = next;
    }
    Some([low, high])
}
