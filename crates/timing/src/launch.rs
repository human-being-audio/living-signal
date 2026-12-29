use crate::{Latency, MeterMap, Occurrence, OutOfRange, Quarters, RenderFrame, Route};

/// How soon one affected path can still be changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reach {
    /// The first frame, where the change enters the path, that is not committed.
    pub first_editable: RenderFrame,
    /// The latency left between that point and what is heard.
    pub lead: Latency,
}

/// The moments a launch may land on. They follow the song's own beats and bars
/// while it loops, and the start of the loop is one too, wherever it falls.
/// Positions count beats as they are played, so they keep going up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid<'a> {
    /// When beat 0 is heard.
    origin: RenderFrame,
    route: &'a Route,
    step: Step<'a>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step<'a> {
    Frame,
    Beats(Quarters),
    Bars(&'a MeterMap),
}

/// The one moment at which every affected path changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Launch {
    /// When it is heard.
    pub frame: RenderFrame,
    /// The same moment, exactly, in quarter notes from the grid's origin.
    pub position: Quarters,
    /// The soonest every path could change, whatever the grid.
    pub earliest: Option<RenderFrame>,
    /// The path that moved the launch off the point that was asked for.
    pub held_by: Option<usize>,
}

impl<'a> Grid<'a> {
    /// Launch points every `quarters` quarter notes. Beat 0 is heard at
    /// `origin`. `None` when `quarters` is zero.
    #[must_use]
    pub fn new(origin: RenderFrame, route: &'a Route, quarters: u32) -> Option<Self> {
        let step = Quarters::new(quarters.into(), 1).filter(|_| quarters > 0)?;
        Some(Self {
            origin,
            route,
            step: Step::Beats(step),
        })
    }

    /// Launch points on every bar line of the song.
    #[must_use]
    pub const fn bars(origin: RenderFrame, route: &'a Route, meters: &'a MeterMap) -> Self {
        Self {
            origin,
            route,
            step: Step::Bars(meters),
        }
    }

    /// Launch points on every frame, for a change that should not wait.
    #[must_use]
    pub const fn every_frame(origin: RenderFrame, route: &'a Route) -> Self {
        Self {
            origin,
            route,
            step: Step::Frame,
        }
    }

    /// The first launch point at or after a frame, and its exact beat.
    ///
    /// # Errors
    /// The point does not fit.
    pub fn at_or_after(self, frame: RenderFrame) -> Result<(RenderFrame, Quarters), OutOfRange> {
        let since = frame.get().checked_sub(self.origin.get());
        let since = since.ok_or(OutOfRange)?;
        if self.step == Step::Frame {
            return Ok((frame, self.route.quarters_at(Occurrence::new(since))?));
        }
        // Beats that fall between the last frame and this one land here.
        let before = Occurrence::new(since.checked_sub(1).ok_or(OutOfRange)?);
        let position = self.after(self.route.quarters_at(before)?)?;
        let since = self.route.frame_at(position)?;
        let frame = self.origin.get().checked_add(since.get());
        Ok((RenderFrame::new(frame.ok_or(OutOfRange)?), position))
    }

    /// The first launch point later than `beat`.
    fn after(self, beat: Quarters) -> Result<Quarters, OutOfRange> {
        let pass = self.route.pass(self.route.pass_at(beat)?)?;
        let place = beat.minus(pass.repeated)?;
        let next = match self.step {
            Step::Frame => return Ok(beat),
            Step::Beats(step) => {
                let steps = place.whole_steps(step)?.checked_add(1);
                step.times(steps.ok_or(OutOfRange)?)?
            }
            Step::Bars(meters) => meters.bar_after(place)?.1,
        };
        let next = next.plus(pass.repeated)?;
        Ok(pass.to.map_or(next, |to| next.min(to)))
    }
}

/// Choose when a launch across `paths` is heard: the first grid point at or
/// after `requested` that every one of them can still reach.
///
/// # Errors
/// No such point fits.
pub fn commit_launch(
    paths: &[Reach],
    requested: RenderFrame,
    grid: Grid<'_>,
) -> Result<Launch, OutOfRange> {
    let mut latest: Option<(RenderFrame, usize)> = None;
    for (path, reach) in paths.iter().enumerate() {
        let heard = reach.first_editable.later_by(reach.lead)?;
        if latest.is_none_or(|(frame, _)| heard > frame) {
            latest = Some((heard, path));
        }
    }
    let (asked, _) = grid.at_or_after(requested)?;
    let from = latest.map_or(requested, |(earliest, _)| requested.max(earliest));
    let (frame, position) = grid.at_or_after(from)?;
    Ok(Launch {
        frame,
        position,
        earliest: latest.map(|(earliest, _)| earliest),
        held_by: latest.filter(|_| frame > asked).map(|(_, path)| path),
    })
}
