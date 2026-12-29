//! What is on the disk, and how a clip gets its sound from it.

use std::{
    error::Error,
    ffi::OsString,
    fmt,
    fs::{self, File},
    io::{self, BufWriter, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use sound::{Filter, Frame, HEAD, Writer};

use crate::{Curve, Gap, Gaps, Lost, Moment, private};

/// So many seconds more are kept on either side, for a clip that is pulled longer.
const MORE: u32 = 2;

/// How many frames are made at a time.
const SOME: i64 = 8_192;

/// Where the moments of a tape are.
pub(crate) fn beside(path: &Path) -> PathBuf {
    let mut name = OsString::from(path);
    name.push(".moments");
    name.into()
}

/// Why there is no sound for a clip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TapeError {
    File(String),
    /// Nothing was heard while it ran, or nothing came in.
    Empty,
}

impl fmt::Display for TapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(why) => write!(f, "the recording can't be used: {why}"),
            Self::Empty => f.write_str("nothing was recorded"),
        }
    }
}

impl Error for TapeError {}

impl From<io::Error> for TapeError {
    fn from(error: io::Error) -> Self {
        Self::File(error.to_string())
    }
}

/// The song from one frame on, for as long as what is heard goes on without a jump.
#[derive(Debug)]
struct Stretch {
    from: i64,
    nanos: Curve,
}

/// A recording as it came in. It can still be going on.
#[derive(Debug)]
pub struct Tape {
    path: PathBuf,
    rate: u32,
    channels: u16,
    /// How many frames came in, as far as is known.
    frames: i64,
    /// How many of them the file still has.
    left: i64,
    came: Vec<Moment>,
    heard: Vec<Moment>,
    gaps: Gaps,
}

/// A file that was made for a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Made {
    /// The frame of the song that was heard with its first one.
    pub first: i64,
    pub frames: u64,
    pub channels: u16,
    /// It has what came in, to the bit.
    pub is_untouched: bool,
    /// How far ahead of it the tape is then.
    ahead: Option<i64>,
}

impl Tape {
    /// Have a look at what was recorded, also by a program that stopped in the middle.
    ///
    /// # Errors
    /// It isn't there, or it isn't a tape.
    pub fn open(path: &Path) -> Result<Self, TapeError> {
        let mut file = File::open(path)?;
        let mut head = [0; HEAD];
        file.read_exact(&mut head)?;
        let channels = u16::from_le_bytes([head[22], head[23]]);
        let rate = u32::from_le_bytes([head[24], head[25], head[26], head[27]]);
        if !head.starts_with(b"RIFF") || !(1..=2).contains(&channels) || rate == 0 {
            return Err(TapeError::File("it is damaged".into()));
        }
        // Every frame is in the file before a moment after it is. A tape can still go on, so
        // the moments have to be read first. Otherwise it could look too short for them.
        let moments = fs::read(beside(path))?;
        // What the file says of itself can be older than what is in it.
        let bytes = file.metadata()?.len().saturating_sub(HEAD as u64);
        let left = i64::try_from(bytes / 4 / u64::from(channels)).unwrap_or(i64::MAX);
        let (mut came, mut played) = (vec![], vec![]);
        let (mut gaps, mut end) = (Gaps::default(), 0);
        for line in String::from_utf8_lossy(&moments).split_inclusive('\n') {
            // The last one can have been cut off, in the middle of a number.
            let Some(line) = line.strip_suffix('\n') else {
                break;
            };
            let mut words = line.split(' ');
            let what = words.next();
            let mut number = || words.next()?.parse::<i64>().ok();
            let (Some(frame), Some(other)) = (number(), number()) else {
                continue;
            };
            let moment = Moment {
                frame,
                nanos: other,
            };
            match what {
                Some("in") => came.push(moment),
                Some("out") => played.push(moment),
                Some("lost") => {
                    // They are in order, and none goes on after the tape.
                    let until = frame.saturating_add(other).min(left);
                    if end <= frame && frame < until {
                        let frames = until.abs_diff(frame);
                        gaps.add(Gap {
                            first: frame,
                            frames,
                        });
                        end = until;
                    }
                }
                _ => {}
            }
        }
        let began = came.first().ok_or(TapeError::Empty)?.nanos;
        // The disk has lost what came in up to a later moment. That is silent as well.
        let frames = came.iter().map(|moment| moment.frame).fold(left, i64::max);
        if left < frames {
            gaps.add(Gap {
                first: left,
                frames: frames.abs_diff(left),
            });
        }
        for moment in came.iter_mut().chain(&mut played) {
            moment.nanos = moment.nanos.saturating_sub(began);
        }
        Ok(Self {
            path: path.into(),
            rate,
            channels,
            frames,
            left,
            came,
            heard: played,
            gaps,
        })
    }

    /// What never got onto it, in its own frames.
    #[must_use]
    pub const fn gaps(&self) -> &Gaps {
        &self.gaps
    }

    /// What never got onto it while the song was heard from one frame up to another. The
    /// places are in frames of the song, like those of a file that is [made](Self::make) of
    /// the same part. If that has what came in to the bit, it is silent on exactly these.
    ///
    /// # Errors
    /// Nothing was heard.
    pub fn lost(&self, part: (i64, i64), rate: u32) -> Result<Lost, TapeError> {
        let laid = Laid::new(self, rate).ok_or(TapeError::Empty)?;
        let ahead = laid.ahead(part, rate, self.frames);
        Ok(laid.lost(self, part, ahead))
    }

    /// The same for a file that was made of it at this rate. That has a little more on
    /// either side, and can be laid along the song in another way than a longer part.
    ///
    /// # Errors
    /// Nothing was heard.
    pub fn lost_in(&self, made: &Made, rate: u32) -> Result<Lost, TapeError> {
        let laid = Laid::new(self, rate).ok_or(TapeError::Empty)?;
        let end = made.first.saturating_add_unsigned(made.frames);
        Ok(laid.lost(self, (made.first, end), made.ahead))
    }

    /// Take the file and what is beside it off the disk.
    ///
    /// # Errors
    /// One of them stays.
    pub fn forget(path: &Path) -> io::Result<()> {
        for path in [path, &beside(path)] {
            match fs::remove_file(path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    /// A file with what was played while the song was heard from one frame up to another,
    /// and a little more on either side. Its frames are those of the song, at `rate`. It is
    /// only there once it is whole.
    ///
    /// # Errors
    /// Nothing was heard, the name is taken or a file can't be read or written.
    pub fn make(&self, (from, to): (i64, i64), rate: u32, out: &Path) -> Result<Made, TapeError> {
        let laid = Laid::new(self, rate).ok_or(TapeError::Empty)?;
        let part = private::part(out);
        let made = self.fill(&laid, (from, to), rate, private::create(&part)?);
        // Publish the whole file in one step. Even a race for the name must
        // leave an existing file untouched. Both names are in the same folder.
        let made = made.and_then(|made| {
            fs::hard_link(&part, out)?;
            Ok(made)
        });
        let _it_stays = fs::remove_file(&part);
        made
    }

    fn fill(
        &self,
        laid: &Laid,
        (from, to): (i64, i64),
        rate: u32,
        into: File,
    ) -> Result<Made, TapeError> {
        let (first, end) = laid.with_more((from, to), rate, self.frames);
        let untouched = laid.is_straight(first, end);
        let mut sound = Source {
            file: File::open(&self.path)?,
            channels: self.channels.into(),
            frames: self.left,
        };
        let mut file = Writer::new(BufWriter::new(into), rate, self.channels)?;
        let slower = f64::from(rate) / f64::from(self.rate);
        let filter = untouched.is_none().then(|| Filter::new(slower));
        let mut at = first;
        while at < end {
            let next = (at + SOME).min(end);
            let frames = match (&filter, untouched) {
                (Some(filter), _) => laid.play(&mut sound, filter, (at, next))?,
                (None, Some(ahead)) => sound.read(at + ahead, next + ahead)?,
                (None, None) => vec![],
            };
            if self.channels == 2 {
                file.write(frames.as_flattened())?;
            } else {
                file.write_samples(frames.iter().map(|[left, _]| *left))?;
            }
            at = next;
        }
        file.settle()?;
        let frames = file.frames();
        sound::make_last(file.get().get_ref())?;
        Ok(Made {
            first,
            frames,
            channels: self.channels,
            is_untouched: untouched.is_some(),
            ahead: untouched,
        })
    }
}

/// A tape laid along the song.
struct Laid {
    came: Curve,
    stretches: Vec<Stretch>,
    /// Frames of the tape for each of the song, or nearly.
    speed: f64,
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "days of sound fit exactly"
)]
impl Laid {
    fn new(tape: &Tape, rate: u32) -> Option<Self> {
        let jumps = |pair: &[Moment]| {
            let passed = (pair[1].nanos - pair[0].nanos) as f64 * f64::from(rate) / 1e9;
            ((pair[1].frame - pair[0].frame) as f64 - passed).abs() > f64::from(rate) / 1_000.0
        };
        let (mut stretches, mut rest) = (vec![], &tape.heard[..]);
        while let Some(first) = rest.first() {
            // Devices that need another time came in, or the sound card left some out.
            let length = rest
                .windows(2)
                .position(jumps)
                .map_or(rest.len(), |at| at + 1);
            stretches.push(Stretch {
                from: first.frame,
                nanos: Curve::nanos(&rest[..length], rate)?,
            });
            rest = &rest[length..];
        }
        (!stretches.is_empty()).then_some(Self {
            came: Curve::frames(&tape.came, tape.rate)?,
            stretches,
            speed: f64::from(tape.rate) / f64::from(rate),
        })
    }

    /// Where on the tape it is what was played with a frame of the song.
    fn place(&self, frame: i64) -> f64 {
        let after = self
            .stretches
            .iter()
            .rposition(|stretch| stretch.from <= frame);
        self.along(&self.stretches[after.unwrap_or(0)], frame)
    }

    fn along(&self, stretch: &Stretch, frame: i64) -> f64 {
        self.came.at(stretch.nanos.at(frame as f64))
    }

    /// From where to where a file goes that is made for a part of the song.
    fn with_more(&self, (from, to): (i64, i64), rate: u32, frames: i64) -> (i64, i64) {
        let more = i64::from(rate) * i64::from(MORE);
        // What isn't on the tape is only made if the clip needs it.
        let first = self.first_from(from.saturating_sub(more)).min(from);
        let end = self.last_until(to.saturating_add(more), frames).max(to);
        (first, end)
    }

    /// Those parts of a part of the song that the tape has something for, in order. In each
    /// of them the tape goes forward with the song.
    fn parts(&self, (from, to): (i64, i64), frames: i64) -> Vec<(&Stretch, i64, i64)> {
        let (mut parts, mut end) = (vec![], to);
        for (at, stretch) in self.stretches.iter().enumerate().rev() {
            let first = if at == 0 {
                from
            } else {
                stretch.from.max(from)
            };
            if first < end {
                let reaches = |place: f64| {
                    first_from((first, end), |frame| self.along(stretch, frame) >= place)
                };
                parts.push((stretch, reaches(0.0), reaches(frames as f64)));
                end = first;
            }
        }
        parts.retain(|&(_, first, end)| first < end);
        parts.reverse();
        parts
    }

    /// How far ahead the tape is in a file that is made for a part of the song, if that has
    /// what came in.
    fn ahead(&self, part: (i64, i64), rate: u32, frames: i64) -> Option<i64> {
        let parts = self.parts(part, frames);
        let (&(_, from, _), &(_, _, to)) = (parts.first()?, parts.last()?);
        // What has more frames than the tape can't have the same ones.
        if to.abs_diff(from) > frames.unsigned_abs() {
            return None;
        }
        let (first, end) = self.with_more((from, to), rate, frames);
        self.is_straight(first, end)
    }

    fn lost(&self, tape: &Tape, part: (i64, i64), ahead: Option<i64>) -> Lost {
        let mut lost = Lost::default();
        let more_from = tape.gaps.more_from();
        for (stretch, first, end) in self.parts(part, tape.frames) {
            // The frame of the tape that is closest to one of the song.
            let closest = |frame: i64| {
                let place = || self.along(stretch, frame).round() as i64;
                ahead.map_or_else(place, |ahead| frame.saturating_add(ahead))
            };
            let from_place = |place| first_from((first, end), |frame| closest(frame) >= place);
            let until = closest(end - 1);
            let gaps = tape.gaps.places();
            let before = gaps.partition_point(|gap| gap.end() <= closest(first));
            for gap in gaps[before..].iter().take_while(|gap| gap.first <= until) {
                let (first, end) = (from_place(gap.first), from_place(gap.end()));
                let frames = end.abs_diff(first);
                if frames > 0 && !lost.add(Gap { first, frames }) {
                    return lost;
                }
            }
            lost.may_have_more |= more_from.is_some_and(|from| from <= until);
        }
        lost
    }

    /// The first frame of the song from here on that the tape has something for.
    fn first_from(&self, frame: i64) -> i64 {
        let missing = -self.place(frame) / self.speed;
        frame.saturating_add(missing.max(0.0).ceil() as i64)
    }

    fn last_until(&self, frame: i64, frames: i64) -> i64 {
        let over = (self.place(frame) - frames as f64) / self.speed;
        frame.saturating_sub(over.max(0.0).ceil() as i64)
    }

    /// How far ahead the tape is all the way, if that is always the same number of frames.
    fn is_straight(&self, first: i64, end: i64) -> Option<i64> {
        if (self.speed - 1.0).abs() > 0.0 {
            return None;
        }
        let ahead = |frame: i64| self.place(frame) - frame as f64;
        let edges = self
            .stretches
            .iter()
            .flat_map(|stretch| [stretch.from - 1, stretch.from]);
        let edges = edges.filter(|edge| (first..=end).contains(edge));
        let step = usize::try_from(SOME).unwrap_or(1);
        let all = (first..=end)
            .step_by(step)
            .chain(edges)
            .chain([end])
            .map(ahead);
        let (least, most) = all.fold((f64::MAX, f64::MIN), |(least, most), ahead| {
            (least.min(ahead), most.max(ahead))
        });
        // One number is then less than half a frame away from each of them.
        (most - least < 0.5).then(|| f64::midpoint(least, most).round() as i64)
    }

    fn play(
        &self,
        sound: &mut Source,
        filter: &Filter,
        (from, to): (i64, i64),
    ) -> io::Result<Vec<Frame>> {
        let places: Vec<_> = (from..to).map(|frame| self.place(frame)).collect();
        let (least, most) = places
            .iter()
            .fold((f64::MAX, f64::MIN), |(least, most), &place| {
                (least.min(place), most.max(place))
            });
        let reach = i64::try_from(filter.reach()).unwrap_or(0) + 1;
        let first = least.floor() as i64 - reach;
        let near = sound.read(first, most.ceil() as i64 + reach)?;
        let at = |place: &f64| filter.at(&near, place - first as f64);
        Ok(places.iter().map(at).collect())
    }
}

/// The first number from one up to another from which on something is so, or that other one.
fn first_from((mut from, mut to): (i64, i64), is_so: impl Fn(i64) -> bool) -> i64 {
    while from < to {
        let middle = from.saturating_add_unsigned(to.abs_diff(from) / 2);
        if is_so(middle) {
            to = middle;
        } else {
            from = middle + 1;
        }
    }
    from
}

/// The sound of a tape. There is silence where it has none.
struct Source {
    file: File,
    channels: usize,
    frames: i64,
}

impl Source {
    fn read(&mut self, from: i64, to: i64) -> io::Result<Vec<Frame>> {
        let whole = usize::try_from(to - from).unwrap_or(0);
        let (first, end) = (from.clamp(0, self.frames), to.clamp(0, self.frames));
        let each = self.channels * 4;
        let mut bytes = vec![0; usize::try_from(end - first).unwrap_or(0) * each];
        let at = u64::try_from(first).unwrap_or(0) * each as u64 + HEAD as u64;
        self.file.seek(SeekFrom::Start(at))?;
        self.file.read_exact(&mut bytes)?;
        let mut frames = vec![[0.0; 2]; whole];
        let before = usize::try_from(first - from).unwrap_or(0).min(whole);
        for (frame, bytes) in frames[before..].iter_mut().zip(bytes.chunks_exact(each)) {
            let side = |side: usize| {
                let bytes = &bytes[side * 4..][..4];
                let sample = f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                if sample.is_finite() { sample } else { 0.0 }
            };
            *frame = [side(0), side(self.channels - 1)];
        }
        Ok(frames)
    }
}
