//! Keep the earlier choice on either side, even if that leaves two
//! parts of one old cut. Only one of them may keep its number.
use super::{BUDGET, COVER, Clock, JOIN, RANGE, SAME, TakeEdit};
use crate::{
    Clip, Comp, Cut, Exact, Pick, Reading, TakeLane, TakeLanes, edit::expansion::Expansion,
};
use timing::Quarters;

pub(super) struct Item {
    pub(super) pick: Pick,
    old: Option<usize>,
    common: Option<u64>,
}

impl Comp {
    pub(super) fn order(&self, change: TakeEdit) -> Result<Vec<Item>, &'static str> {
        let all = |i: usize| Item {
            pick: self.picks[i].clone(),
            old: Some(i),
            common: None,
        };
        let last = self.picks.len();
        if let TakeEdit::Pick { pass, start, end } = change {
            if start < Quarters::ZERO || start >= end || end > self.length {
                return Err(COVER);
            }
            let first = self
                .picks
                .partition_point(|p| p.at <= start)
                .checked_sub(1)
                .ok_or(COVER)?;
            let past = self.picks.partition_point(|p| p.at < end);
            if self.picks[first..past].iter().all(|p| p.pass == pass) {
                return Err(SAME);
            }
            let mut out = Vec::with_capacity(last + 2);
            out.extend((0..last).take_while(|&i| self.picks[i].at < start).map(all));
            let mut common = u64::MAX;
            for member in &self.members {
                common = common.min(member.pass(pass).ok_or(COVER)?.to);
            }
            out.push(Item {
                pick: Pick::new(start, pass),
                old: None,
                common: Some(common),
            });
            if end < self.length && self.picks.get(past).is_none_or(|p| p.at != end) {
                let mut resume = all(past - 1);
                resume.pick.at = end;
                out.push(resume);
            }
            out.extend((past..last).map(all));
            return Ok(out);
        }
        let mut out: Vec<_> = (0..last).map(all).collect();
        match change {
            TakeEdit::Move { join, to } => {
                let i = self.join_at(join)?;
                let end = self.picks.get(i + 1).map_or(self.length, |p| p.at);
                if to <= self.picks[i - 1].at || to >= end || to == join {
                    return Err(JOIN);
                }
                out[i].pick.at = to;
            }
            TakeEdit::Fade { join, .. } => {
                self.join_at(join)?;
            }
            TakeEdit::Slip { at, frames } => {
                if frames == 0 || self.phrase(at).is_none() {
                    return Err(COVER);
                }
            }
            _ => return Err(COVER),
        }
        Ok(out)
    }

    fn join_at(&self, at: Quarters) -> Result<usize, &'static str> {
        self.picks
            .binary_search_by_key(&at, |p| p.at)
            .ok()
            .filter(|i| *i > 0)
            .ok_or(JOIN)
    }
}

impl Clock<'_> {
    pub(super) fn write(
        &self,
        clip: &mut Clip,
        group: &Comp,
        member: &TakeLanes,
        order: &[Item],
        change: TakeEdit,
        budget: &mut Expansion,
    ) -> Result<(), &'static str> {
        let old = std::mem::take(&mut clip.sounds);
        let mut used = vec![false; old.len()];
        for (i, item) in order.iter().enumerate() {
            let lane = member.pass(item.pick.pass).ok_or(COVER)?;
            let at = item.pick.at;
            let end = order.get(i + 1).map_or(group.length, |item| item.pick.at);
            if at < lane.at || end > lane.end {
                return Err(COVER);
            }
            let mut cut = if let Some(source) = item.old {
                let mut cut = old[source].clone();
                if std::mem::replace(&mut used[source], true) {
                    cut.number = 0;
                }
                if matches!(change,TakeEdit::Pick{end,..} if at==end) {
                    clear(&mut cut);
                }
                cut
            } else {
                fresh(lane, at, item.common.ok_or(COVER)?)?
            };
            if cut.length.is_some() {
                cut.length = Some(end.minus(at).map_err(|_| RANGE)?);
            }
            let mut fade = None;
            if cut.at != at {
                fade = clear(&mut cut);
                self.retime(&mut cut, lane, at)?;
            }
            match change {
                TakeEdit::Slip { at: place, frames } if (at..end).contains(&place) => {
                    fade = clear(&mut cut);
                    self.slip(&mut cut, lane, end, frames)?;
                }
                TakeEdit::Fade { join, frames } if at == join => {
                    let previous = clear(&mut cut);
                    if frames == 0 && previous.is_none() {
                        return Err(JOIN);
                    }
                    fade = if frames > 0 {
                        Some(Exact::of_frames(frames, self.tempo.sample_rate(), 1).ok_or(RANGE)?)
                    } else {
                        None
                    };
                }
                _ => {}
            }
            // A slip or a new fade changes the left reading of the next
            // join. Keep its duration but derive its outgoing side anew.
            let left = clip.sounds.last();
            if let (Some(join), Some(last)) = (&cut.crossfade, left)
                && (!last.reading.same_audio(&join.reading)
                    || item.old.is_none_or(|k| {
                        k == 0 || old[k - 1].offset != last.offset || old[k - 1].at != last.at
                    }))
            {
                fade = clear(&mut cut);
            }
            if let Some(duration) = fade {
                let left = left.ok_or(JOIN)?;
                budget
                    .spend(self.project.sounds.len() + self.project.maps.len())
                    .map_err(|_| BUDGET)?;
                budget.cut(left).map_err(|_| BUDGET)?;
                self.fade(left, &mut cut, end, duration)?;
                if let Some(was) = item.old.and_then(|k| old[k].crossfade.as_deref())
                    && let Some(join) = cut.crossfade.as_mut()
                {
                    join.unknown.clone_from(&was.unknown);
                    if join.reading.sound == was.reading.sound {
                        join.reading.unknown.clone_from(&was.reading.unknown);
                    }
                }
            }
            self.enough(&cut, end)?;
            clip.sounds.push(cut);
        }
        Ok(())
    }
}

fn fresh(lane: &TakeLane, at: Quarters, common: u64) -> Result<Cut, &'static str> {
    let mut reading = Reading::new(lane.sound, lane.from);
    reading.to = Some(Exact::whole(common));
    Ok(Cut {
        at,
        offset: at.minus(lane.at).map_err(|_| RANGE)?,
        reading,
        ..Cut::default()
    })
}

fn clear(cut: &mut Cut) -> Option<Exact> {
    cut.crossfade.take()?;
    Some(std::mem::take(&mut cut.reading.fade_in))
}
