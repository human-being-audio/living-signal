use std::{error::Error, fmt};

/// A frame, latency or musical position left the range the engine supports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutOfRange;

impl fmt::Display for OutOfRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("time arithmetic left the supported range")
    }
}

impl Error for OutOfRange {}

macro_rules! frames {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(i64);

        impl $name {
            #[must_use]
            pub const fn new(frame: i64) -> Self {
                Self(frame)
            }

            #[must_use]
            pub const fn get(self) -> i64 {
                self.0
            }
        }
    };
}

frames! {
    /// One frame of the unrolled source. A looped bar has a new one on each pass.
    Occurrence
}
frames! {
    /// One output frame of an epoch.
    RenderFrame
}
frames! {
    /// One position in the song. It repeats when the song loops.
    ProjectFrame
}

/// Technical lag in frames. It cannot be negative.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Latency(u32);

impl Latency {
    pub const ZERO: Self = Self(0);

    #[must_use]
    pub const fn new(frames: u32) -> Self {
        Self(frames)
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }

    /// # Errors
    /// The sum does not fit.
    pub fn plus(self, other: Self) -> Result<Self, OutOfRange> {
        self.0.checked_add(other.0).map(Self).ok_or(OutOfRange)
    }

    /// The rest of this latency after `other`, or `None` if `other` is longer.
    #[must_use]
    pub fn minus(self, other: Self) -> Option<Self> {
        self.0.checked_sub(other.0).map(Self)
    }
}

/// How much later than the song a track is played, in frames. Negative is
/// earlier. It is music, so nothing compensates for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Nudge(i32);

impl Nudge {
    #[must_use]
    pub const fn new(frames: i32) -> Self {
        Self(frames)
    }

    /// How far it moves a track later, if it does.
    #[must_use]
    pub fn late(self) -> Latency {
        Latency(self.0.max(0).unsigned_abs())
    }

    /// How far it moves a track earlier, if it does.
    #[must_use]
    pub fn early(self) -> Latency {
        Latency(self.0.min(0).unsigned_abs())
    }
}

impl Occurrence {
    /// When a nudged track plays what the song has here.
    ///
    /// # Errors
    /// That occurrence does not fit.
    pub fn nudged(self, nudge: Nudge) -> Result<Self, OutOfRange> {
        self.0
            .checked_add(nudge.0.into())
            .map(Self)
            .ok_or(OutOfRange)
    }

    /// What the song has for a nudged track to play here.
    ///
    /// # Errors
    /// That occurrence does not fit.
    pub fn in_song(self, nudge: Nudge) -> Result<Self, OutOfRange> {
        self.0
            .checked_sub(nudge.0.into())
            .map(Self)
            .ok_or(OutOfRange)
    }

    /// The frame at which this reaches an input that is `behind` the source.
    ///
    /// # Errors
    /// That frame does not fit.
    pub fn arrives(self, behind: Latency) -> Result<RenderFrame, OutOfRange> {
        let frame = self.0.checked_add(i64::from(behind.0)).ok_or(OutOfRange)?;
        Ok(RenderFrame(frame))
    }
}

impl RenderFrame {
    /// What an input that is `behind` the source is hearing at this frame.
    ///
    /// # Errors
    /// That occurrence does not fit.
    pub fn occurrence(self, behind: Latency) -> Result<Occurrence, OutOfRange> {
        let frame = self.0.checked_sub(i64::from(behind.0)).ok_or(OutOfRange)?;
        Ok(Occurrence(frame))
    }

    /// # Errors
    /// The later frame does not fit.
    pub fn later_by(self, latency: Latency) -> Result<Self, OutOfRange> {
        let frame = self.0.checked_add(i64::from(latency.0)).ok_or(OutOfRange)?;
        Ok(Self(frame))
    }
}
