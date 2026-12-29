//! Outputs of the computer, and the one that was chosen of them. This is about
//! the computer, so it never goes into a song or its history.

/// An output that the song could be heard on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    /// What tells it from the others.
    pub id: String,
    pub name: String,
    pub channels: u16,
    /// The computer plays everything else on it.
    pub is_system: bool,
}

/// Where the sound leaves the computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Destination {
    /// Whatever output the computer is set to.
    #[default]
    System,
    Pair(Pair),
}

/// Two channels of one output. Its others stay silent.
#[derive(Clone, Debug)]
pub struct Pair {
    /// The id of the output.
    pub output: String,
    /// What it is called, which can change.
    pub name: String,
    /// The left one, counted from 0. If it is the last, it gets both sides.
    pub first: u16,
}

impl PartialEq for Pair {
    fn eq(&self, other: &Self) -> bool {
        (&self.output, self.first) == (&other.output, other.first)
    }
}

impl Eq for Pair {}

impl Output {
    /// Everything that can be chosen of it: each pair of channels that begins with an
    /// odd one. The last of an odd number is alone.
    #[must_use]
    pub fn pairs(&self) -> Vec<Destination> {
        let pair = |first| Pair {
            output: self.id.clone(),
            name: self.called(first),
            first,
        };
        let firsts = (0..self.channels).step_by(2);
        firsts.map(|first| Destination::Pair(pair(first))).collect()
    }

    /// `Interface 3 and 4`. One that has nothing else is only `Interface`.
    fn called(&self, first: u16) -> String {
        let (name, left) = (&self.name, u32::from(first) + 1);
        if self.channels <= 2 {
            name.clone()
        } else if left == u32::from(self.channels) {
            format!("{name} {left}")
        } else {
            format!("{name} {left} and {}", left + 1)
        }
    }
}

impl Destination {
    /// The same as it is called now, or `None` if it isn't one of these any more.
    #[must_use]
    pub fn among(&self, outputs: &[Output]) -> Option<Self> {
        let Self::Pair(pair) = self else {
            return Some(Self::System);
        };
        let output = outputs.iter().find(|output| output.id == pair.output)?;
        output.pairs().into_iter().find(|to| to == self)
    }

    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::System => "System output".into(),
            Self::Pair(pair) => pair.name.clone(),
        }
    }

    #[must_use]
    pub const fn pair(&self) -> Option<&Pair> {
        match self {
            Self::System => None,
            Self::Pair(pair) => Some(pair),
        }
    }
}
