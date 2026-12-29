//! Follow two clocks while they run. Position and delay count input frames.

use std::sync::Arc;

use crate::{Live, Shape, live::Stamp};
use sound::Frame;

mod filter;
pub(crate) use filter::Filter;

/// The host asks for up to 1024 at once. Leave room for larger callbacks.
const MAX: u32 = 4096;
const FADE: u16 = 64;

/// One track listening to one pair of channels or one channel on both sides.
pub struct Reader {
    live: Live,
    sides: [usize; 2],
    input: f64,
    output: f64,
    filter: Arc<Filter>,
    samples: Box<[Frame]>,
    clock: Option<Clock>,
    seen: u64,
    waited: f64,
    reserved: f64,
    delay: Option<f64>,
    block: Block,
    left: u16,
    from: [Frame; FADE as usize],
    last: Frame,
}

impl std::fmt::Debug for Reader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reader")
            .field("input", &self.live)
            .field("output", &self.output)
            .field("delay", &self.delay)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Default)]
struct Block {
    start: f64,
    step: f64,
    whole: bool,
    at: u32,
    count: u32,
}

#[derive(Debug)]
struct Clock {
    /// Where to pick up next time. Where a clock keeping perfect time would be then.
    position: f64,
    expected: f64,
    delay: f64,
    least: f64,
    most: f64,
    seconds: f64,
    goal: Option<f64>,
    whole: bool,
    mean: f64,
    speed: f64,
}

impl Clock {
    fn start(now: f64, need: f64, reserved: f64, whole: bool) -> Self {
        let delay = need.max(reserved);
        Self {
            position: (now - delay).round(),
            expected: now,
            delay,
            least: need,
            most: need,
            seconds: 0.0,
            goal: None,
            whole,
            mean: 0.0,
            speed: 0.0,
        }
    }

    /// The error sets both how fast we go for this buffer, and how fast we
    /// think the clocks run relative to each other. A second-order loop with
    /// critical damping at about 0.1 Hz. The pitch can move by at most 0.1%.
    fn follow(&mut self, now: f64, input: f64, time: f64) -> f64 {
        const OMEGA: f64 = 0.7;
        const LIMIT: f64 = 0.001;
        let error = now - self.delay - self.position;
        self.mean += (error - self.mean) * (time * 25.0).min(1.0);
        if self.whole {
            if self.mean.abs() <= 1.0 {
                return 1.0;
            }
            // We have already seen one frame of drift. Start with that
            // estimate of speed so we don't run short while settling.
            self.speed = (self.mean / (self.seconds * input)).clamp(-LIMIT, LIMIT);
            self.whole = false;
        }
        let seconds = error / input;
        self.speed = (self.speed + OMEGA * OMEGA * seconds * time).clamp(-LIMIT, LIMIT);
        1.0 + (self.speed + 2.0 * OMEGA * seconds).clamp(-LIMIT, LIMIT)
    }

    /// Watch the callbacks move past one another for 150 ms. If the clocks
    /// drift, keep at least a buffer behind the most recent input. Once that
    /// room starts to run out, stretch the delay within the same pitch limit.
    fn learn(&mut self, need: f64, count: f64, span: f64, reach: f64) -> bool {
        self.least = self.least.min(need);
        self.most = self.most.max(need);
        let drifting = self.most - self.least > 1.5;
        if self.goal.is_none() && !self.whole && self.seconds >= 0.15 && drifting {
            // The input can miss one output callback entirely. Never
            // spend more than a sixteenth of that room on the filter.
            // With quick changes keep all of it.
            let spent = if self.most - self.least > reach {
                0.0
            } else {
                (count / 16.0).min(reach)
            };
            let reserve = (self.least + count - spent).floor().max(self.most);
            self.goal = Some(reserve);
            if self.seconds <= 0.2 && reserve > self.delay + 1.5 {
                self.delay = reserve;
                return true;
            }
        }
        if let Some(goal) = self.goal {
            let missing = goal.max(need + 8.0) - self.delay;
            self.delay += missing.clamp(0.0, span * 0.001);
        }
        false
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "frame numbers and differences of nearby times fit exactly for days"
)]
fn number(n: u64) -> f64 {
    n as f64
}

impl Reader {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "space is bounded by the maximum callback and a ratio of 64"
    )]
    pub(crate) fn new(live: Live, shape: Shape, first: u16, stereo: bool, rate: u32) -> Self {
        let first = usize::from(first);
        let input = f64::from(shape.rate.max(1));
        let output = f64::from(rate.max(1));
        let filter = live.filter(rate.max(1));
        let length = (f64::from(MAX + 8) * (input / output).min(64.0)).ceil() as usize;
        let samples = vec![[0.0; 2]; length + 2 * filter.reach + 4].into_boxed_slice();
        Self {
            live,
            sides: [first, first + usize::from(stereo)],
            input,
            output,
            filter,
            samples,
            clock: None,
            seen: 0,
            waited: 0.0,
            reserved: 0.0,
            delay: None,
            block: Block::default(),
            left: 0,
            from: [[0.0; 2]; FADE as usize],
            last: [0.0; 2],
        }
    }

    /// Milliseconds from arrival to output before any devices.
    #[must_use]
    pub const fn delay(&self) -> Option<f64> {
        self.delay
    }

    /// Start at the current moment again next time. Fade from where we left off.
    pub fn reset(&mut self) {
        self.seen = 0;
        self.quiet();
    }

    fn quiet(&mut self) {
        if self.delay.take().is_some() {
            self.fade();
        }
        self.clock = None;
        self.block = Block::default();
    }

    fn fade(&mut self) {
        self.from.fill(self.last);
        self.left = FADE;
    }

    /// Play on from the old place as far as the input allows. If the input
    /// itself broke off, there is only the last frame to fade from.
    fn crossfade(&mut self, previous: Option<f64>, stamp: Stamp) {
        let fading = self.left > 0;
        self.fade();
        let Some(start) = previous.filter(|_| !fading) else {
            return;
        };
        let (step, whole) = (self.block.step, self.block.whole);
        let wing = if whole {
            0.0
        } else {
            number(self.filter.reach as u64)
        };
        let end = number(stamp.end) - wing;
        let count = (0..u32::from(FADE))
            .find(|&i| start + f64::from(i) * step >= end)
            .unwrap_or(u32::from(FADE));
        if count > 0 && self.copy(stamp, start, step, count, whole) {
            for at in 0..count {
                self.from[at as usize] = self.frame(at);
            }
            let last = self.from[count as usize - 1];
            self.from[count as usize..].fill(last);
        }
    }

    /// The first frame of this stretch will be heard at `heard`, in the same
    /// nanoseconds as [`crate::Ear::hear`]. A missed input fades to silence.
    pub fn begin(&mut self, heard: u64, frames: usize) {
        let stamp = self.live.latest().unwrap_or_default();
        let count = u32::try_from(frames).unwrap_or(u32::MAX);
        if stamp.end == 0
            || matches!(heard, 0 | u64::MAX)
            || stamp.nanos == u64::MAX
            || stamp.nanos.abs_diff(heard) > 1_000_000_000
            || !(1..=MAX).contains(&count)
            || self.input > 64.0 * self.output
            || !self.prepare(heard, count, stamp)
        {
            self.quiet();
        }
        self.seen = stamp.end;
    }

    fn prepare(&mut self, heard: u64, count: u32, stamp: Stamp) -> bool {
        let time = f64::from(count) / self.output;
        let span = f64::from(count) * self.input / self.output;
        let end = number(stamp.end);
        let age = (number(heard.saturating_sub(stamp.nanos))
            - number(stamp.nanos.saturating_sub(heard)))
            * self.input
            / 1e9;
        let now = end + age;
        let reach = number(self.filter.reach as u64);
        let latest = end - span.ceil() - reach;
        let need = now - latest + 8.0;
        let previous = self.clock.as_ref().map(|clock| clock.position);
        let mut jump = self
            .clock
            .as_ref()
            .is_none_or(|c| (c.expected - now).abs() > 3.0 + span * 0.001);
        if jump {
            self.clock = Some(Clock::start(
                now,
                need,
                self.reserved,
                self.input.to_bits() == self.output.to_bits(),
            ));
        }
        let Some(clock) = &mut self.clock else {
            return false;
        };
        let speed = clock.follow(now, self.input, time);
        let before = clock.delay;
        if clock.learn(need, number(stamp.count), span, reach) || clock.position > latest - 1.0 {
            clock.delay = clock.delay.max(need);
            clock.position = (now - clock.delay).floor();
            jump = true;
        }
        // A slower input sometimes has nothing new on this callback.
        // Once a full input buffer is overdue, never play it a second time.
        self.waited = if self.seen == stamp.end {
            self.waited + span
        } else {
            0.0
        };
        if jump && self.waited >= number(stamp.count) {
            return false;
        }
        // Allow the extra room in this very block. Otherwise the loop
        // mistakes a change of delay for a change of clock speed.
        let stretch = if jump {
            0.0
        } else {
            (clock.delay - before) / span
        };
        let step = self.input / self.output * (speed - stretch).clamp(0.999, 1.001);
        let start = clock.position;
        let reserved = clock.delay;
        let whole = clock.whole;
        clock.position += step * f64::from(count);
        clock.expected = now + span;
        clock.seconds += time;
        if jump {
            self.crossfade(previous, stamp);
        }
        if !self.copy(stamp, start, step, count, whole) {
            return false;
        }
        self.reserved = reserved;
        self.delay = Some((now - start) * 1000.0 / self.input);
        true
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the copied span must lie within one turn of the ring"
    )]
    fn copy(&mut self, stamp: Stamp, start: f64, step: f64, count: u32, whole: bool) -> bool {
        let wing = if whole { 0 } else { self.filter.reach as u64 };
        if start < number(stamp.first + wing) {
            return false;
        }
        let first = start as u64 - wing;
        let offset = start - number(first);
        let last = first + (offset + step * f64::from(count - 1)) as u64 + wing;
        if last >= stamp.end {
            return false;
        }
        let Some(samples) = self.samples.get_mut(..(last - first + 1) as usize) else {
            return false;
        };
        self.block = Block {
            start: offset,
            step,
            whole,
            at: 0,
            count,
        };
        self.live.read(first, self.sides, samples)
    }

    fn frame(&self, at: u32) -> Frame {
        if self.block.whole {
            self.samples[at as usize]
        } else {
            self.filter.at(
                &self.samples,
                self.block.start + f64::from(at) * self.block.step,
            )
        }
    }

    /// Read the next frame of the stretch begun by [`Self::begin`].
    pub fn next_frame(&mut self) -> Frame {
        let block = &mut self.block;
        let mut next = if block.at < block.count {
            let at = block.at;
            block.at += 1;
            self.frame(at)
        } else {
            [0.0; 2]
        };
        if self.left > 0 {
            let previous = self.from[usize::from(FADE - self.left)];
            self.left -= 1;
            let before = f32::from(self.left) / f32::from(FADE);
            for (to, from) in next.iter_mut().zip(previous) {
                *to = *to * (1.0 - before) + from * before;
            }
        }
        self.last = next;
        next
    }
}
