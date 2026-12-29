//! One column of a reading with a changed speed. Near a sample use
//! the player itself. Farther out show the original peaks that belong
//! to these times. Neither view may include a neighbouring cut.

use std::ops::Range;

use super::{Lacks, Outgoing, ROWS, Source};
use model::{OriginalFrames, SoundWindow};
use sound::{Patience, STEP, Sound, varispeed::Reading};

pub(super) const DETAIL: usize = 8;

pub(super) struct Levels {
    pub(super) level: f32,
    pub(super) low: f32,
    pub(super) high: f32,
}

impl Levels {
    pub(super) fn include(&mut self, [left, right]: [f32; 2], gain: f32) {
        self.low = self.low.min(left.min(right) * self.level * gain);
        self.high = self.high.max(left.max(right) * self.level * gain);
    }

    /// Only the complete middle may use rounded overview blocks. Most of a long file is on
    /// the disk, though. So far out a column has the blocks that begin in it, and only the
    /// first and the last one of a cut look closer.
    pub(super) fn exact(
        &mut self,
        file: &Sound,
        (frames, cut): (Range<usize>, &Range<usize>),
        gain: f32,
        lacks: &mut Lacks,
    ) {
        let Range { mut start, mut end } = frames;
        if file.whole().is_none() && end - start >= STEP {
            if start != cut.start {
                start = start.next_multiple_of(STEP);
            }
            end = end.next_multiple_of(STEP).min(cut.end);
        }
        let first = start.next_multiple_of(STEP).min(end);
        let last = (end / STEP * STEP).max(first);
        for (a, b) in [(start, first), (first, last), (last, end)] {
            if a < b {
                self.include(lacks.peak(file, a, b), gain);
            }
        }
    }
}

pub(super) fn peak(
    source: Source<'_>,
    window: SoundWindow,
    level: f32,
    reader: Option<&mut Reading>,
    lacks: &mut Lacks,
    columns: Range<usize>,
) -> Option<[f32; 2]> {
    let Source {
        sound, outgoing, ..
    } = source;
    let original = window.original?;
    let ahead = i64::try_from(outgoing.map_or(0, |old| old.ahead)).ok()?;
    let gain = |age| {
        let env = window.gain_at(age);
        outgoing.map_or(env, |old| {
            env * (1.0 - SoundWindow::blend(age - ahead, old.fade_in))
        })
    };
    let mut levels = Levels {
        level,
        low: 0.0,
        high: 0.0,
    };
    let mut age = ahead.checked_add(i64::try_from(columns.start).ok()?)?;
    let end = ahead.checked_add(i64::try_from(columns.end).ok()?)?;
    let first = window.frame_at(age)?;
    let mut has = |reader: &&mut Reading| {
        let needs = reader.needs(first..first + (end - age));
        lacks.has(reader.file(), needs)
    };
    if let Some(reader) = reader.filter(&mut has) {
        let mut block = [[0.0; 2]; DETAIL];
        let block = block.get_mut(..columns.len())?;
        reader.render(first, block, Patience::Glance);
        // Something that is heard can have taken their place just now.
        has(&reader);
        for (&frame, at) in block.iter().zip(age..end) {
            levels.include(frame, gain(at));
        }
    } else {
        let file = sound.original(original.rate)?;
        let cut = interval(original, window, 0, window.end - window.first)?;
        while age < end {
            let next = group(window, outgoing, age, end);
            let range = interval(original, window, age, next)?;
            let middle = age.midpoint(next - 1);
            levels.exact(file, (range, &cut), gain(middle), lacks);
            age = next;
        }
    }
    Some([levels.low, levels.high])
}

fn interval(original: OriginalFrames, w: SoundWindow, age: i64, end: i64) -> Option<Range<usize>> {
    let ages = w.first.checked_add(age)?..w.first.checked_add(end)?;
    let frames = original.samples_at(ages, w.reverse)?;
    if frames.is_empty() {
        // Even a column between two original samples has a height.
        let at = usize::try_from(original.whole_at(w.first + age, w.reverse)?).ok()?;
        return Some(at..at.checked_add(1)?);
    }
    Some(usize::try_from(frames.start).ok()?..usize::try_from(frames.end).ok()?)
}

/// Stop at the start or end of each ramp. Bound the gain change
/// inside a group to one row, including the second gain at a join.
pub(super) fn group(w: SoundWindow, old: Option<Outgoing>, age: i64, mut end: i64) -> i64 {
    let rows = i64::try_from(ROWS).unwrap_or(64);
    let limit = if old.is_some() { 2 * rows } else { rows };
    let stride = |n: i64| age.saturating_add(1 + n.saturating_sub(1).max(0) / limit);
    let fall = w.end - w.first - w.fade_out;
    if age < w.fade_in {
        end = end.min(w.fade_in).min(stride(w.fade_in));
    } else if age < fall {
        end = end.min(fall);
    } else {
        end = end.min(stride(w.fade_out));
    }
    if let Some(old) = old {
        end = end.min(stride(old.fade_in));
    }
    end
}
