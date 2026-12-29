use std::{error::Error, fmt, sync::Arc};

use timing::{MeterMap, OutOfRange, Pulse, Quarters, TempoError, TempoMap};

use crate::{Clip, ClipId, Step};

/// A clip on the Arrangement. It repeats until `length` is filled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    /// The draw at the start of this piece.
    pub rolls: timing::Rolls,
    pub clip: ClipId,
    pub at: Quarters,
    pub length: Quarters,
    /// Where in the clip it starts.
    pub offset: Quarters,
}

impl Placement {
    /// Check even the last draw, without counting the start just
    /// beyond the placement when it ends exactly on a turn.
    #[must_use]
    pub fn rolls_fit(&self, clip: &Clip) -> bool {
        let cycle = clip.length();
        let check = || {
            let start = self.rolls.after(i64::from(clip.last_draw))?;
            let end = self.offset.plus(self.length)?;
            let count = crate::cycle::turns(end, cycle)?;
            if start.after(count).is_ok() {
                return Ok(());
            }
            start.after(count.checked_sub(1).ok_or(OutOfRange)?)?;
            (Clip::wrap(end, cycle)? == Quarters::ZERO)
                .then_some(())
                .ok_or(OutOfRange)
        };
        check().is_ok()
    }

    #[must_use]
    pub fn end(&self) -> Option<Quarters> {
        self.at.plus(self.length).ok()
    }
}

/// The tempos and the bars, the clips and the Arrangement.
#[derive(Clone, Debug)]
pub struct Song {
    // A take is still a playable song. Only the editor needs to know
    // what changed between playing it and putting it in the Arrangement.
    before: Option<Arc<Before>>,
    pulse: Pulse,
    // Only a performance written out pass by pass can replace the
    // project's clock. Keep a shared copy of the clock it came from.
    unrolled_from: Option<Arc<Pulse>>,
    clips: Vec<Clip>,
    pub(crate) has_chance: bool,
    tracks: Vec<Vec<Placement>>,
    /// What tells each track from all others, wherever it is.
    track_ids: Vec<u64>,
    controls: Vec<Vec<Step>>,
    /// The same for each control.
    ids: Vec<u64>,
    /// The resting value to deliver, or None if only the device knows.
    /// A song made without these starts at zero in its own rig.
    bases: Vec<Option<f64>>,
}

#[derive(Debug)]
struct Before {
    near_limit: bool,
    tracks: Vec<Option<Box<[Placement]>>>,
    controls: Vec<Option<Box<[Step]>>>,
}

// The comparison that finds the last changed pass concerns what plays.
// Where the take came from makes no difference to it.
impl PartialEq for Song {
    fn eq(&self, other: &Self) -> bool {
        self.pulse == other.pulse
            && self.unrolled_from == other.unrolled_from
            && self.clips == other.clips
            && self.tracks == other.tracks
            && self.track_ids == other.track_ids
            && self.controls == other.controls
            && self.ids == other.ids
            && self.bases == other.bases
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SongError {
    MissingClip {
        track: usize,
        placement: usize,
    },
    /// It is empty, or starts outside its clip.
    BadPlacement {
        track: usize,
        placement: usize,
    },
    PlacementsOverlap {
        track: usize,
    },
    /// A control's step comes before the song, or is not a number.
    BadStep {
        control: usize,
        step: usize,
    },
    /// A performance that goes round can't be written out as one long song, because
    /// its loop starts or ends while the tempo is changing. No speed that can be
    /// written down is exactly the one there.
    LoopInRamp,
    /// Written out, the tempo could not be played.
    Tempo(TempoError),
    OutOfRange,
}

impl fmt::Display for SongError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingClip { track, placement } => {
                write!(f, "placement {placement} on track {track} has no clip")
            }
            Self::BadPlacement { track, placement } => {
                write!(f, "placement {placement} on track {track} cannot play")
            }
            Self::PlacementsOverlap { track } => {
                write!(f, "two placements on track {track} overlap")
            }
            Self::BadStep { control, step } => {
                write!(f, "step {step} of control {control} cannot be played")
            }
            Self::LoopInRamp => f.write_str(
                "the loop starts or ends while the tempo changes, so it can't be written out",
            ),
            Self::Tempo(error) => error.fmt(f),
            Self::OutOfRange => OutOfRange.fmt(f),
        }
    }
}

impl Error for SongError {}

impl From<OutOfRange> for SongError {
    fn from(OutOfRange: OutOfRange) -> Self {
        Self::OutOfRange
    }
}

impl Song {
    /// # Errors
    /// The Arrangement asks for something that could not be played.
    pub fn new(
        pulse: impl Into<Pulse>,
        clips: Vec<Clip>,
        mut tracks: Vec<Vec<Placement>>,
    ) -> Result<Self, SongError> {
        for (track, placements) in tracks.iter_mut().enumerate() {
            for (placement, placed) in placements.iter().enumerate() {
                let clip = clips.get(placed.clip.index());
                let clip = clip.ok_or(SongError::MissingClip { track, placement })?;
                let plays = placed.length > Quarters::ZERO
                    && placed.offset >= Quarters::ZERO
                    && placed.offset < clip.length()
                    && placed.end().is_some()
                    && (!clip.has_chance() || placed.rolls_fit(clip));
                if !plays {
                    return Err(SongError::BadPlacement { track, placement });
                }
            }
            placements.sort_by_key(|placed| placed.at);
            if placements
                .windows(2)
                .any(|pair| pair[0].end() > Some(pair[1].at))
            {
                return Err(SongError::PlacementsOverlap { track });
            }
        }
        Ok(Self {
            before: None,
            pulse: pulse.into(),
            unrolled_from: None,
            has_chance: clips.iter().any(Clip::has_chance),
            clips,
            track_ids: (0..).take(tracks.len()).collect(),
            tracks,
            controls: vec![],
            ids: vec![],
            bases: vec![],
        })
    }

    /// The song with ids of their own for its tracks, by which a performance and its
    /// devices know them. So tracks can come and go around each other while the song
    /// plays. Otherwise they are their numbers from 0 up. Of two with the same id only
    /// the first is ever heard.
    #[must_use]
    pub fn with_track_ids(mut self, ids: Vec<u64>) -> Self {
        self.track_ids = ids;
        self.track_ids.resize(self.tracks.len(), u64::MAX);
        self
    }

    #[must_use]
    pub fn track_id(&self, track: usize) -> u64 {
        self.track_ids[track]
    }

    /// The number of the track with an id.
    #[must_use]
    pub fn track_called(&self, id: u64) -> Option<usize> {
        self.track_ids.iter().position(|&other| other == id)
    }

    /// The song with a lane of steps for each of its controls, whose ids are their
    /// numbers from 0 up.
    ///
    /// # Errors
    /// A step could not be played.
    pub fn with_controls(self, mut controls: Vec<Vec<Step>>) -> Result<Self, SongError> {
        for (control, steps) in controls.iter_mut().enumerate() {
            let bad = |step: &Step| step.at < Quarters::ZERO || !step.value.is_finite();
            if let Some(step) = steps.iter().position(bad) {
                return Err(SongError::BadStep { control, step });
            }
            steps.sort_by_key(|step| step.at);
            for (i, start) in steps.iter().enumerate() {
                if let Some(line) = &start.source_line
                    && steps
                        .get(i.saturating_add(1))
                        .is_none_or(|end| !line.fits(start, end))
                {
                    return Err(SongError::BadStep { control, step: i });
                }
            }
        }
        let ids = (0..).take(controls.len()).collect();
        Ok(Self {
            controls,
            ids,
            bases: vec![],
            ..self
        })
    }

    /// The same with ids of their own, which do for controls what they do for tracks.
    #[must_use]
    pub fn with_control_ids(mut self, ids: Vec<u64>) -> Self {
        self.ids = ids;
        self.ids.resize(self.controls.len(), u64::MAX);
        self
    }

    #[must_use]
    pub fn control_id(&self, control: usize) -> u64 {
        self.ids[control]
    }

    /// The number of the control with an id.
    #[must_use]
    pub fn control_called(&self, id: u64) -> Option<usize> {
        self.ids.iter().position(|&other| other == id)
    }

    /// The song with some controls that only their device knows the start of. They
    /// are left alone until their first step. All others start at 0.
    #[must_use]
    pub fn without_starts(self, is_unknown: impl Fn(usize) -> bool) -> Self {
        self.with_bases(|index| (!is_unknown(index)).then_some(0.0))
    }

    /// Give each lane a resting value, including when its first step is
    /// somewhere in the middle of a song. Only the device knows an absent
    /// or unusable value.
    #[must_use]
    pub fn with_bases(mut self, base: impl Fn(usize) -> Option<f64>) -> Self {
        self.bases = (0..self.control_count())
            .map(|i| base(i).filter(|v| v.is_finite()))
            .collect();
        self
    }

    /// Whether there is an initial value to send even on a fresh device.
    pub(crate) fn sets_base(&self, control: usize) -> bool {
        self.bases.get(control).is_some_and(Option::is_some)
    }

    /// Remember the lines a take replaces. An unchanged line can use
    /// the take itself. Never keep a chain of earlier performances.
    fn remember(mut self, base: &Self, near_limit: bool) -> Self {
        let tracks = base
            .tracks
            .iter()
            .zip(&self.tracks)
            .map(|(old, now)| (old != now).then(|| old.clone().into_boxed_slice()))
            .collect();
        let controls = base
            .controls
            .iter()
            .zip(&self.controls)
            .map(|(old, now)| (old != now).then(|| old.clone().into_boxed_slice()))
            .collect();
        self.before = Some(Arc::new(Before {
            near_limit,
            tracks,
            controls,
        }));
        self
    }

    /// A recovery copy contains both the original project and the take.
    /// A take can append clips. The original numbers must still mean the
    /// same thing when reattaching the two.
    ///
    /// # Errors
    /// These versions disagree on a track, control or original clip.
    pub fn recovered_against(self, base: &Self) -> Result<Self, SongError> {
        if self.track_ids != base.track_ids
            || self.ids != base.ids
            || self.clips.len() < base.clips.len()
            || self
                .clips
                .iter()
                .zip(&base.clips)
                .any(|(a, b)| a.origin() != b.origin())
        {
            return Err(SongError::OutOfRange);
        }
        Ok(self.remember(base, false))
    }

    /// A running take has used at least three quarters of a chance
    /// allowance. This belongs to the checkpoint, never to the music.
    #[must_use]
    pub fn near_take_limit(&self) -> bool {
        self.before.as_ref().is_some_and(|b| b.near_limit)
    }

    /// Ids of the tracks for which this take replaces placements.
    pub fn changed_tracks(&self) -> impl Iterator<Item = u64> + '_ {
        self.before.iter().flat_map(|before| {
            before
                .tracks
                .iter()
                .zip(&self.track_ids)
                .filter_map(|(line, &id)| line.is_some().then_some(id))
        })
    }

    /// Ids of the controls for which this take replaces automation.
    pub fn changed_controls(&self) -> impl Iterator<Item = u64> + '_ {
        self.before.iter().flat_map(|before| {
            before
                .controls
                .iter()
                .zip(&self.ids)
                .filter_map(|(lane, &id)| lane.is_some().then_some(id))
        })
    }

    /// The placements before this take. An ordinary song has no comparison.
    #[must_use]
    pub fn previous_track(&self, track: usize) -> Option<&[Placement]> {
        let line = self.before.as_ref()?.tracks.get(track)?;
        Some(line.as_deref().unwrap_or_else(|| self.track(track)))
    }

    /// The control lane before this take, when known.
    #[must_use]
    pub fn previous_control(&self, control: usize) -> Option<&[Step]> {
        let lane = self.before.as_ref()?.controls.get(control)?;
        Some(lane.as_deref().unwrap_or_else(|| self.control(control)))
    }

    /// The same as another song is about where controls start.
    pub(crate) fn starting_like(self, other: &Self, near_limit: bool) -> Self {
        let (ids, bases) = (other.ids.clone(), other.bases.clone());
        Self {
            track_ids: other.track_ids.clone(),
            ids,
            bases,
            ..self
        }
        .remember(other, near_limit)
    }

    /// Where a control is before anything turns it.
    pub(crate) fn starts(&self, control: usize) -> Option<f64> {
        self.bases.get(control).copied().unwrap_or(Some(0.0))
    }

    /// What there is to play while the song is stopped: the same tracks with
    /// nothing on them, and the same controls at these values. One without a
    /// value is where it starts. `pulse` is what it goes by then, which is best
    /// what it has where it stopped.
    #[must_use]
    pub fn at_rest(&self, values: &[Option<f64>], pulse: Pulse) -> Self {
        let lane = |control: usize| {
            let value = values.get(control).copied().flatten();
            let value = value.filter(|value| value.is_finite());
            let step = value.map(|value| Step::new(Quarters::ZERO, value));
            step.into_iter().collect()
        };
        Self {
            before: None,
            pulse,
            unrolled_from: None,
            clips: vec![],
            has_chance: false,
            tracks: vec![vec![]; self.tracks.len()],
            track_ids: self.track_ids.clone(),
            controls: (0..self.controls.len()).map(lane).collect(),
            ids: self.ids.clone(),
            bases: self.bases.clone(),
        }
    }

    #[must_use]
    pub const fn control_count(&self) -> usize {
        self.controls.len()
    }

    /// The steps of one control, in time order.
    #[must_use]
    pub fn control(&self, control: usize) -> &[Step] {
        &self.controls[control]
    }

    /// The same song at another tempo and with other bars.
    #[must_use]
    pub fn at_pulse(self, pulse: Pulse) -> Self {
        Self {
            pulse,
            unrolled_from: None,
            ..self
        }
    }

    pub(crate) fn mark_unrolled(&mut self, source: &Pulse) {
        self.unrolled_from = Some(Arc::new(source.clone()));
    }

    /// The original clock for a performance written out pass by pass.
    /// A single take keeps the project's clock and returns `None`.
    #[must_use]
    pub fn unrolled_from(&self) -> Option<&Pulse> {
        self.unrolled_from.as_deref()
    }

    /// Its tempos and its bars.
    #[must_use]
    pub const fn pulse(&self) -> &Pulse {
        &self.pulse
    }

    #[must_use]
    pub const fn tempo(&self) -> &TempoMap {
        &self.pulse.tempo
    }

    #[must_use]
    pub const fn meters(&self) -> &MeterMap {
        &self.pulse.meters
    }

    #[must_use]
    pub fn clip(&self, clip: ClipId) -> Option<&Clip> {
        self.clips.get(clip.index())
    }

    #[must_use]
    pub fn clips(&self) -> &[Clip] {
        &self.clips
    }

    #[must_use]
    pub const fn track_count(&self) -> usize {
        self.tracks.len()
    }

    /// One track of the Arrangement, in time order.
    #[must_use]
    pub fn track(&self, track: usize) -> &[Placement] {
        &self.tracks[track]
    }
}
