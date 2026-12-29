//! Likely places to trim a sound, prepared once alongside its overview.
//! Listen to the channels separately so opposite polarities cannot cancel.
//! Two linear passes, with no copy of the sound. Positions in either list
//! are at least ten milliseconds apart, including on hostile input.

use super::Frame;

/// The frames of a sound, wherever they are. Those that somebody looks at are close
/// together.
pub(crate) trait Frames {
    fn count(&self) -> usize;
    fn get(&self, index: usize) -> Option<Frame>;
}

impl Frames for [Frame] {
    fn count(&self) -> usize {
        self.len()
    }

    fn get(&self, index: usize) -> Option<Frame> {
        self.get(index).copied()
    }
}

// Require an abrupt change of at least -60 dBFS and four times the recent
// changes of slope. A steady tone can be much louder than the attack.
const FLOOR: f32 = 0.001;
const RISE: f32 = 4.0;

/// Maxima over ten milliseconds. Carry the previous block while the new
/// one fills so an attack crossing a block boundary is still one attack.
#[derive(Clone, Copy, Default)]
struct Peaks {
    level: f32,
    change: f32,
}

#[derive(Default)]
struct Channel {
    last: f32,
    slope: f32,
    recent: Peaks,
    here: Peaks,
}

struct Candidate {
    edge: bool,
    noise_floor: Option<f32>,
}

impl Candidate {
    fn starts(
        self,
        frames: &(impl Frames + ?Sized),
        index: usize,
        reverse: bool,
        channel: usize,
    ) -> bool {
        (self.edge && starts(frames, index, reverse, channel))
            || self
                .noise_floor
                .is_some_and(|floor| burst(frames, index, reverse, channel, floor))
    }
}

impl Channel {
    /// There is no history at a file boundary. Estimate the usual slope
    /// over the next two milliseconds. A loud first frame can be a lone
    /// click, or part of a noise burst that dies away over the next 40 ms.
    fn begin(first: f32, samples: impl Iterator<Item = f32> + Clone, gap: usize) -> (Self, bool) {
        let first = clean(first);
        let mut previous = first;
        let mut peak = first.abs();
        let mut level = 0.0;
        let mut change = 0.0;
        let mut count = 0.0_f32;
        for (i, sample) in samples.clone().take(gap / 5).enumerate() {
            let sample = clean(sample);
            if i < 4 {
                peak = peak.max(sample.abs());
            }
            level += sample.abs();
            change += (sample - previous).abs();
            count += 1.0;
            previous = sample;
        }
        level /= count.max(1.0);
        change /= count.max(1.0);
        let click = first.abs() > FLOOR.max(RISE * level);
        let mut noise = false;
        if first.abs() > FLOOR && peak > level * 0.6 && change > level {
            let mut later = 0.0;
            let mut number = 0.0;
            for sample in samples.skip(gap * 4).take(gap / 2) {
                later += clean(sample).abs();
                number += 1.0;
            }
            noise = number > 0.0 && level * number > later * 1.25;
        }
        let state = Self {
            last: first,
            recent: Peaks { change, level: 0.0 },
            ..Self::default()
        };
        (state, click || noise)
    }

    fn step(&mut self, input: f32) -> Candidate {
        let sample = clean(input);
        let slope = sample - self.last;
        let change = (slope - self.slope).abs();
        let limit = FLOOR.max(RISE * self.here.change.max(self.recent.change));
        let edge = change.min(slope.abs()) > limit;
        let background = self.recent.level.max(self.here.level);
        let rough = self.recent.level > FLOOR && self.recent.change > self.recent.level * 1.5;
        let noise_floor = (rough && sample.abs() > background * 1.1).then_some(background);
        self.last = sample;
        self.slope = slope;
        self.here.level = self.here.level.max(sample.abs());
        self.here.change = self.here.change.max(change);
        Candidate { edge, noise_floor }
    }
}

// Only the detector uses these values. A corrupt sample cannot poison the
// rest of the analysis or overflow the difference of two slopes.
fn clean(sample: f32) -> f32 {
    if sample.is_finite() {
        sample.clamp(-16.0, 16.0)
    } else {
        0.0
    }
}

pub(super) fn find(rate: u32, frames: &(impl Frames + ?Sized), reverse: bool) -> Box<[usize]> {
    if rate == 0 || frames.count() == 0 {
        return Box::default();
    }
    // A missing frame inside the file means the page read failed.
    // Stop there, even on a recording with hours left to visit.
    let order = 0..frames.count();
    let sample = |index| Some((index, frames.get(index)?));
    let mut hits = if reverse {
        listen(rate, frames, reverse, order.rev().map_while(sample))
    } else {
        listen(rate, frames, reverse, order.map_while(sample))
    };
    if reverse {
        hits.reverse();
    }
    hits.into()
}

/// From four successive slopes, extrapolate the slope at an edge.
/// The fourth difference estimates how far to trust the cubic fit.
fn toward([x0, x1, x2, x3, x4]: [f32; 5]) -> (f32, f32) {
    let [s0, s1, s2, s3] = [x1 - x0, x2 - x1, x3 - x2, x4 - x3];
    let [c0, c1, c2] = [s1 - s0, s2 - s1, s3 - s2];
    let third = c2 - c1;
    (s3 + c2 + third, (third - (c1 - c0)).abs())
}

/// Look on both sides of a strong edge. For a hit over a smooth tone the
/// jump and the change in slope point in opposite directions. A hit that
/// cancels some of the tone can still be an attack.
fn starts(frames: &(impl Frames + ?Sized), index: usize, reverse: bool, channel: usize) -> bool {
    let at = |offset: isize| {
        let point = index.checked_add_signed(if reverse { -offset } else { offset })?;
        Some(clean(frames.get(point)?[channel]))
    };
    let before = at(-1).unwrap_or_default();
    let now = at(0).unwrap_or_default();
    let jump = now - before;
    if now == 0.0 && at(1).unwrap_or_default() == 0.0 {
        return false;
    }
    // A linear fade crosses the edge at its usual slope.
    if let Some(later) = at(8)
        && ((later - now) / 8.0 - jump).abs() < jump.abs() * 0.000_25
    {
        return false;
    }
    let start = index.checked_sub(if reverse { 4 } else { 5 });
    let last = start.and_then(|n| frames.get(n.checked_add(9)?));
    if let Some(start) = start
        && last.is_some()
    {
        let near = |i| clean(frames.get(start + i).unwrap_or_default()[channel]);
        let mut samples: [f32; 10] = std::array::from_fn(near);
        if reverse {
            samples.reverse();
        }
        let (incoming, left) = toward(std::array::from_fn(|i| samples[i]));
        let (backward, right) = toward(std::array::from_fn(|i| samples[9 - i]));
        let outgoing = -backward;
        let step = jump - incoming.midpoint(outgoing);
        let change = outgoing - incoming;
        let noise = left.max(right).max(step.abs() * 8.0 * f32::EPSILON);
        if step.abs() > 2.0 * change.abs() && change.abs() > 4.0 * noise {
            return step * change < 0.0;
        }
    }
    // Flipping polarity at the same level is common on square and saw waves.
    if (before + now).abs() < jump.abs() * 0.05 {
        return false;
    }
    // Do not mark a return to silence.
    now.abs() > before.abs() * 0.5
}

/// A jump over a noisy tail may take several samples to reach full
/// strength. Require both polarities to clear the old peak soon after it.
fn burst(
    frames: &(impl Frames + ?Sized),
    index: usize,
    reverse: bool,
    channel: usize,
    level: f32,
) -> bool {
    let mut high = false;
    let mut low = false;
    for i in 0..32 {
        let Some(at) = index.checked_add_signed(if reverse { -i } else { i }) else {
            break;
        };
        let Some(frame) = frames.get(at) else { break };
        let v = clean(frame[channel]);
        high |= v > level * 1.6;
        low |= v < -level * 1.6;
        if high && low {
            return true;
        }
    }
    false
}

fn listen(
    rate: u32,
    frames: &(impl Frames + ?Sized),
    reverse: bool,
    mut order: impl Iterator<Item = (usize, Frame)> + Clone,
) -> Vec<usize> {
    let mut hits = vec![];
    let Some((first, frame)) = order.next() else {
        return hits;
    };
    let gap = (rate.div_ceil(100) as usize).max(8);
    let begin = |side: usize| {
        let samples = order.clone().map(|(_, sample)| sample[side]);
        Channel::begin(frame[side], samples, gap)
    };
    let (mut left, first_left) = begin(0);
    let (mut right, first_right) = begin(1);
    let mut rest = 0;
    if first_left || first_right {
        hits.push(first);
        rest = gap;
    }
    let mut remaining = gap;
    for (index, [l, r]) in order {
        let a = left.step(l);
        let b = right.step(r);
        rest = rest.saturating_sub(1);
        if rest == 0 && (a.starts(frames, index, reverse, 0) || b.starts(frames, index, reverse, 1))
        {
            hits.push(index);
            rest = gap;
        }
        remaining -= 1;
        if remaining == 0 {
            for channel in [&mut left, &mut right] {
                channel.recent = std::mem::take(&mut channel.here);
            }
            remaining = gap;
        }
    }
    hits
}
