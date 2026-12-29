//! Where a tape is silent because nothing got here.

/// So many places are kept for each tape. That is an hour with one lost in every second, and
/// 64 KB. Of what comes after them it is only known how many there are and how long.
pub(crate) const MOST: usize = 4_096;

/// Some frames that never got here. There is silence for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gap {
    pub first: i64,
    pub frames: u64,
}

impl Gap {
    /// The first frame after it.
    #[must_use]
    pub const fn end(&self) -> i64 {
        self.first.saturating_add_unsigned(self.frames)
    }
}

/// Everything that never got onto a tape, in frames of the tape.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gaps {
    places: Vec<Gap>,
    count: u64,
    frames: u64,
}

impl Gaps {
    /// One that comes after all the others.
    pub(crate) fn add(&mut self, gap: Gap) {
        if self.places.len() < MOST {
            self.places.push(gap);
        }
        self.count += 1;
        self.frames = self.frames.saturating_add(gap.frames);
    }

    /// The first 4,096 of them, in order.
    #[must_use]
    pub fn places(&self) -> &[Gap] {
        &self.places
    }

    /// How many there are, also of those whose place isn't kept.
    #[must_use]
    pub const fn count(&self) -> u64 {
        self.count
    }

    /// How many frames never got here, in all of them.
    #[must_use]
    pub const fn frames(&self) -> u64 {
        self.frames
    }

    /// From which frame on there are some whose place isn't kept.
    pub(crate) fn more_from(&self) -> Option<i64> {
        let is_all = self.count == self.places.len() as u64;
        self.places.last().filter(|_| !is_all).map(Gap::end)
    }
}

/// What never got here while a part of the song was heard.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lost {
    /// In frames of the song, in order.
    pub gaps: Vec<Gap>,
    /// More was lost than there are places for, and some of it can be in this part.
    pub may_have_more: bool,
}

impl Lost {
    /// Add a place. `false` if there is no room for it.
    pub(crate) fn add(&mut self, gap: Gap) -> bool {
        let has_room = self.gaps.len() < MOST;
        match self.gaps.last_mut() {
            // Where the song jumps, one that goes on is still one.
            Some(last) if last.end() == gap.first => last.frames += gap.frames,
            _ if has_room => self.gaps.push(gap),
            _ => {
                self.may_have_more = true;
                return false;
            }
        }
        true
    }
}
