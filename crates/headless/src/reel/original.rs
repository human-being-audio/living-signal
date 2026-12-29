//! Prime the starts that can coincide with a second voice. Reads past
//! the prefix, or with no prefix, still use the same immutable reader.

use super::{FADE, Frame};
use model::SoundWindow;
use sound::{Patience, varispeed::Reading};

/// Even a reel holding thousands of cuts spends this much at most.
pub(super) const LIMIT: usize = 4;
/// Reserve a little more for short repeats without extending preparation.
const AHEAD: usize = 4 * FADE as usize;

struct Prefix {
    at: i64,
    ready: usize,
    frames: [Frame; AHEAD],
}

pub(super) struct Original {
    reader: Reading,
    prefix: Option<Box<Prefix>>,
}

impl Original {
    pub(super) fn prepare(mut reader: Reading, window: SoundWindow, room: &mut usize) -> Self {
        // Limit the extra setup work at unusual input rates as well. What isn't in
        // memory could be silent now, and must not stay so.
        let near = reader.file().whole().is_some()
            && window
                .original
                .is_some_and(|r| r.rate <= r.output.saturating_mul(4));
        let prefix = if near && *room != 0 {
            *room -= 1;
            let mut frames = [[0.0; 2]; AHEAD];
            let length = usize::try_from(window.end - window.first).unwrap_or(usize::MAX);
            let ready = length.min(FADE as usize);
            reader.render(window.first, &mut frames[..ready], Patience::None);
            Some(Box::new(Prefix {
                at: window.first,
                ready,
                frames,
            }))
        } else {
            None
        };
        Self { reader, prefix }
    }

    /// A transport loop can land partway through a selection. Save the
    /// next prefix from frames the caller was going to request anyway.
    pub(super) fn begin(&mut self, at: i64) {
        if let Some(prefix) = &mut self.prefix
            && at != prefix.at
        {
            prefix.at = at;
            prefix.ready = 0;
        }
    }

    pub(super) fn render(&mut self, at: i64, out: &mut [Frame], who: Patience) {
        if let Some(prefix) = &mut self.prefix
            && let Ok(index) = usize::try_from(at - prefix.at)
            && index <= prefix.ready
            && index < AHEAD
        {
            let n = (prefix.ready - index).min(out.len());
            let (cached, rest) = out.split_at_mut(n);
            cached.copy_from_slice(&prefix.frames[index..index + n]);
            if !rest.is_empty() {
                self.reader
                    .render(at + i64::try_from(n).expect("one prefix"), rest, who);
                let frontier = prefix.ready;
                let count = rest.len().min(AHEAD - frontier);
                prefix.frames[frontier..frontier + count].copy_from_slice(&rest[..count]);
                prefix.ready += count;
            }
        } else {
            self.reader.render(at, out, who);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::{OriginalFrames, Speed};
    use sound::Sound;

    #[test]
    fn a_seek_or_a_long_prefix_does_not_require_extra_preparation() {
        let file = Sound::new(96_000, (0_u16..512).map(|n| [f32::from(n), -0.0]).collect());
        let view = Sound::new(48_000, vec![[0.0; 2]; 256]).with_original(file);
        let window = SoundWindow {
            gain: model::ClipGain::UNITY,
            map_rate: None,
            original: Some(OriginalFrames {
                first: 7,
                end: 407,
                rate: 96_000,
                output: 48_000,
                speed: Speed::new(1, 2).unwrap(),
            }),
            first: 11,
            end: 361,
            reverse: false,
            fade_in: 0,
            fade_out: 0,
        };
        let mut room = LIMIT;
        for cached in [true, true, true, true, false] {
            let reading = project::speed_reader(&view, window).unwrap();
            let mut original = Original::prepare(reading, window, &mut room);
            let ready = |o: &Original| o.prefix.as_ref().map(|p| p.ready);
            assert_eq!(ready(&original), cached.then_some(64));
            // A detached request leaves the gap and prefix alone.
            let mut out = [[0.0; 2]; 31];
            original.render(103, &mut out, Patience::None);
            assert_eq!(ready(&original), cached.then_some(64));
            original.render(75, &mut out, Patience::None);
            assert_eq!(ready(&original), cached.then_some(95));
            original.begin(121);
            assert_eq!(ready(&original), cached.then_some(0));
            original.render(121, &mut out, Patience::None);
            assert_eq!(ready(&original), cached.then_some(31));
            original.render(129, &mut out, Patience::None);
            assert_eq!(ready(&original), cached.then_some(39));
            for (n, sample) in (136_u16..).zip(out) {
                assert_eq!(
                    sample.map(f32::to_bits),
                    [f32::from(n), -0.0].map(f32::to_bits)
                );
            }
        }
        assert_eq!(room, 0);
    }
}
