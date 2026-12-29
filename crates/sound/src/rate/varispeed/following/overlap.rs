//! Both grains of a stretch need all their taps. A missing page in
//! one silences the frame in both. A change of period can jump by
//! thousands of frames, so read the two small spans separately.

use super::{Body, Follower, Frame, PART, Patience, Position, ROOM};

/// The two physical positions, signed step in 2⁻⁵⁹ and share of
/// the second grain. A missing position is silence.
type Pair = (i128, i128, i128, f64);

#[derive(Clone, Copy)]
struct Heads {
    left: Position,
    right: Option<Position>,
    mix: f64,
}

impl Heads {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "round the double precision overlap once to a sample"
    )]
    fn sample(self, left: Frame, right: Option<Frame>) -> Frame {
        if self.right.is_none() {
            return left;
        }
        let Some(right) = right else { return [0.0; 2] };
        std::array::from_fn(|i| {
            if left[i].to_bits() == right[i].to_bits() {
                return left[i];
            }
            let x = f64::from(left[i]);
            (x + (f64::from(right[i]) - x) * self.mix) as f32
        })
    }
}

impl Follower {
    fn heads(&self, (a, b, step, mix): Pair) -> Option<Heads> {
        let left = self.position((if mix >= 1.0 { b } else { a }, step))?;
        let right = if mix > 0.0 && mix < 1.0 {
            Some(self.position((b, step))?)
        } else {
            None
        };
        Some(Heads { left, right, mix })
    }

    /// Two natural readings following a beat, with the choices
    /// supplied by the shared clock. See [`Self::render`] for units.
    pub fn overlap(&self, out: &mut [Frame], who: Patience, at: impl Fn(usize) -> Option<Pair>) {
        let heads = |i| self.heads(at(i)?);
        if let Some(pcm) = self.file.whole() {
            let sample = |p: Position| p.sample(pcm, 0, self.reverse);
            for (i, dst) in out.iter_mut().enumerate() {
                *dst = heads(i).map_or([0.0; 2], |p| p.sample(sample(p.left), p.right.map(sample)));
            }
            return;
        }
        for (first, chunk) in (0..).step_by(PART).zip(out.chunks_mut(PART)) {
            let mut pairs = [None; PART];
            for (i, at) in pairs.iter_mut().take(chunk.len()).enumerate() {
                *at = heads(first + i);
            }
            let mut left = [None; PART];
            let mut right = [None; PART];
            self.side(&pairs, &mut left, who, |p| Some(p.left));
            self.side(&pairs, &mut right, who, |p| p.right);
            for (i, dst) in chunk.iter_mut().enumerate() {
                *dst = match (pairs[i], left[i]) {
                    (Some(p), Some(a)) => p.sample(a, right[i]),
                    _ => [0.0; 2],
                };
            }
        }
    }

    fn side(
        &self,
        points: &[Option<Heads>],
        out: &mut [Option<Frame>],
        who: Patience,
        side: impl Fn(Heads) -> Option<Position>,
    ) {
        let Body::Long(file) = &self.file.0 else {
            return;
        };
        let length = self.file.length();
        let mut pcm = [[0.0; 2]; ROOM];
        let mut start = 0;
        while start < points.len() {
            let mut end = start;
            let (mut lo, mut hi) = (length, 0);
            for point in &points[start..] {
                if let Some(p) = point.and_then(&side) {
                    let needs = p.needs(length);
                    let first = lo.min(needs.start);
                    let last = hi.max(needs.end);
                    if last - first > ROOM {
                        break;
                    }
                    (lo, hi) = (first, last);
                }
                end += 1;
            }
            // A single filter is narrower than ROOM.
            if lo >= hi {
                return;
            }
            let frames = self.swap(lo..hi);
            self.file.want(
                if self.reverse {
                    frames.end - 1
                } else {
                    frames.start
                },
                self.reverse,
            );
            let block = &mut pcm[..frames.len()];
            let gap = file
                .read_checked(frames.start, block, who)
                .map(|r| self.swap(r));
            for i in start..end {
                let Some(p) = points[i].and_then(&side) else {
                    continue;
                };
                if let Some(missing) = &gap {
                    let needed = p.needs(length);
                    if needed.start < missing.end && missing.start < needed.end {
                        continue;
                    }
                }
                out[i] = Some(p.sample(block, lo, self.reverse));
            }
            start = end;
        }
    }
}
