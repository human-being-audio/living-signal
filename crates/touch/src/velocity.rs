/// How hard a key is pressed, or how fast it is let go: 16 bits, as in MIDI 2.0. It
/// is a whole number everywhere, so two notes are the same or they aren't.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Velocity(u16);

impl Velocity {
    /// Nobody has said. That is how keys are let go unless something says how fast.
    pub const NONE: Self = Self(0);

    /// The softest that is not taken for letting go by anyone who has only 7 bits.
    pub const SOFTEST: Self = Self::from_7_bits(1);

    /// What a note has that doesn't say. It is exactly 0.8, or 102 of 127, because
    /// that is what plugins were told before notes had a velocity.
    pub const USUAL: Self = Self(0xCCCC);

    pub const FULL: Self = Self(u16::MAX);

    #[must_use]
    pub const fn new(sixteen_bits: u16) -> Self {
        Self(sixteen_bits)
    }

    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }

    /// What MIDI 1.0 says, by the rule for this in MIDI 2.0 (M2-115-U, 3.3). Nothing,
    /// the middle and the most stay what they are, and so does the order.
    #[must_use]
    pub const fn from_7_bits(bits: u8) -> Self {
        let bits = if bits > 127 { 127 } else { bits as u16 };
        if bits <= 64 {
            return Self(bits << 9);
        }
        // All but the highest bit fill what is left, over and over.
        let again = bits & 63;
        Self(bits << 9 | again << 3 | again >> 3)
    }

    /// For anyone who knows only MIDI 1.0. There, a key that is pressed with 0 is let
    /// go, so that needs care.
    #[must_use]
    pub const fn to_7_bits(self) -> u8 {
        (self.0 >> 9) as u8
    }

    /// From 0 to exactly 1, as plugins count.
    #[must_use]
    pub fn share(self) -> f64 {
        f64::from(self.0) / f64::from(u16::MAX)
    }
}

impl Default for Velocity {
    fn default() -> Self {
        Self::USUAL
    }
}
