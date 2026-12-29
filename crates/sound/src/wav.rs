//! WAV files. Whatever a file says of itself is checked before anything is done with it.

use std::{
    io::{self, Cursor, ErrorKind, Seek, SeekFrom, Write},
    ops::Range,
};

use crate::{Frame, LONGEST, Recording, SoundError, Source};

/// How one sample is written.
#[derive(Clone, Copy)]
enum Kind {
    Byte,
    Short,
    Medium,
    Long,
    Float,
    Double,
}

impl Kind {
    const fn bytes(self) -> usize {
        match self {
            Self::Byte => 1,
            Self::Short => 2,
            Self::Medium => 3,
            Self::Long | Self::Float => 4,
            Self::Double => 8,
        }
    }

    /// Full scale is 1.
    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "24 bits fit exactly, and nobody hears the rest"
    )]
    fn sample(self, bytes: &[u8]) -> f32 {
        let value = match (self, bytes) {
            (Self::Byte, &[a]) => (f32::from(a) - 128.0) / 128.0,
            (Self::Short, &[a, b]) => f32::from(i16::from_le_bytes([a, b])) / 32_768.0,
            (Self::Medium, &[a, b, c]) => {
                (i32::from_le_bytes([0, a, b, c]) >> 8) as f32 / 8_388_608.0
            }
            (Self::Long, &[a, b, c, d]) => {
                i32::from_le_bytes([a, b, c, d]) as f32 / 2_147_483_648.0
            }
            (Self::Float, &[a, b, c, d]) => f32::from_le_bytes([a, b, c, d]),
            (Self::Double, bytes) => bytes
                .try_into()
                .map_or(0.0, |bytes| f64::from_le_bytes(bytes) as f32),
            _ => 0.0,
        };
        // One that isn't a number would silence everything after it.
        if value.is_finite() { value } else { 0.0 }
    }
}

/// What follows the short number of a kind of sample in its long name.
const REST: [u8; 14] = [0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71];

#[derive(Clone, Copy)]
struct Format {
    kind: Kind,
    channels: u16,
    rate: u32,
}

fn number<const COUNT: usize>(bytes: &[u8], at: usize) -> Option<[u8; COUNT]> {
    bytes.get(at..at.checked_add(COUNT)?)?.try_into().ok()
}

fn short(bytes: &[u8], at: usize) -> Option<u16> {
    number(bytes, at).map(u16::from_le_bytes)
}

fn long(bytes: &[u8], at: usize) -> Option<u32> {
    number(bytes, at).map(u32::from_le_bytes)
}

impl Format {
    fn read(chunk: &[u8]) -> Result<Self, SoundError> {
        let field = |at| short(chunk, at).ok_or(SoundError::Broken);
        let (mut tag, channels, bits) = (field(0)?, field(2)?, field(14)?);
        if tag == 0xFFFE {
            // What it really is comes further back. Other names can begin with the same
            // number.
            tag = field(24)?;
            if number(chunk, 26).ok_or(SoundError::Broken)? != REST {
                return Err(SoundError::Packed);
            }
        }
        let kind = match (tag, bits) {
            (1, 8) => Kind::Byte,
            (1, 16) => Kind::Short,
            (1, 24) => Kind::Medium,
            (1, 32) => Kind::Long,
            (3, 32) => Kind::Float,
            (3, 64) => Kind::Double,
            _ => return Err(SoundError::Packed),
        };
        let rate = long(chunk, 4).ok_or(SoundError::Broken)?;
        if !(1..=2).contains(&channels) {
            return Err(SoundError::Channels(channels));
        }
        if usize::from(field(12)?) != kind.bytes() * usize::from(channels) || rate == 0 {
            return Err(SoundError::Broken);
        }
        Ok(Self {
            kind,
            channels,
            rate,
        })
    }

    /// How many bytes a frame has.
    const fn each(self) -> u64 {
        self.kind.bytes() as u64 * self.channels as u64
    }

    fn frames(self, bytes: &[u8]) -> Vec<Frame> {
        let (one, sides) = (self.kind.bytes(), usize::from(self.channels));
        let frame = |frame: &[u8]| -> Frame {
            let left = self.kind.sample(&frame[..one]);
            let right = if sides == 1 {
                left
            } else {
                self.kind.sample(&frame[one..])
            };
            [left, right]
        };
        bytes.chunks_exact(one * sides).map(frame).collect()
    }
}

/// Where the sound is in a file, and how it is written there.
#[derive(Clone, Copy)]
pub(crate) struct Layout {
    format: Format,
    /// The first byte of the sound.
    from: u64,
    pub(crate) frames: u64,
}

/// More parts than this are no recording. Going from one to the next could take for ever.
const PARTS: u32 = 1 << 16;

/// So much of what is written of a format counts.
const DESCRIBED: usize = 40;

/// As much as there is from a byte on, up to the length of `into`.
fn some(file: &mut impl Source, at: u64, into: &mut [u8]) -> Result<usize, SoundError> {
    let failed = |error: io::Error| SoundError::Unreadable(error.kind());
    file.seek(SeekFrom::Start(at)).map_err(failed)?;
    let mut done = 0;
    while done < into.len() {
        match file.read(&mut into[done..]) {
            Ok(0) => break,
            Ok(count) => done += count,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(failed(error)),
        }
    }
    Ok(done)
}

impl Layout {
    /// Look for the sound in a file that is so many bytes long. Only what the file says of
    /// itself is read.
    pub(crate) fn find(file: &mut impl Source, length: u64) -> Result<Self, SoundError> {
        let mut head = [0; 12];
        let read = some(file, 0, &mut head)?;
        if head.get(..4) != Some(b"RIFF") || head.get(8..read) != Some(b"WAVE") {
            return Err(SoundError::NotASound);
        }
        let said = u64::from(long(&head, 4).unwrap_or(0));
        let is_whole = said + 8 == length;
        let (mut at, mut format) = (12, None);
        for _ in 0..PARTS {
            let mut head = [0; 8];
            if some(file, at, &mut head)? < head.len() {
                break;
            }
            let (name, said) = (&head[..4], long(&head, 4).map_or(0, u64::from));
            let from = at + 8;
            // A recorder that was cut off never wrote how much there is, or wrote nothing.
            // Then the length of the whole is wrong as well.
            let is_cut_off = name == b"data" && said == 0 && !is_whole;
            let said = if is_cut_off { length } else { said };
            let to = from.saturating_add(said).min(length);
            let count = to.saturating_sub(from);
            match (name, format) {
                (b"fmt ", _) => {
                    let mut chunk = [0; DESCRIBED];
                    let room =
                        usize::try_from(count).map_or(DESCRIBED, |count| count.min(DESCRIBED));
                    let read = some(file, from, &mut chunk[..room])?;
                    format = Some(Format::read(&chunk[..read])?);
                }
                (b"data", Some(format)) => return Self::of(format, from, count),
                (b"data", None) => return Err(SoundError::Broken),
                _ => {}
            }
            // Every chunk begins on an even byte.
            at = to.saturating_add(said % 2);
        }
        Err(SoundError::Broken)
    }

    fn of(format: Format, from: u64, bytes: u64) -> Result<Self, SoundError> {
        let frames = bytes / format.each();
        if frames == 0 {
            return Err(SoundError::Empty);
        }
        Ok(Self {
            format,
            from,
            frames,
        })
    }

    pub(crate) const fn rate(&self) -> u32 {
        self.format.rate
    }

    pub(crate) const fn channels(&self) -> u16 {
        self.format.channels
    }

    fn bytes(&self, frames: u64) -> Result<usize, SoundError> {
        frames
            .checked_mul(self.format.each())
            .and_then(|n| usize::try_from(n).ok())
            .ok_or(SoundError::Broken)
    }

    /// Exactly these frames. They have to be in it.
    pub(crate) fn read(
        &self,
        file: &mut impl Source,
        frames: Range<u64>,
    ) -> Result<Vec<Frame>, SoundError> {
        let each = self.format.each();
        let count = frames.end.saturating_sub(frames.start);
        let mut bytes = vec![0; self.bytes(count)?];
        if some(file, self.from + frames.start * each, &mut bytes)? < bytes.len() {
            return Err(SoundError::Broken);
        }
        Ok(self.format.frames(&bytes))
    }
}

pub(crate) fn read(file: &[u8]) -> Result<Recording, SoundError> {
    let layout = Layout::find(&mut Cursor::new(file), file.len() as u64)?;
    if layout.frames > u64::from(layout.rate()) * u64::from(LONGEST) {
        return Err(SoundError::TooLong);
    }
    // The file is already in memory. Borrow only the whole frames in the data chunk.
    let from = usize::try_from(layout.from).map_err(|_| SoundError::Broken)?;
    let length = layout.bytes(layout.frames)?;
    let data = file
        .get(from..)
        .and_then(|rest| rest.get(..length))
        .ok_or(SoundError::Broken)?;
    Ok(Recording {
        rate: layout.rate(),
        channels: layout.channels(),
        frames: layout.format.frames(data),
    })
}

/// What comes before the sound itself, if there are so many bytes of that.
fn head(rate: u32, channels: u16, bytes: u64) -> [u8; HEAD] {
    let bytes = u32::try_from(bytes).unwrap_or(u32::MAX).min(u32::MAX - 36);
    let each = channels.saturating_mul(4);
    let mut head = [0; HEAD];
    let mut put = |at: usize, field: &[u8]| head[at..at + field.len()].copy_from_slice(field);
    put(0, b"RIFF");
    put(4, &(bytes + 36).to_le_bytes());
    put(8, b"WAVEfmt ");
    put(16, &16_u32.to_le_bytes());
    put(20, &3_u16.to_le_bytes());
    put(22, &channels.to_le_bytes());
    put(24, &rate.to_le_bytes());
    put(28, &rate.saturating_mul(each.into()).to_le_bytes());
    put(32, &each.to_le_bytes());
    put(34, &32_u16.to_le_bytes());
    put(36, b"data");
    put(40, &bytes.to_le_bytes());
    head
}

/// How long that is.
pub const HEAD: usize = 44;

/// A WAV file with both sides in 32-bit floating point, which is how we have them.
#[must_use]
pub fn write(rate: u32, frames: &[Frame]) -> Vec<u8> {
    let bytes = frames.len().saturating_mul(8);
    let mut file = Vec::with_capacity(bytes + HEAD);
    file.extend(head(rate, 2, bytes as u64));
    for side in frames.iter().flatten() {
        file.extend(side.to_le_bytes());
    }
    file
}

/// A WAV file that grows, in 32-bit floating point.
#[derive(Debug)]
pub struct Writer<File> {
    file: File,
    rate: u32,
    channels: u16,
    /// Bytes of sound so far.
    bytes: u64,
    /// What is about to be written.
    some: Vec<u8>,
}

impl<File: Write + Seek> Writer<File> {
    /// # Errors
    /// It can't be written.
    pub fn new(mut file: File, rate: u32, channels: u16) -> io::Result<Self> {
        file.write_all(&head(rate, channels, 0))?;
        Ok(Self {
            file,
            rate,
            channels,
            bytes: 0,
            some: vec![],
        })
    }

    /// Add some samples, one channel after the other for each frame.
    ///
    /// # Errors
    /// It can't be written.
    pub fn write(&mut self, samples: &[f32]) -> io::Result<()> {
        self.write_samples(samples.iter().copied())
    }

    /// Add one finite block in channel order. Its bytes are buffered for one write.
    ///
    /// # Errors
    /// The initial buffer can't be reserved or the block can't be written.
    pub fn write_samples(&mut self, samples: impl Iterator<Item = f32>) -> io::Result<()> {
        self.some.clear();
        let bytes = samples.size_hint().0.saturating_mul(4);
        self.some.try_reserve(bytes).map_err(io::Error::other)?;
        samples.for_each(|sample| self.some.extend_from_slice(&sample.to_le_bytes()));
        self.file.write_all(&self.some)?;
        self.bytes += self.some.len() as u64;
        Ok(())
    }

    /// Have the file say how much there is in it. One that never does can still be read.
    ///
    /// # Errors
    /// It can't be written.
    pub fn settle(&mut self) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(0))?;
        self.file
            .write_all(&head(self.rate, self.channels, self.bytes))?;
        self.file.seek(SeekFrom::End(0))?;
        self.file.flush()
    }

    /// How many frames are in it.
    #[must_use]
    pub fn frames(&self) -> u64 {
        self.bytes / 4 / u64::from(self.channels.max(1))
    }

    pub const fn get(&self) -> &File {
        &self.file
    }
}
