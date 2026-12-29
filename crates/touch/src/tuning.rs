/// How far a note is from its key, up to 64 semitones either way.
///
/// It counts in parts of a semitone, of which there are 2^25. That is the finest
/// that MIDI 2.0 has, so whatever comes from there arrives as it was sent. A CLAP
/// wants semitones with a fraction in 64 bits, which hold every step exactly.
/// Thousandths of a cent would be easier to read, and have to be rounded for both.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Tuning(i32);

impl Tuning {
    /// The note is on its key.
    pub const NONE: Self = Self(0);

    pub const SEMITONE: Self = Self(1 << 25);

    #[must_use]
    pub const fn new(parts: i32) -> Self {
        Self(parts)
    }

    #[must_use]
    pub const fn get(self) -> i32 {
        self.0
    }

    /// As CLAP counts.
    #[must_use]
    pub fn semitones(self) -> f64 {
        f64::from(self.0) / f64::from(Self::SEMITONE.0)
    }

    /// As VST3 counts.
    #[must_use]
    pub fn cents(self) -> f64 {
        f64::from(self.0) * 100.0 / f64::from(Self::SEMITONE.0)
    }
}
