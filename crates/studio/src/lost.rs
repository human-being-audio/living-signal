//! Which part of a tape is heard where in a take, and what is missing there because it never
//! arrived.

use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};

use model::{Cut, Placement, Song};
use project::{Gap, LostSound, Project};
use tape::{Lost, Made, Tape};
use timing::{ProjectFrame, TempoMap};

/// Some frames of a tape. They count the frames of the run that it was recorded in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Part {
    pub(crate) from: i64,
    /// The first one after it.
    pub(crate) end: i64,
    /// First frame on the track. In a take summary this includes the track offset.
    pub(crate) at: i64,
}

impl Part {
    /// What is heard of a cut before the next one in its clip begins.
    pub(crate) fn of(
        take: &Song,
        placed: &Placement,
        cut: &Cut,
        next: Option<&Cut>,
    ) -> Option<Self> {
        let frame = |beat| Some(take.tempo().frame_at(beat).ok()?.get());
        let clip = placed.at.minus(placed.offset).ok()?;
        let at = clip.plus(cut.at).ok()?;
        // Where it would have begun to be played from its first frame.
        let sound = frame(at.minus(cut.offset).ok()?)?;
        let mut end = placed.end()?;
        if let Some(next) = next {
            end = end.min(clip.plus(next.at).ok()?);
        }
        if let Some(length) = cut.length {
            end = end.min(at.plus(length).ok()?);
        }
        let along = |frame: i64| cut.from.checked_add(frame.checked_sub(sound)?);
        let at = frame(at.max(placed.at))?;
        Some(Self {
            from: along(at)?,
            end: along(frame(end)?)?,
            at,
        })
    }
}

/// What a take, or one pass of it, has of the tapes.
#[derive(Clone, Debug)]
pub(crate) struct Heard {
    tempo: TempoMap,
    parts: Vec<(u64, Part)>,
}

/// Match offsets by track id, at the rate of the performance. A
/// recovered take can be on another output or have its tracks reordered.
pub(crate) fn offsets(base: &Project, rate: u32) -> HashMap<u64, i64> {
    // Projects validate these even at the highest supported rate.
    let offsets = base.nudges(rate).unwrap_or_default();
    base.tracks
        .iter()
        .zip(offsets)
        .filter(|(_, offset)| *offset != 0)
        .map(|(track, offset)| (track.id.get(), i64::from(offset)))
        .collect()
}

impl Heard {
    /// `None` if there is nothing.
    pub(crate) fn of(
        take: &Song,
        nudges: &HashMap<u64, i64>,
        is_tape: impl Fn(u64) -> bool,
    ) -> Option<Self> {
        // The clips mark their own file frames. Count holes together in
        // the song as heard, even when the tracks have different offsets.
        let placements = |track| {
            let offset = nudges.get(&take.track_id(track)).copied().unwrap_or(0);
            take.track(track).iter().map(move |placed| (placed, offset))
        };
        let mut parts = vec![];
        for (placed, offset) in (0..take.track_count()).flat_map(placements) {
            let cuts = take.clip(placed.clip).map_or(&[][..], |clip| clip.cuts());
            for (i, cut) in cuts
                .iter()
                .enumerate()
                .filter(|(_, cut)| is_tape(cut.sound))
            {
                if let Some(mut part) = Part::of(take, placed, cut, cuts.get(i + 1))
                    && let Some(at) = part.at.checked_add(offset)
                {
                    part.at = at;
                    parts.push((cut.sound, part));
                }
            }
        }
        parts.retain(|(_, part)| part.from < part.end);
        let tempo = take.tempo().clone();
        (!parts.is_empty()).then_some(Self { tempo, parts })
    }
}

/// What is missing in each of these. Every tape is only read once for that.
pub(crate) fn look(all: &[&Heard], tapes: &BTreeMap<u64, PathBuf>) -> Vec<Option<LostSound>> {
    let mut needs: BTreeMap<(u64, u32), (i64, i64)> = BTreeMap::new();
    for heard in all {
        for (tape, part) in &heard.parts {
            let need = needs.entry((*tape, heard.tempo.sample_rate()));
            let (from, end) = need.or_insert((part.from, part.end));
            (*from, *end) = ((*from).min(part.from), (*end).max(part.end));
        }
    }
    // One that can't be read says so when it is captured.
    let read = |((number, rate), part)| {
        let lost = Tape::open(tapes.get(&number)?)
            .ok()?
            .lost(part, rate)
            .ok()?;
        Some(((number, rate), lost))
    };
    let lost: HashMap<_, _> = needs.into_iter().filter_map(read).collect();
    all.iter().map(|heard| heard.lost(&lost)).collect()
}

impl Heard {
    /// Two tracks can have lost the same moment, and that is one place.
    fn lost(&self, tapes: &HashMap<(u64, u32), Lost>) -> Option<LostSound> {
        let rate = self.tempo.sample_rate();
        let (mut places, mut unknown) = (vec![], None::<i64>);
        for (number, part) in &self.parts {
            let Some(lost) = tapes.get(&(*number, rate)) else {
                continue;
            };
            let before = lost.gaps.partition_point(|gap| gap.end() <= part.from);
            for gap in lost.gaps[before..]
                .iter()
                .take_while(|gap| gap.first < part.end)
            {
                let (from, end) = (gap.first.max(part.from), gap.end().min(part.end));
                let at = part.at + (from - part.from);
                places.push((at, at + (end - from)));
            }
            let known = lost.gaps.last().map_or(part.from, tape::Gap::end);
            if lost.may_have_more && known < part.end {
                let at = part.at + (known.max(part.from) - part.from);
                unknown = Some(unknown.map_or(at, |before| before.min(at)));
            }
        }
        places.sort_unstable();
        places.dedup_by(|(from, end), (_, before)| {
            let is_one = *from <= *before;
            if is_one {
                *before = (*before).max(*end);
            }
            is_one
        });
        let first = places.first().map(|(first, _)| *first).or(unknown)?;
        let frames: u64 = places.iter().map(|(from, end)| end.abs_diff(*from)).sum();
        let microseconds = u128::from(frames) * 1_000_000 / u128::from(rate);
        Some(LostSound {
            places: places.len() as u64,
            microseconds: u64::try_from(microseconds).unwrap_or(u64::MAX),
            at: self.tempo.quarters_at(ProjectFrame::new(first)),
            is_all: unknown.is_none(),
        })
    }
}

/// Where a file that was made of a tape is silent because nothing arrived.
pub(crate) fn in_file(tape: &Tape, made: &Made, rate: u32) -> Vec<Gap> {
    let end = made.first.saturating_add_unsigned(made.frames);
    let Ok(lost) = tape.lost_in(made, rate) else {
        return vec![];
    };
    let place = |frame: i64| frame.clamp(made.first, end).abs_diff(made.first);
    let parts = lost
        .gaps
        .iter()
        .map(|gap| (place(gap.first), place(gap.end())));
    let parts = parts.filter(|(from, end)| from < end);
    let mut gaps: Vec<_> = parts
        .map(|(from, end)| Gap::new(from, Some(end - from)))
        .collect();
    let known = lost.gaps.last().map_or(0, |gap| place(gap.end()));
    if lost.may_have_more && known < made.frames {
        gaps.push(Gap::new(known, None));
    }
    gaps
}
