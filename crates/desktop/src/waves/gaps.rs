//! Where a recording is silent because nothing arrived. A broken line goes around that
//! silence, as it does around anything that isn't there.

use std::ops::Range;

use project::{Clip, Gap, Placement};
use rune::{LineCap, Shape, canvas};
use studio::Studio;

use super::{Color, El, Extent, OutOfRange, Pair, Piece, Source, Turn};
use crate::shape;

/// A shorter gap still gets so many points: a line in the middle of nothing. Then it can be
/// seen in the loudest wave, and marks don't run into each other.
const LEAST: f32 = 5.0;

/// A gap on screen, in points of its piece.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Mark {
    pub(super) x: [f32; 2],
    /// Whether it begins and ends there. Otherwise it goes on past the end of the piece.
    /// `None` if there is no room to go around it, so that it is only a line.
    pub(super) edges: Option<[bool; 2]>,
}

impl<'a> Source<'a> {
    /// The gaps in some of the frames that are shown of it, and which frames they have.
    fn gaps(self, shown: Range<i64>) -> impl Iterator<Item = (Range<i64>, &'a Gap)> {
        let ahead = self.ahead();
        let heard = shown.start.saturating_add(ahead)..shown.end.saturating_add(ahead);
        let rate = self.sound.rate();
        let all = self.file.into_iter();
        let all = all.flat_map(move |file| {
            file.gaps_at(
                self.window,
                rate,
                heard.clone(),
                self.clock.map(|(beat, _)| beat),
            )
        });
        all.map(move |(ages, gap)| (ages.start - ahead..ages.end - ahead, gap))
    }
}

impl Piece<'_> {
    /// None of them covers another, so there is never more than one for every
    /// [`LEAST`] points, however many were lost.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "a place on screen"
    )]
    pub(super) fn marks(&self) -> Vec<Mark> {
        let Some(Extent { width, speed, end }) = self.extent() else {
            return vec![];
        };
        let from = self.frames[0];
        let place = |frame: i64| ((frame - from) as f32 / speed).clamp(0.0, width);
        let (mut marks, mut heard) = (Vec::<Mark>::new(), from);
        // Nobody knows where one without a length is, so there is nothing to go around.
        let is_known = |(_, gap): &(_, &Gap)| gap.frames.is_some();
        while let Some((gap, _)) = self.source.gaps(heard..end).find(is_known) {
            let mut x = [gap.start, gap.end].map(place);
            let is_narrow = ((gap.end - gap.start) as f32) < LEAST * speed;
            let edges = if is_narrow {
                let middle = f32::midpoint(x[0], x[1]) - LEAST / 2.0;
                let left = marks.last().map_or(middle, |last| middle.max(last.x[1]));
                x = [left, left + LEAST];
                None
            } else {
                let mut edges = [gap.start >= from, gap.end <= end];
                // A narrow one can reach into it. Then both are one.
                if let Some(last) = marks.pop_if(|last| last.x[1] > x[0]) {
                    (x[0], edges[0]) = (last.x[0].min(x[0]), true);
                }
                Some(edges)
            };
            marks.push(Mark { x, edges });
            // One that is over so soon after it could hardly be told from it.
            let shown = ((x[1] + LEAST / 2.0) * speed).ceil() as i64;
            heard = gap.end.max(from.saturating_add(shown));
        }
        marks
    }

    /// All of them in one drawing, over the pictures. The wave is not seen through a short one.
    pub(super) fn gaps(&self, height: f32, ground: Color, color: Color) -> Option<El> {
        let marks = self.marks();
        if marks.is_empty() {
            return None;
        }
        let (mut clear, mut broken) = (String::new(), String::new());
        let (top, bottom) = (0.5, height - 0.5);
        for Mark { x, edges } in marks {
            let [left, right] = x;
            shape::area(&mut clear, [left, right], [0.0, height]);
            let Some(edges) = edges else {
                let middle = f32::midpoint(left, right);
                shape::dashes(&mut broken, (middle, 0.0), (middle, height));
                continue;
            };
            shape::dashes(&mut broken, (left, top), (right, top));
            shape::dashes(&mut broken, (right, bottom), (left, bottom));
            if edges[0] {
                shape::dashes(&mut broken, (left + 0.5, height), (left + 0.5, 0.0));
            }
            if edges[1] {
                shape::dashes(&mut broken, (right - 0.5, 0.0), (right - 0.5, height));
            }
        }
        let shape = Shape::new().fill_svg(&clear, ground);
        let shape = shape.stroke_svg(&broken, 1.0, LineCap::Butt, color);
        let width = self.x[1] - self.x[0];
        let marks = canvas(shape).absolute(0.0, 0.0).size(width, height);
        Some(marks.a11y_hidden())
    }
}

/// How much of what a clip plays where it is placed never arrived. A clip that goes round
/// says it for one turn. `None` if it has everything.
pub(crate) fn lost(studio: &Studio, clip: &Clip, placed: &Placement) -> Option<String> {
    let project = studio.project();
    let is_torn = |id| {
        let file = project.sound(id);
        file.is_some_and(|file| !file.lost.is_empty())
    };
    let mut files = clip.sounds.iter().flat_map(project::Cut::file_speeds);
    if !files.any(|(id, _)| is_torn(id)) {
        return None;
    }
    let (mut holes, rate, is_all) = lost_places(studio, clip, placed).ok()?;
    // Both sides of a crossfade can have lost the same moment.
    holes.sort_unstable();
    let (mut frames, mut until) = (0, i64::MIN);
    for [from, end] in holes {
        frames += end.abs_diff(from.max(until).min(end));
        until = until.max(end);
    }
    (frames > 0 || !is_all).then(|| studio::lost(frames, rate, is_all))
}

/// Where that is, in frames of the song from the beginning of the placement on, and their
/// rate. `false` if there can be more of them.
fn lost_places(
    studio: &Studio,
    clip: &Clip,
    placed: &Placement,
) -> Result<(Vec<[i64; 2]>, u32, bool), OutOfRange> {
    let (mut holes, mut rate, mut is_all) = (vec![], 1, true);
    let mut sounds = studio.sounds_in(clip);
    sounds.sort_by_key(|(cut, _)| cut.at);
    let end = placed.at.plus(placed.length.min(clip.length))?;
    let mut origin = placed.at.minus(placed.offset)?;
    while origin < end {
        let over = origin.plus(clip.length)?;
        for (index, (cut, reading)) in sounds.iter().enumerate() {
            if cut.at >= clip.length {
                break;
            }
            let next = sounds.get(index + 1).map(|(next, _)| next);
            let turn = Turn::of(cut, next, [origin, over], [placed.at, end])?;
            let Some(Turn { base, from, ends }) = turn else {
                continue;
            };
            let along = |at| {
                let along = studio.frames_between(base, at)?;
                Ok::<_, OutOfRange>(cut.from.saturating_add(along))
            };
            let heard = [along(from)?, along(ends)?];
            // From its frames to those of the placement.
            let moved = studio.frames_between(placed.at, from)? - heard[0];
            for (source, [from, to]) in Pair::at(studio, cut, *reading, base)?.heard(heard) {
                for (gap, about) in source.gaps(from..to) {
                    rate = source.sound.rate();
                    is_all &= about.frames.is_some();
                    if about.frames.is_some() {
                        holes.push([gap.start.max(from), gap.end.min(to)].map(|at| at + moved));
                    }
                }
            }
        }
        origin = over;
    }
    Ok((holes, rate, is_all))
}
