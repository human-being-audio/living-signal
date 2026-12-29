//! Near a hit use the same piece and filter as the player. At song
//! scale follow both edges of each column back to the original file.

use std::ops::Range;

use model::BeatReading;
use sound::{Patience, Sound, varispeed::Follower};
use timing::{Occurrence, Path, Route};

use super::{
    Lacks, Source,
    changed::{DETAIL, Levels, group},
};

/// Two uses of a file can have identical ages and different recording
/// beats. A change to an interior point or tempo also needs a new picture.
pub(in crate::waves) type Key = (u64, u64, i64, (i128, i128));

impl<'a> Source<'a> {
    pub(in crate::waves) fn following(
        mut self,
        beat: Option<BeatReading<'a>>,
        revision: u64,
    ) -> Self {
        if let Some(beat) = beat {
            self.window = self.window.map(|w| w.timed(beat.length));
            self.clock = Some((beat, revision));
        }
        self
    }

    pub(in crate::waves) fn clock_key(self) -> Option<Key> {
        let (beat, revision) = self.clock?;
        Some((revision, beat.follow.id, beat.first, beat.zero.ratio()))
    }
}

struct Detail {
    route: Route,
    reader: Follower,
    last: Option<Path>,
}

impl Detail {
    /// Cache the piece, never accumulate a fractional phase.
    fn position(&mut self, clock: BeatReading<'_>, age: i64) -> Option<(i128, i128)> {
        let at = Occurrence::new(clock.first.checked_add(age)?);
        if self.last.is_none_or(|p| at < p.first || at >= p.end) {
            self.last = clock
                .follow
                .map
                .path(&self.route, at, clock.zero, clock.reverse)
                .ok();
        }
        let piece = self.last?;
        let k = u32::try_from(at.get().checked_sub(piece.first.get())?).ok()?;
        Some(piece.motion?.at(k))
    }

    fn sample(
        &mut self,
        file: &Sound,
        lacks: &mut Lacks,
        clock: BeatReading<'_>,
        at: i64,
    ) -> Option<[f32; 2]> {
        let Some(pos) = self.position(clock, at) else {
            return Some([0.0; 2]);
        };
        let Some(needs) = self.reader.needs(pos) else {
            return Some([0.0; 2]);
        };
        if !lacks.has(file, needs.clone()) {
            return None;
        }
        let mut out = [[0.0; 2]];
        self.reader.render(&mut out, Patience::Glance, |_| pos);
        lacks.has(file, needs).then_some(out[0])
    }
}

pub(super) struct Peaks<'a> {
    file: &'a Sound,
    clock: BeatReading<'a>,
    cut: Range<usize>,
    detail: Option<Detail>,
}

fn interval(clock: BeatReading<'_>, ages: Range<i64>) -> Option<Range<usize>> {
    let frames = clock.frames(ages)?;
    Some(usize::try_from(frames.start).ok()?..usize::try_from(frames.end).ok()?)
}

impl<'a> Peaks<'a> {
    pub(super) fn new(source: Source<'a>, step: usize) -> Option<Self> {
        let (clock, _) = source.clock?;
        let file = source.sound.original(clock.follow.map.rate())?;
        let window = source.window?;
        let cut = interval(clock, window.first..window.end)?;
        let detail = (step <= DETAIL)
            .then(|| {
                let reader = Follower::new(file, clock.reverse).ok()?;
                Some(Detail {
                    route: Route::straight(clock.tempo.clone()),
                    reader,
                    last: None,
                })
            })
            .flatten();
        Some(Self {
            file,
            clock,
            cut,
            detail,
        })
    }

    pub(super) fn column(
        &mut self,
        source: Source<'_>,
        level: f32,
        lacks: &mut Lacks,
        columns: Range<usize>,
    ) -> Option<[f32; 2]> {
        let w = source.window?;
        let ahead = source.ahead();
        let gain = |age| {
            let env = w.gain_at(age);
            source.outgoing.map_or(env, |old| {
                env * (1.0 - model::SoundWindow::blend(age - ahead, old.fade_in))
            })
        };
        let mut levels = Levels {
            level,
            low: 0.0,
            high: 0.0,
        };
        let mut age = ahead.checked_add(i64::try_from(columns.start).ok()?)?;
        let end = ahead.checked_add(i64::try_from(columns.end).ok()?)?;
        while age < end {
            let first = w.first.checked_add(age)?;
            if let Some(detail) = &mut self.detail
                && let Some(pair) = detail.sample(self.file, lacks, self.clock, first)
            {
                levels.include(pair, gain(age));
                age += 1;
                continue;
            }
            let next = group(w, source.outgoing, age, end);
            let frames = interval(self.clock, first..w.first.checked_add(next)?)?;
            levels.exact(
                self.file,
                (frames, &self.cut),
                gain(age.midpoint(next - 1)),
                lacks,
            );
            age = next;
        }
        Some([levels.low, levels.high])
    }
}
