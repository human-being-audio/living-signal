//! Timing changes in exact beats.

/// Where the middle line of a pair of steps lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swing {
    /// From 50 (straight) to 75.
    Percent(u8),
    /// An exact two to one ratio.
    TwoThirds,
}

use timing::{OutOfRange, Quarters};

use super::{Hit, Project, RANGE, Source};

struct Grid {
    pair: Quarters,
    middle: Quarters,
    strength: u8,
}

pub(super) fn share(beat: Quarters, top: i128, bottom: i128) -> Result<Quarters, OutOfRange> {
    let (n, d) = beat.ratio();
    let n = n.checked_mul(top).ok_or(OutOfRange)?;
    let d = d.checked_mul(bottom).ok_or(OutOfRange)?;
    Quarters::from_ratio(n, d).ok_or(OutOfRange)
}

impl Grid {
    fn new(step: Quarters, strength: u8, swing: Swing) -> Result<Self, &'static str> {
        if step <= Quarters::ZERO || strength > 100 {
            return Err("Choose a grid and a strength from 0 to 100%");
        }
        let pair = step.times(2).map_err(|_| RANGE)?;
        let middle = match swing {
            Swing::Percent(50) => step,
            Swing::Percent(n @ 51..=75) => share(pair, i128::from(n), 100).map_err(|_| RANGE)?,
            Swing::TwoThirds => share(pair, 2, 3).map_err(|_| RANGE)?,
            Swing::Percent(_) => return Err("Choose swing from 50 to 75%"),
        };
        Ok(Self {
            pair,
            middle,
            strength,
        })
    }

    fn target(&self, at: Quarters) -> Result<Quarters, OutOfRange> {
        let start = self.pair.times(at.whole_steps(self.pair)?)?;
        let middle = start.plus(self.middle)?;
        let (left, right) = if at < middle {
            (start, middle)
        } else {
            (middle, start.plus(self.pair)?)
        };
        // As on the ruler, a tie goes to the later line.
        let target = if at.minus(left)? < right.minus(at)? {
            left
        } else {
            right
        };
        if self.strength == 100 {
            return Ok(target);
        }
        at.plus(share(target.minus(at)?, i128::from(self.strength), 100)?)
    }
}

/// Fixed boundaries come from the clip edges and unselected notes. Selected
/// neighbors can move too, so read their final positions during each pass.
#[derive(Clone, Copy, Default)]
struct Room {
    from: Quarters,
    until: Quarters,
    previous: Option<usize>,
    next: Option<usize>,
}

impl Source {
    fn room(&self, project: &Project, before: &[Hit], room: &mut [Room]) -> Result<(), OutOfRange> {
        let key = |i: usize| (before[i].note.key, before[i].note.at);
        let mut order = self.hits.clone();
        order.sort_unstable_by_key(|&i| key(i));
        for &i in &order {
            room[i].until = self.length;
        }
        for pair in order.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if before[a].note.key == before[b].note.key {
                room[a].next = Some(b);
                room[b].previous = Some(a);
            }
        }
        // The source list can have any order. A fixed note can constrain at
        // most the nearest selected note on either side, on its own pitch.
        let mut originals = self.originals.iter().map(|&(i, _)| i).peekable();
        for (i, old) in project.clips[self.index].notes.iter().enumerate() {
            if originals.next_if_eq(&i).is_some() {
                continue;
            }
            let index = order.partition_point(|&j| key(j) < (old.key, old.at));
            if let Some(&left) = order[..index].last()
                && before[left].note.key == old.key
            {
                room[left].until = room[left].until.min(old.at);
            }
            if let Some(&right) = order.get(index)
                && before[right].note.key == old.key
            {
                room[right].from = room[right].from.max(old.at.plus(old.length)?);
            }
        }
        Ok(())
    }
}

/// A move left only needs space on the left. Visit earlier attacks first so
/// that they can make space. A move right is the mirror image. Where two
/// attacks want the same space, the one moving left goes first.
fn move_together(
    before: &[Hit],
    room: &[Room],
    target: impl Fn(Quarters, &[usize], &mut [Hit]) -> Result<Quarters, OutOfRange>,
) -> Result<Vec<Hit>, OutOfRange> {
    let mut after = before.to_vec();
    let mut order: Vec<_> = (0..before.len()).collect();
    let at = |i: usize| before[i].note.at;
    order.sort_unstable_by_key(|&i| at(i));
    let together = |&a: &usize, &b: &usize| at(a) == at(b);
    let mut later = Vec::new();
    for group in order.chunk_by(together) {
        let old = at(group[0]);
        let mut to = target(old, group, &mut after)?;
        if to > old {
            later.push((group, to));
        }
        if to >= old {
            continue;
        }
        for &i in group {
            to = to.max(room[i].from);
            if let Some(previous) = room[i].previous {
                let n = &after[previous].note;
                to = to.max(n.at.plus(n.length)?);
            }
        }
        if to > old {
            return Err(OutOfRange);
        }
        for &i in group {
            after[i].note.at = to;
        }
    }
    for (group, mut to) in later.into_iter().rev() {
        let old = at(group[0]);
        for &i in group {
            let mut end = room[i].until;
            if let Some(next) = room[i].next {
                end = end.min(after[next].note.at);
            }
            let length = before[i].note.length;
            if to.plus(length)? > end {
                to = end.minus(length)?;
            }
        }
        if to < old {
            return Err(OutOfRange);
        }
        for &i in group {
            after[i].note.at = to;
        }
    }
    for h in &after {
        h.note.at.plus(h.note.length)?;
    }
    Ok(after)
}

pub(super) fn align(
    project: &Project,
    sources: &[Source],
    before: &[Hit],
    step: Quarters,
    strength: u8,
    swing: Swing,
) -> Result<Vec<Hit>, &'static str> {
    let grid = Grid::new(step, strength, swing)?;
    if strength == 0 {
        return Ok(before.to_vec());
    }
    align_to(project, sources, before, |at, _, _| grid.target(at))
}

/// Visit each original attack once. It can set the chord's velocities
/// and choose a new start. Only the two passes above can move notes.
pub(super) fn align_to(
    project: &Project,
    sources: &[Source],
    before: &[Hit],
    target: impl Fn(Quarters, &[usize], &mut [Hit]) -> Result<Quarters, OutOfRange>,
) -> Result<Vec<Hit>, &'static str> {
    let mut room = vec![Room::default(); before.len()];
    for source in sources {
        source.room(project, before, &mut room).map_err(|_| RANGE)?;
    }
    move_together(before, &room, target).map_err(|_| RANGE)
}
