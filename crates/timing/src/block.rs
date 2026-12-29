use crate::{Latency, Occurrence, OutOfRange, RenderFrame};

/// A half-open run of render frames handled by one call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    start: RenderFrame,
    end: RenderFrame,
    len: u32,
}

/// A position inside one [`Block`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BlockOffset(u32);

impl Block {
    /// # Errors
    /// The block is empty, or its end does not fit.
    pub fn new(start: RenderFrame, len: u32) -> Result<Self, OutOfRange> {
        let end = start.later_by(Latency::new(len))?;
        if len == 0 {
            return Err(OutOfRange);
        }
        Ok(Self { start, end, len })
    }

    #[must_use]
    pub const fn start(self) -> RenderFrame {
        self.start
    }

    #[must_use]
    #[expect(clippy::len_without_is_empty, reason = "a block is never empty")]
    pub const fn len(self) -> u32 {
        self.len
    }

    /// The first frame after the block.
    #[must_use]
    pub const fn end(self) -> RenderFrame {
        self.end
    }

    /// Where in this block an occurrence reaches an input that is `behind` the
    /// source, or `None` if another block owns it.
    ///
    /// # Errors
    /// The arrival does not fit.
    pub fn deliver(
        self,
        occurrence: Occurrence,
        behind: Latency,
    ) -> Result<Option<BlockOffset>, OutOfRange> {
        Ok(self.offset_of(occurrence.arrives(behind)?))
    }

    #[must_use]
    pub fn offset_of(self, frame: RenderFrame) -> Option<BlockOffset> {
        let offset = frame.get().checked_sub(self.start.get())?;
        self.offset(u32::try_from(offset).ok()?)
    }

    #[must_use]
    pub fn offset(self, offset: u32) -> Option<BlockOffset> {
        (offset < self.len).then_some(BlockOffset(offset))
    }

    /// # Errors
    /// The frame does not fit, which needs an offset from a longer block.
    pub fn frame_at(self, offset: BlockOffset) -> Result<RenderFrame, OutOfRange> {
        self.start.later_by(Latency::new(offset.0))
    }

    /// Two adjacent blocks, the first `at` frames long. `None` if either is empty.
    #[must_use]
    pub fn split(self, at: u32) -> Option<(Self, Self)> {
        let rest = self.len.checked_sub(at)?;
        let middle = self.start.later_by(Latency::new(at)).ok()?;
        Some((
            Self::new(self.start, at).ok()?,
            Self::new(middle, rest).ok()?,
        ))
    }
}

impl BlockOffset {
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }

    /// This offset counted from `earlier`, for a block cut there.
    #[must_use]
    pub fn since(self, earlier: Self) -> Option<Self> {
        self.0.checked_sub(earlier.0).map(Self)
    }
}
