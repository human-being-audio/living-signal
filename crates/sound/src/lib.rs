//! Sound that comes from a file, which may come from anyone.
//!
//! It is brought to the sample rate that it is played at. After that a frame of it is a
//! frame of the song, and playing it changes nothing. A short one is in memory as a whole.
//! A long one stays in its file, and the parts that are heard are brought in time.

#![forbid(unsafe_code)]

mod attacks;
mod lasting;
mod long;
mod originals;
mod periods;
mod rate;
mod wav;

pub use lasting::make_last;
pub use long::{PAGE, Pages};
pub use originals::Originals;
pub use periods::Periods;

use std::{
    error::Error,
    fmt,
    io::{self, ErrorKind, Read, Seek},
    ops::Range,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use long::{Held, Long};
use sha2::{Digest, Sha256};

pub use rate::{Filter, varispeed};
use wav::Layout;
pub use wav::{HEAD, Writer, write};

/// One moment of sound: left and right.
pub type Frame = [f32; 2];

/// The longest that can be kept in memory as a whole, in seconds.
pub const LONGEST: u32 = 20 * 60;

/// How many frames a sound has at most that is kept there. That is 21.8 seconds at 48 kHz.
pub const SHORT: u64 = 1 << 20;

/// How many frames one step of the overview stands for.
pub const STEP: usize = 256;

/// Why a file can't be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundError {
    NotASound,
    /// It is damaged, or ends before it says what is in it.
    Broken,
    /// It is a WAV file, and what is in it is packed in a way that we don't know.
    Packed,
    Channels(u16),
    /// It can't be brought from this sample rate to the other.
    Rate(u32, u32),
    TooLong,
    Empty,
    /// The file can't be read, or not any more. One that has changed since it was opened
    /// says that its data is invalid.
    Unreadable(ErrorKind),
    /// So many long ones are open that others would have nothing left to open files with.
    TooMany,
}

impl fmt::Display for SoundError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotASound => f.write_str("this is not a WAV file"),
            Self::Broken => f.write_str("the file is damaged"),
            Self::Packed => f.write_str("the sound in it is packed in a way that isn't known here"),
            Self::Channels(count) => write!(f, "it has {count} channels, and 2 is the most"),
            Self::Rate(from, to) => write!(f, "{from} Hz can't be played at {to} Hz"),
            Self::TooLong => f.write_str("it is too long"),
            Self::Empty => f.write_str("there is no sound in it"),
            Self::Unreadable(ErrorKind::InvalidData) => f.write_str("the file has changed since"),
            Self::TooMany => f.write_str("too many long sounds are open at once"),
            Self::Unreadable(why) => write!(f, "the file can't be read: {why}"),
        }
    }
}

impl Error for SoundError {}

/// How long somebody can wait for a part of a long sound that isn't in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Patience {
    /// Not at all, because somebody hears it now. What isn't there is silent, and counted.
    None,
    /// Not at all, because it is only looked at. What isn't there is silent.
    Glance,
    /// For a moment, before anybody hears it.
    Brief,
    /// For as long as it takes.
    Endless,
}

/// A file that stays open.
pub trait Source: Read + Seek {}

impl<File: Read + Seek + ?Sized> Source for File {}

/// What a file holds, as it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Recording {
    pub rate: u32,
    /// 1 or 2. Both sides are the same if it is 1.
    pub channels: u16,
    pub frames: Vec<Frame>,
}

impl Recording {
    /// Read a WAV file.
    ///
    /// # Errors
    /// It isn't one, or not one that we can use.
    pub fn read(file: &[u8]) -> Result<Self, SoundError> {
        wav::read(file)
    }

    /// Keep the original file frames while preparing playback. On a rate
    /// match the sound already owns them and the second return is empty.
    ///
    /// # Errors
    /// As for [`Self::at`].
    pub fn at_retaining(self, rate: u32) -> Result<(Sound, Option<Self>), SoundError> {
        match rate::converted(&self.frames, self.rate, rate)? {
            Some(pcm) => Ok((Sound::new(rate, pcm), Some(self))),
            None => Ok((Sound::new(rate, self.frames), None)),
        }
    }

    /// The same sound at another rate. It is the same to the bit if that is its own.
    ///
    /// # Errors
    /// Either rate is zero or the two have too little in common.
    pub fn at(self, rate: u32) -> Result<Sound, SoundError> {
        let frames = rate::convert(self.frames, self.rate, rate)?;
        Ok(Sound::new(rate, frames))
    }
}

/// What a WAV file says of itself, which is all that is read of it for this.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct About {
    pub rate: u32,
    /// 1 or 2.
    pub channels: u16,
    pub frames: u64,
}

impl About {
    /// Of a file that is so many bytes long.
    ///
    /// # Errors
    /// The same as for [`Recording::read`].
    pub fn of(file: &mut impl Source, length: u64) -> Result<Self, SoundError> {
        let layout = Layout::find(file, length)?;
        Ok(Self {
            rate: layout.rate(),
            channels: layout.channels(),
            frames: layout.frames,
        })
    }

    /// Whether it is kept in memory as a whole when it is played at this rate.
    #[must_use]
    pub fn is_short(self, rate: u32) -> bool {
        let most = self.rate.max(rate);
        self.frames.saturating_mul(most.into()) <= SHORT * u64::from(self.rate)
    }
}

/// What tells a file from every other, whatever it is called.
#[must_use]
pub fn hash(file: &[u8]) -> String {
    digits(&Sha256::digest(file))
}

/// The same without having all of it at once.
///
/// # Errors
/// It can't be read.
pub fn hash_of(mut file: impl Read) -> io::Result<String> {
    let (mut hash, mut some) = (Sha256::new(), vec![0; 1 << 16]);
    loop {
        match file.read(&mut some) {
            Ok(0) => return Ok(digits(&hash.finalize())),
            Ok(length) => hash.update(&some[..length]),
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

fn digits(hash: &[u8]) -> String {
    const DIGITS: [char; 16] = [
        '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f',
    ];
    let digit = |half: u8| DIGITS[usize::from(half & 15)];
    hash.iter()
        .flat_map(|&byte| [digit(byte >> 4), digit(byte)])
        .collect()
}

/// A sound that is ready to be played. A copy costs nothing.
#[derive(Clone)]
pub struct Sound(Body, Original);

#[derive(Clone)]
enum Body {
    Whole(Arc<Inside>),
    Long(Arc<Long>),
}

#[derive(Clone)]
enum Original {
    OwnRate,
    Attached(Arc<Sound>),
    PlaybackOnly,
}

/// How many there have been.
static COUNT: AtomicU64 = AtomicU64::new(0);

struct Inside {
    id: u64,
    rate: u32,
    frames: Box<[Frame]>,
    resample: bool,
    /// The lowest and the highest of every step.
    peaks: Box<[[f32; 2]]>,
    /// Physical indices for forward and reversed listening, respectively.
    attacks: [Box<[usize]>; 2],
    // Released after the PCM and its indexes, even when somebody has
    // cloned only the original and discarded the playback view.
    _claim: Option<Arc<originals::Claim>>,
}

fn peak(frames: &[Frame]) -> [f32; 2] {
    let sides = frames.iter().flatten().copied();
    let ends = |[low, high]: [f32; 2], side: f32| [low.min(side), high.max(side)];
    sides.fold([0.0; 2], ends)
}

impl fmt::Debug for Sound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sound")
            .field("rate", &self.rate())
            .field("frames", &self.length())
            .finish_non_exhaustive()
    }
}

impl PartialEq for Sound {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}

impl Sound {
    /// What tells it from every other for as long as the program runs. Its copies have the
    /// same.
    #[must_use]
    pub fn id(&self) -> u64 {
        match &self.0 {
            Body::Whole(sound) => sound.id,
            Body::Long(sound) => sound.id,
        }
    }

    #[must_use]
    pub fn new(rate: u32, frames: Vec<Frame>) -> Self {
        Self::from_frames(rate, frames, None)
    }

    fn from_frames(rate: u32, frames: Vec<Frame>, claim: Option<Arc<originals::Claim>>) -> Self {
        // A fast or reversed read can touch the whole original.
        // Check headroom once while scanning its overview.
        let mut resample =
            !frames.is_empty() && frames.len() as u64 <= u64::from(LONGEST) * u64::from(rate);
        let peaks = frames
            .chunks(STEP)
            .map(|chunk| {
                resample = resample && chunk.iter().flatten().all(|v| v.abs() <= f32::MAX / 16.0);
                peak(chunk)
            })
            .collect();
        let attacks = [false, true].map(|reverse| attacks::find(rate, frames.as_slice(), reverse));
        let inside = Inside {
            id: COUNT.fetch_add(1, Ordering::Relaxed),
            rate,
            frames: frames.into(),
            resample,
            peaks,
            attacks,
            _claim: claim,
        };
        Self(Body::Whole(Arc::new(inside)), Original::OwnRate)
    }

    /// A sound that stays in its file, which is so many bytes long. Read the
    /// sound in both directions and keep the file open. Parts of it are in
    /// `pages` when somebody needs them.
    /// It has its original as well.
    ///
    /// # Errors
    /// The same as for [`Recording::read`] and [`Recording::at`]. No more than
    /// [`Pages::FILES`] can be open.
    pub fn long(
        mut file: Box<dyn Source + Send>,
        length: u64,
        rate: u32,
        pages: &Pages,
    ) -> Result<Self, SoundError> {
        let claim = pages.claim()?;
        let layout = Layout::find(&mut file, length)?;
        let held = Arc::new(Held::new((file, claim), layout)?);
        let at = |rate| {
            let id = COUNT.fetch_add(1, Ordering::Relaxed);
            let long = Long::new(id, &held, rate, pages)?;
            Ok(Self(Body::Long(long), Original::OwnRate))
        };
        let sound: Self = at(rate)?;
        if rate == layout.rate() {
            Ok(sound)
        } else {
            Ok(sound.with_original(at(layout.rate())?))
        }
    }

    /// Attach the verified physical source without replacing the playback
    /// buffer or its identity. At most one level can ever be attached.
    #[must_use]
    pub fn with_original(mut self, original: Self) -> Self {
        self.1 = if self.rate() == original.rate() {
            Original::OwnRate
        } else {
            Original::Attached(Arc::new(Self(original.0, Original::OwnRate)))
        };
        self
    }

    /// Keep the ordinary reading without holding an extra physical source.
    /// This also marks an original that the file library could not prepare.
    #[must_use]
    pub fn playback_only(&self) -> Self {
        Self(self.0.clone(), Original::PlaybackOnly)
    }

    /// The library explicitly withheld the original. This differs from
    /// supplying a recording with an incompatible rate or interval.
    #[must_use]
    pub const fn is_playback_only(&self) -> bool {
        matches!(self.1, Original::PlaybackOnly)
    }

    /// The source at the file's own rate, if it is available. When that
    /// rate is already playing, use the very same frames and indexes.
    #[must_use]
    pub fn original(&self, input_rate: u32) -> Option<&Self> {
        if self.is_playback_only() {
            return None;
        }
        if self.rate() == input_rate {
            return Some(self);
        }
        match &self.1 {
            Original::Attached(source) if source.rate() == input_rate => Some(source),
            _ => None,
        }
    }

    #[must_use]
    pub fn rate(&self) -> u32 {
        match &self.0 {
            Body::Whole(sound) => sound.rate,
            Body::Long(sound) => sound.rate,
        }
    }

    /// How many frames it has.
    #[must_use]
    pub fn length(&self) -> usize {
        match &self.0 {
            Body::Whole(sound) => sound.frames.len(),
            Body::Long(sound) => sound.length,
        }
    }

    /// All of it, unless it is a long one.
    #[must_use]
    pub fn whole(&self) -> Option<&[Frame]> {
        match &self.0 {
            Body::Whole(sound) => Some(&sound.frames),
            Body::Long(_) => None,
        }
    }

    /// Fill `out` with the frames from one on. After the end there is silence, and so there
    /// is where a part of a long one isn't in memory and `who` can't wait for it.
    ///
    /// With [`Patience::None`] this never waits, and doesn't take or return any memory.
    pub fn read(&self, from: usize, out: &mut [Frame], who: Patience) {
        let left = self.length().saturating_sub(from);
        let (heard, rest) = out.split_at_mut(left.min(out.len()));
        rest.fill([0.0; 2]);
        if heard.is_empty() {
            return;
        }
        match &self.0 {
            Body::Whole(sound) => heard.copy_from_slice(&sound.frames[from..][..heard.len()]),
            Body::Long(sound) => sound.read(from, heard, who),
        }
    }

    /// Somebody hears it from a frame on, now or in a moment. This only makes a note of it,
    /// so it never waits.
    pub fn want(&self, from: usize, backwards: bool) {
        if let Body::Long(sound) = &self.0 {
            sound.want(from, backwards);
        }
    }

    /// The same for somebody who isn't on the audio thread, and has the disk begin now.
    pub fn want_now(&self, from: usize, backwards: bool) {
        if let Body::Long(sound) = &self.0 {
            sound.want_now(from, backwards);
        }
    }

    /// Whether all of these frames are in memory. If not, they are brought once nothing
    /// that is heard needs the disk.
    #[must_use]
    pub fn has(&self, frames: Range<usize>) -> bool {
        match &self.0 {
            Body::Whole(_) => true,
            Body::Long(sound) => sound.has(frames),
        }
    }

    /// How many frames of a long one were not in memory when they were due, since it was
    /// opened. Those of its original count too.
    #[must_use]
    pub fn missed(&self) -> u64 {
        let own = match &self.0 {
            Body::Whole(_) => 0,
            Body::Long(sound) => sound.missed(),
        };
        match &self.1 {
            Original::Attached(original) => own.saturating_add(original.missed()),
            _ => own,
        }
    }

    /// Why the file of a long one can't be read any more.
    #[must_use]
    pub fn trouble(&self) -> Option<SoundError> {
        match &self.0 {
            Body::Whole(_) => None,
            Body::Long(sound) => sound.trouble(),
        }
    }

    /// The whole recording fits the length and headroom of the speed reader.
    #[must_use]
    pub fn can_resample(&self) -> bool {
        match &self.0 {
            Body::Whole(sound) => sound.resample,
            Body::Long(sound) => sound.held.overview.has_headroom,
        }
    }

    /// Likely attacks when played in this direction. Both lists are in
    /// ascending order of physical frame index, at [`Self::rate`]. Those
    /// of a long sound are found at the rate of its file. A reverse attack is the last frame of the new sound
    /// in file order. Looking up either list does no analysis or allocation.
    #[must_use]
    pub fn attacks(&self, reverse: bool) -> &[usize] {
        let attacks = match &self.0 {
            Body::Whole(sound) => &sound.attacks,
            Body::Long(sound) => sound.attacks(),
        };
        &attacks[usize::from(reverse)]
    }

    /// The lowest and the highest between two frames. Silence is always in between. For
    /// more than a few frames that is as near as the overview has it. So it is for any
    /// number of them, where a part of a long one isn't in memory.
    #[must_use]
    pub fn peak(&self, from: usize, to: usize) -> [f32; 2] {
        let sound = match &self.0 {
            Body::Whole(sound) => sound,
            Body::Long(sound) => return sound.peak(from, to),
        };
        if to.saturating_sub(from) < STEP {
            let frames = &sound.frames;
            let to = to.min(frames.len());
            return peak(&frames[from.min(to)..to]);
        }
        let peaks = &sound.peaks;
        let first = (from / STEP).min(peaks.len());
        let last = to.div_ceil(STEP).clamp(first, peaks.len());
        let ends = |[low, high]: [f32; 2], [lower, higher]: &[f32; 2]| {
            [low.min(*lower), high.max(*higher)]
        };
        peaks[first..last].iter().fold([0.0; 2], ends)
    }
}
