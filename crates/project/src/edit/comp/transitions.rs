//! A change in position belongs to the placement clock. A change of
//! which frame comes first belongs to the recording's own clock.
use super::{COVER, Clock, RANGE};
use crate::{Cut, Exact, TakeLane};
use timing::Quarters;

const FIT: &str = "Keep the fade inside both recordings and the next join";
const FIXED: &str = "Slip a recording at its original speed and direction";

impl Clock<'_> {
    fn distance(&self, from: Quarters, to: Quarters) -> Result<u64, &'static str> {
        let frame = |at| {
            self.origin
                .plus(at)
                .and_then(|q| self.tempo.frame_at(q))
                .map(timing::ProjectFrame::get)
        };
        let a = frame(from).map_err(|_| RANGE)?;
        let b = frame(to).map_err(|_| RANGE)?;
        let frames = b.checked_sub(a).ok_or(RANGE)?;
        u64::try_from(frames).map_err(|_| RANGE)
    }

    fn filespan(
        &self,
        lane: &TakeLane,
        start: Quarters,
        end: Quarters,
    ) -> Result<Exact, &'static str> {
        let rate = self.project.sound(lane.sound).ok_or(COVER)?.rate;
        let duration = self.distance(start, end)?;
        Exact::of_frames(duration, self.tempo.sample_rate(), rate).ok_or(RANGE)
    }

    pub(super) fn retime(
        &self,
        cut: &mut Cut,
        lane: &TakeLane,
        at: Quarters,
    ) -> Result<(), &'static str> {
        let start = cut.at.minus(cut.offset).map_err(|_| RANGE)?;
        if at >= start {
            cut.offset = at.minus(start).map_err(|_| RANGE)?;
        } else {
            if !cut.reading.is_as_recorded() {
                return Err(FIXED);
            }
            let earlier = self.filespan(lane, at, start)?;
            let from = cut.reading.from.minus(earlier).ok_or(COVER)?;
            if from < Exact::whole(lane.from) {
                return Err(COVER);
            }
            cut.reading.from = from;
            cut.offset = Quarters::ZERO;
        }
        cut.at = at;
        Ok(())
    }

    pub(super) fn slip(
        &self,
        cut: &mut Cut,
        lane: &TakeLane,
        end: Quarters,
        frames: i64,
    ) -> Result<(), &'static str> {
        if !cut.reading.is_as_recorded() {
            return Err(FIXED);
        }
        let base = cut.at.minus(cut.offset).map_err(|_| RANGE)?;
        let elapsed = self.filespan(lane, base, cut.at)?;
        let first = cut.reading.from.plus(elapsed).ok_or(RANGE)?;
        let by = Exact::whole(frames.unsigned_abs());
        let from = if frames < 0 {
            first.minus(by)
        } else {
            first.plus(by)
        }
        .ok_or(COVER)?;
        let length = self.filespan(lane, cut.at, end)?;
        let until = from.plus(length).ok_or(RANGE)?;
        if from < Exact::whole(lane.from) || until > cut.reading.to.ok_or(COVER)? {
            return Err(COVER);
        }
        cut.reading.from = from;
        cut.offset = Quarters::ZERO;
        Ok(())
    }

    pub(super) fn enough(&self, cut: &Cut, end: Quarters) -> Result<(), &'static str> {
        let frames = self.distance(cut.at, end)?;
        if frames == 0 {
            return Err(COVER);
        }
        if cut.crossfade.is_some() {
            let fade = cut
                .reading
                .fade_in
                .frame(self.tempo.sample_rate(), 1)
                .ok_or(RANGE)?;
            if fade.unsigned_abs() > frames {
                return Err(FIT);
            }
        }
        Ok(())
    }

    pub(super) fn fade(
        &self,
        left: &Cut,
        right: &mut Cut,
        end: Quarters,
        length: Exact,
    ) -> Result<(), &'static str> {
        let frames = length
            .frame(self.tempo.sample_rate(), 1)
            .ok_or(RANGE)?
            .unsigned_abs();
        let available = self
            .project
            .join_limit(&self.tempo, self.origin, left, right, end)?;
        if frames < 2 || frames > available {
            return Err(FIT);
        }
        right.reading.fade_in = length;
        Ok(())
    }
}
