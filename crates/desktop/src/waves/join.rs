//! Keep both waveforms legible during the ramp. Outside it each
//! waveform gets the full lane, as it does for an ordinary cut.

use rune::LineCap;

use super::{Color, Cut, El, OutOfRange, Piece, Quarters, Reading, Shape, Source, Studio, canvas};

const MARK: f32 = 7.0;

#[derive(Clone, Copy)]
pub(super) enum Band {
    Full,
    Outgoing { mark: bool },
    Incoming,
}

impl Band {
    pub(super) fn room(self, (top, height): (f32, f32)) -> (f32, f32) {
        let half = (height - 1.0) / 2.0;
        match self {
            Self::Full => (top, height),
            Self::Outgoing { .. } => (top, half),
            Self::Incoming => (top + half + 1.0, half),
        }
    }
}

impl Piece<'_> {
    /// At song scale a short join can be less than a pixel wide.
    pub(super) fn mark(&self, top: f32, color: Color) -> Option<El> {
        if !matches!(self.band, Band::Outgoing { mark: true }) {
            return None;
        }
        let cross = Shape::new().stroke_svg("M1 1 L6 6 M1 6 L6 1", 1.25, LineCap::Round, color);
        Some(
            canvas(cross)
                .absolute(self.x[0], top)
                .size(MARK, MARK)
                .a11y_hidden(),
        )
    }
}

pub(super) struct Pair<'a> {
    old: Option<Source<'a>>,
    new: Option<Source<'a>>,
    ramp: i64,
}

impl<'a> Pair<'a> {
    pub(super) fn at(
        studio: &'a Studio,
        cut: &'a Cut,
        reading: Option<&'a Reading>,
        base: Quarters,
    ) -> Result<Self, OutOfRange> {
        let file = |sound| studio.project().sound(project::Id::numbered(sound));
        let follow = |f: Option<&'a model::Follow>, view: Option<model::SoundWindow>, start| {
            let Some(f) = f else { return Ok(None) };
            let tempo = studio.tempo_map().ok_or(OutOfRange)?;
            f.playing(tempo, start, view.ok_or(OutOfRange)?.reverse)
                .map(Some)
        };
        let beat = follow(cut.follow.as_deref(), cut.window(), base)?;
        let applied = cut
            .window()
            .map(|w| beat.map_or(w, |beat| w.timed(beat.length)));
        let new = match reading {
            Some(Reading::Ready(sound)) => Some(
                Source::new(sound, applied)
                    .following(beat, studio.news())
                    .with(file(cut.sound)),
            ),
            _ => None,
        };
        let mut pair = Self {
            old: None,
            new,
            ramp: 0,
        };
        if let (Some(old), Some(window)) = (&cut.crossfade, applied)
            && window.fade_in > 0
            && let Some(Reading::Ready(sound)) = studio.reading_for(
                project::Id::numbered(old.sound),
                old.follow.is_some() || old.window.is_some_and(|w| w.original.is_some()),
            )
        {
            // The two absolute origins can have different tempos between
            // them. Crop changes neither their distance nor the ramp.
            let distance = studio.frames_between(base.minus(old.before)?, base)?;
            let ahead = old.from.checked_add(distance).ok_or(OutOfRange)?;
            let source = Source::outgoing(sound, old.window, ahead, window);
            let beat = follow(old.follow.as_deref(), old.window, base.minus(old.before)?)?;
            pair.old =
                source.map(|source| source.following(beat, studio.news()).with(file(old.sound)));
            pair.ramp = window.fade_in;
        }
        Ok(pair)
    }

    /// What is heard of either sound in these frames. Both are heard during the ramp.
    pub(super) fn heard(
        &self,
        [from, to]: [i64; 2],
    ) -> impl Iterator<Item = (Source<'a>, [i64; 2])> {
        let end = |source: Source<'_>| to.min(i64::try_from(source.len()).unwrap_or(i64::MAX));
        let new = self.new.map(|new| (new, [from, end(new)]));
        // The outgoing one is only as long as the ramp.
        let old = self.old.map(|old| (old, [from, end(old)]));
        old.into_iter().chain(new)
    }

    /// Divide a constant-speed stretch only where the overlap ends.
    #[expect(clippy::cast_precision_loss, reason = "a distance on screen")]
    pub(super) fn between(
        &self,
        (left, from): (f32, i64),
        (right, to): (f32, i64),
        first: bool,
    ) -> impl Iterator<Item = Piece<'a>> {
        let mut parts = [None, None, None];
        if let Some(old) = self.old
            && from < self.ramp
            && to > from
        {
            let width = (right - left) * (self.ramp - from) as f32 / (to - from) as f32;
            let end = if self.ramp >= to { right } else { left + width };
            let joined = |source, band| Piece {
                x: [left, end],
                frames: [from, to.min(self.ramp)],
                source,
                band,
            };
            let mark = first && width < MARK;
            parts[0] = Some(joined(old, Band::Outgoing { mark }));
            parts[1] = self.new.map(|new| joined(new.incoming(), Band::Incoming));
            if to > self.ramp {
                parts[2] = self.new.map(|source| Piece {
                    x: [end, right],
                    frames: [self.ramp, to],
                    source,
                    band: Band::Full,
                });
            }
        } else {
            parts[0] = self.new.map(|source| Piece {
                x: [left, right],
                frames: [from, to],
                source,
                band: Band::Full,
            });
        }
        parts.into_iter().flatten()
    }
}
