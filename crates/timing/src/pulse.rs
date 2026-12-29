use crate::{Curve, MeterMap, OutOfRange, Quarters, TempoMap, TempoPoint};

/// How a song counts its time: how fast it goes, and where its bars are. A clone
/// shares both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pulse {
    pub tempo: TempoMap,
    pub meters: MeterMap,
}

impl Pulse {
    /// One that stays as it is at a place in the song.
    ///
    /// # Errors
    /// That place does not fit.
    pub fn resting_at(&self, place: Quarters) -> Result<Self, OutOfRange> {
        let rate = self.tempo.sample_rate();
        let point = TempoPoint {
            at: Quarters::ZERO,
            speed: self.tempo.speed_at(self.tempo.frame_at(place)?),
            curve: Curve::Hold,
        };
        Ok(Self {
            tempo: TempoMap::new(rate, vec![point]).map_err(|_| OutOfRange)?,
            meters: self.meters.meter_at(place)?.into(),
        })
    }

    /// Whether both are clones of one.
    pub(crate) fn is_shared_with(&self, other: &Self) -> bool {
        self.tempo.is_shared_with(&other.tempo) && self.meters.is_shared_with(&other.meters)
    }
}

/// Four quarter notes to a bar, as long as nobody says otherwise.
impl From<TempoMap> for Pulse {
    fn from(tempo: TempoMap) -> Self {
        Self {
            tempo,
            meters: MeterMap::default(),
        }
    }
}

impl From<&TempoMap> for Pulse {
    fn from(tempo: &TempoMap) -> Self {
        tempo.clone().into()
    }
}
