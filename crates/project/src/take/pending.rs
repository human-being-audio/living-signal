//! Merge a performance with edits made since it was played. A whole
//! occurrence belongs to one edit. A jump includes every point on its beat.

use std::collections::HashMap;

use model::Song;
use timing::Quarters;

use crate::{Control, Id, Placement, Project, Step};

pub(super) const CONFLICT: &str =
    "Capture would replace a later edit. Undo the overlapping edit and try Capture again.";

trait Entry: Clone + PartialEq {
    fn time(&self) -> Quarters;
    fn end(&self) -> Quarters;
    fn apart(end: Quarters, next: Quarters) -> bool;
}

impl Entry for Placement {
    fn time(&self) -> Quarters {
        self.at
    }
    fn end(&self) -> Quarters {
        self.at
            .plus(self.length)
            .expect("an accepted placement has an end")
    }
    fn apart(end: Quarters, next: Quarters) -> bool {
        end <= next
    }
}

impl Entry for Step {
    fn time(&self) -> Quarters {
        self.at
    }
    fn end(&self) -> Quarters {
        self.at
    }
    fn apart(end: Quarters, next: Quarters) -> bool {
        end < next
    }
}

fn changed<T: Entry>(was: &[T], now: &[T]) -> Option<(Quarters, Quarters)> {
    let first = was.iter().zip(now).take_while(|(a, b)| a == b).count();
    let (a, b) = (&was[first..], &now[first..]);
    let back = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (a, b) = (&a[..a.len() - back], &b[..b.len() - back]);
    let start = a
        .first()
        .into_iter()
        .chain(b.first())
        .map(Entry::time)
        .min()?;
    let end = a.last().into_iter().chain(b.last()).map(Entry::end).max()?;
    Some((start, end))
}

/// Only recovery may keep both alternatives. Capture itself must
/// refuse a conflict before changing the song.
pub(super) struct Versions<T> {
    pub written: Vec<T>,
    pub undo: Option<Vec<T>>,
}

fn one<T>(written: Vec<T>) -> Versions<T> {
    Versions {
        written,
        undo: None,
    }
}

fn merge<T: Entry>(was: &[T], mut current: Vec<T>, take: Vec<T>, unrolled: bool) -> Versions<T> {
    if was == current {
        return one(take);
    }
    let Some((start, end)) = changed(was, &take) else {
        return one(current);
    };
    if current == take {
        return one(current);
    }
    // Unrolling replaces the entire timeline, including its empty parts.
    if unrolled {
        return Versions {
            written: take,
            undo: Some(was.to_vec()),
        };
    }
    let range = |line: &[T]| {
        let left = line.partition_point(|point| T::apart(point.end(), start));
        let right = line.partition_point(|point| !T::apart(end, point.time()));
        left..right
    };
    let to = range(&current);
    let value = &take[range(&take)];
    if &current[to.clone()] == value {
        return one(current);
    }
    let original = &was[range(was)];
    let undo = if &current[to.clone()] == original {
        None
    } else {
        // A later placement can span the boundary of the take. Only
        // substitute whole occurrences. The current song keeps that edit.
        if current[to.clone()]
            .first()
            .is_some_and(|p| p.time() < start)
            || current[to.clone()].last().is_some_and(|p| p.end() > end)
        {
            return Versions {
                written: take,
                undo: Some(was.to_vec()),
            };
        }
        let mut earlier = current.clone();
        earlier.splice(to.clone(), original.iter().cloned());
        Some(earlier)
    };
    current.splice(to, value.iter().cloned());
    Versions {
        written: current,
        undo,
    }
}

fn placed(p: model::Placement, clip: u32) -> Placement {
    Placement {
        clip,
        at: p.at,
        offset: p.offset,
        length: p.length,
        id: Id::NOBODY,
        continues: false,
        rolls: crate::Rolls::kept(p.rolls),
    }
}

pub(super) fn prepare(
    project: &Project,
    p: model::Placement,
    clip: u32,
) -> Result<Placement, &'static str> {
    let mut new = placed(p, clip);
    if let Some(source) = project.clips.get(clip as usize) {
        new.offset = model::Clip::wrap(p.offset, source.length)
            .map_err(|_| "the start of a captured clip is too precise to store")?;
    }
    Ok(new)
}

pub(super) fn track(
    project: &Project,
    original: Option<&[model::Placement]>,
    current: &[Placement],
    after: Vec<Placement>,
    take: &Song,
    places: &HashMap<u64, u32>,
) -> Result<Versions<Placement>, &'static str> {
    let Some(original) = original else {
        return Ok(one(after));
    };
    let earlier = |p: &model::Placement| {
        let id = take
            .clip(p.clip)
            .and_then(model::Clip::origin)
            .ok_or(CONFLICT)?;
        // Undo can remove a clip that only existed in the intervening
        // Capture. It cannot supply a placement in the earlier song.
        places
            .get(&id)
            .map(|&clip| prepare(project, *p, clip))
            .transpose()
    };
    let was = original.iter().filter_map(|p| earlier(p).transpose());
    let was: Vec<_> = was.collect::<Result<_, _>>()?;
    let current = project.arrangement(&Placement::in_time(current));
    if current
        .iter()
        .any(|p| p.end().is_none() || p.length <= Quarters::ZERO)
        || current
            .windows(2)
            .any(|pair| pair[0].end() > Some(pair[1].at))
    {
        return Err("The edited track has overlapping or invalid placements.");
    }
    let current = current
        .into_iter()
        .map(|p| placed(p, p.clip.get()))
        .collect();
    Ok(merge(&was, current, after, take.unrolled_from().is_some()))
}

pub(super) fn lane(take: &Song, index: usize, control: &mut Control) -> Option<Vec<Step>> {
    let current = &mut control.steps;
    let step = |s: &model::Step| Step::from(s.clone());
    let after = take.control(index);
    if let Some(original) = take.previous_control(index) {
        if std::ptr::eq(original, after) {
            return None;
        }
        if !current.is_sorted_by_key(|point| point.at) {
            current.sort_by_key(|point| point.at);
        }
        let was: Vec<_> = original.iter().map(step).collect();
        let written = after.iter().map(step).collect();
        let versions = merge(
            &was,
            std::mem::take(current),
            written,
            take.unrolled_from().is_some(),
        );
        *current = versions.written;
        // A later edit can give the resumed line a different endpoint.
        control.clean_lines();
        versions.undo
    } else {
        *current = after.iter().map(step).collect();
        None
    }
}
