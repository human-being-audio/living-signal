use std::{
    error::Error,
    fmt,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use cpal::{
    BufferSize, ErrorKind, SampleFormat, StreamConfig, SupportedBufferSize,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};

use crate::{
    Frame, Meter, Report, guard,
    latency::{Direction, Way},
    outputs::{channels, find},
};

/// Default request, if the device allows it. At 48 kHz this takes 5.3 ms.
pub(crate) const FRAMES: u32 = 256;

/// The most frames filled at once. A longer request is filled in parts.
const LONGEST: usize = 1_024;

/// The same request through all pieces of a hardware callback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub began: Instant,
    pub frames: usize,
    /// Location of this piece, in frames from the start.
    pub offset: usize,
    /// When frame zero is heard, in nanoseconds on the input
    /// clock. Zero if the time is unknown.
    pub heard: u64,
}

/// Why there is no sound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostError {
    NoOutput,
    /// The output isn't there any more.
    Gone,
    /// The input isn't there any more.
    NoInput,
    /// The device wants samples in a form we don't write yet.
    Format(String),
    /// The sound goes somewhere else now, or at another sample rate.
    Changed,
    Device(String),
    Input(String),
}

impl fmt::Display for HostError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoOutput => f.write_str("there is no sound output"),
            Self::Gone => f.write_str("the output isn't there any more"),
            Self::NoInput => f.write_str("the input isn't there any more"),
            Self::Format(format) => write!(f, "the sound card wants {format} samples"),
            Self::Changed => f.write_str("the sound output has changed, so play again"),
            Self::Device(reason) => write!(f, "the sound card failed: {reason}"),
            Self::Input(reason) => write!(f, "the input failed: {reason}"),
        }
    }
}

impl Error for HostError {}

impl From<cpal::Error> for HostError {
    fn from(error: cpal::Error) -> Self {
        Self::Device(error.to_string())
    }
}

/// What went wrong with an output.
fn trouble(error: cpal::Error) -> HostError {
    match error.kind() {
        ErrorKind::DeviceNotAvailable => HostError::Gone,
        ErrorKind::DeviceChanged => HostError::Changed,
        _ => error.into(),
    }
}

/// A sound output, not playing yet.
pub struct Output {
    device: cpal::Device,
    config: StreamConfig,
    /// The left one of the two channels that are heard.
    first: usize,
}

impl fmt::Debug for Output {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Output")
            .field("config", &self.config)
            .field("first", &self.first)
            .finish_non_exhaustive()
    }
}

/// Sound that is playing. It stops when this is dropped.
pub struct Playing {
    stream: cpal::Stream,
    meter: Arc<Meter>,
    failed: Arc<OnceLock<HostError>>,
}

impl fmt::Debug for Playing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Playing")
            .field("meter", &self.meter)
            .finish_non_exhaustive()
    }
}

/// Ask both sides of a device for the same buffer. On Core Audio this sets a
/// property of the device itself. Without a known range, use its default.
pub(crate) fn configure(
    supported: cpal::SupportedStreamConfig,
    frames: u32,
) -> Result<StreamConfig, HostError> {
    if supported.sample_format() != SampleFormat::F32 {
        return Err(HostError::Format(supported.sample_format().to_string()));
    }
    let mut config = supported.config();
    if let SupportedBufferSize::Range { min, max } = *supported.buffer_size()
        && min <= max
    {
        config.buffer_size = BufferSize::Fixed(frames.clamp(min, max));
    }
    Ok(config)
}

impl Output {
    /// The output the user has chosen for the whole computer.
    ///
    /// # Errors
    /// There is none, or it cannot be used.
    pub fn chosen() -> Result<Self, HostError> {
        Self::with_buffer(FRAMES)
    }

    /// The chosen output, asking for this many frames at a time. The device
    /// can return another size, and it can vary from one callback to the next.
    ///
    /// # Errors
    /// As for [`Self::chosen`].
    pub fn with_buffer(frames: u32) -> Result<Self, HostError> {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or(HostError::NoOutput)?;
        let config = configure(device.default_output_config()?, frames)?;
        Ok(Self {
            device,
            config,
            first: 0,
        })
    }

    /// One output, whatever the computer has chosen, and the pair of its channels
    /// that begins with `first`, counted from 0. It stays on this one, and stops if
    /// that goes away.
    ///
    /// # Errors
    /// It isn't there, has no such channel or cannot be used.
    pub fn on(id: &str, first: u16, frames: u32) -> Result<Self, HostError> {
        let device = find(id).ok_or(HostError::Gone)?;
        let usual = device.default_output_config().map_err(trouble)?;
        let mut config = configure(usual, frames)?;
        config.channels = channels(&device, config.channels);
        if first >= config.channels {
            return Err(HostError::Gone);
        }
        Ok(Self {
            device,
            config,
            first: first.into(),
        })
    }

    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        self.config.sample_rate
    }

    #[must_use]
    pub fn name(&self) -> String {
        self.device.to_string()
    }

    /// Start playing. `fill` runs on the audio thread, so it must not allocate,
    /// lock or exceed the request's wait limit. Every piece gets the
    /// time and size of the whole request. A channel with
    /// none beside it plays both sides together, and all others are silent.
    ///
    /// # Errors
    /// The device would not start.
    pub fn play(
        self,
        mut fill: impl FnMut(&mut [Frame], Request) + Send + 'static,
    ) -> Result<Playing, HostError> {
        let (meter, failed) = (Arc::<Meter>::default(), Arc::<OnceLock<_>>::default());
        let (channels, rate) = (usize::from(self.config.channels), self.config.sample_rate);
        let first = self.first;
        let mut sound = vec![[0.0; 2]; LONGEST].into_boxed_slice();
        let metered = meter.clone();
        let device = self.device.id();
        let device = device.map_or(String::new(), |id| id.id().to_owned());
        let way = Way::of(&device, Direction::Out, rate);
        let callback = move |out: &mut [f32], info: &cpal::OutputCallbackInfo| {
            let began = Instant::now();
            let mut caught = crate::Caught::default();
            let stamp = info.timestamp();
            let heard = way.out(stamp.callback, stamp.playback);
            let (allowed, buffers) = parts(out, channels, rate, &metered, began, heard);
            for (part, request) in buffers {
                let sound = &mut sound[..part.len() / channels];
                fill(sound, request);
                let here = guard(sound);
                caught.over += here.over;
                caught.nonsense += here.nonsense;
                for (out, frame) in part.chunks_mut(channels).zip(sound) {
                    spread(*frame, first, out);
                }
            }
            metered.record(began.elapsed(), allowed, caught);
        };
        let (metered, failure) = (meter.clone(), failed.clone());
        let troubled = move |error: cpal::Error| {
            if error.kind() == ErrorKind::Xrun {
                metered.dropout();
            } else {
                let _first = failure.set(trouble(error));
            }
        };
        let stream = self
            .device
            .build_output_stream(self.config, callback, troubled, None)
            .map_err(trouble)?;
        stream.play().map_err(trouble)?;
        Ok(Playing {
            stream,
            meter,
            failed,
        })
    }
}

/// One deadline and one measurement for the whole hardware request.
fn parts<'a>(
    out: &'a mut [f32],
    channels: usize,
    rate: u32,
    meter: &Meter,
    began: Instant,
    heard: u64,
) -> (Duration, impl Iterator<Item = (&'a mut [f32], Request)>) {
    let frames = out.len() / channels;
    meter.requested(frames);
    let count = u64::try_from(frames).unwrap_or(u64::MAX);
    let allowed = Duration::from_nanos(count.saturating_mul(1_000_000_000) / u64::from(rate));
    let parts = out.chunks_mut(LONGEST * channels).enumerate();
    let parts = parts.map(move |(index, part)| {
        let offset = index * LONGEST;
        (
            part,
            Request {
                began,
                frames,
                offset,
                heard,
            },
        )
    });
    (allowed, parts)
}

/// One frame on two of however many channels there are, and silence on the others.
fn spread([left, right]: Frame, first: usize, out: &mut [f32]) {
    out.fill(0.0);
    match out.get_mut(first..) {
        Some([both]) => *both = f32::midpoint(left, right),
        Some([first, second, ..]) => (*first, *second) = (left, right),
        Some([]) | None => {}
    }
}

impl Playing {
    /// Read the output's measurements from elsewhere, even while it sleeps.
    #[must_use]
    pub fn meter(&self) -> Arc<Meter> {
        Arc::clone(&self.meter)
    }

    #[must_use]
    pub fn report(&self) -> Report {
        self.meter.report()
    }

    /// Why the device stopped, if it has.
    #[must_use]
    pub fn failed(&self) -> Option<HostError> {
        self.failed.get().cloned()
    }

    /// How many frames the device takes at a time.
    ///
    /// # Errors
    /// The device does not say.
    pub fn frames(&self) -> Result<u32, HostError> {
        Ok(self.stream.buffer_size()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_directions_ask_within_the_devices_range_or_leave_it_alone() {
        let config = |buffer, frames| {
            let device = cpal::SupportedStreamConfig::new(4, 44_100, buffer, SampleFormat::F32);
            let requested = configure(device, frames).expect("it accepts floats");
            assert_eq!(requested.channels, 4);
            assert_eq!(requested.sample_rate, 44_100);
            requested.buffer_size
        };
        let range = SupportedBufferSize::Range { min: 96, max: 768 };
        assert_eq!(config(range, FRAMES), BufferSize::Fixed(256));
        assert_eq!(config(range, 64), BufferSize::Fixed(96));
        assert_eq!(config(range, 128), BufferSize::Fixed(128));
        assert_eq!(config(range, 1024), BufferSize::Fixed(768));
        assert_eq!(
            config(SupportedBufferSize::Unknown, 128),
            BufferSize::Default
        );
        let device = cpal::SupportedStreamConfig::new(1, 48_000, range, SampleFormat::I16);
        assert!(matches!(configure(device, 256), Err(HostError::Format(_))));
    }

    #[test]
    fn health_counts_the_whole_request_before_it_is_filled_in_parts() {
        let meter = Meter::default();
        assert_eq!(meter.health(), (0, 0, 0));
        let mut out = vec![0.0; 7_200];
        let began = Instant::now();
        let (time, buffers) = parts(&mut out, 3, 48_000, &meter, began, 77);
        assert_eq!(time, Duration::from_millis(50));
        assert_eq!(meter.health(), (2_400, 0, 0));
        let lengths: Vec<_> = buffers
            .enumerate()
            .map(|(i, (part, request))| {
                let offset = [0, 1_024, 2_048][i];
                assert_eq!(
                    request,
                    Request {
                        began,
                        frames: 2_400,
                        offset,
                        heard: 77
                    }
                );
                part.len()
            })
            .collect();
        assert_eq!(lengths, [3_072, 3_072, 1_056]);
        meter.record(Duration::from_millis(49), time, crate::Caught::default());
        assert_eq!(meter.health(), (2_400, 0, 0));
        let (time, _) = parts(&mut out[..288], 3, 48_000, &meter, began, 0);
        assert_eq!(time, Duration::from_millis(2));
        meter.record(Duration::from_millis(2), time, crate::Caught::default());
        meter.dropout();
        assert_eq!(meter.health(), (96, 1, 1));
        meter.record(Duration::from_millis(11), time, crate::Caught::default());
        assert_eq!(meter.health(), (96, 2, 1));
        assert_eq!(meter.health(), (96, 2, 1));
    }

    #[test]
    fn a_frame_fits_any_number_of_channels() {
        let on = |channels: usize, first: usize| {
            let mut out = vec![9.0; channels];
            spread([0.5, -0.25], first, &mut out);
            out
        };
        assert_eq!(on(1, 0), [0.125]);
        assert_eq!(on(2, 0), [0.5, -0.25]);
        assert_eq!(on(4, 0), [0.5, -0.25, 0.0, 0.0]);
        assert_eq!(on(4, 2), [0.0, 0.0, 0.5, -0.25]);
        assert_eq!(on(6, 2), [0.0, 0.0, 0.5, -0.25, 0.0, 0.0]);
        // The last one of an odd number has nobody beside it.
        assert_eq!(on(3, 2), [0.0, 0.0, 0.125]);
        // Nothing is ever heard on a channel that wasn't asked for.
        assert_eq!(on(2, 2), [0.0; 2]);
        assert_eq!(on(2, 7), [0.0; 2]);
        assert_eq!(on(0, 0), [] as [f32; 0]);
    }

    #[test]
    fn a_device_that_is_gone_is_told_from_one_that_failed() {
        let of = |kind| trouble(cpal::Error::new(kind));
        assert_eq!(of(ErrorKind::DeviceNotAvailable), HostError::Gone);
        assert_eq!(of(ErrorKind::DeviceChanged), HostError::Changed);
        let busy = of(ErrorKind::DeviceBusy);
        assert!(matches!(busy, HostError::Device(_)), "{busy:?}");
    }
}
