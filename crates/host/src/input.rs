//! The computer's inputs for sound: microphones, and whatever is plugged in.

use std::{
    fmt,
    sync::{Arc, OnceLock},
};

use cpal::{
    ErrorKind, SampleFormat,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};

use crate::{
    HostError,
    latency::{Direction, Way},
    output::{FRAMES, configure},
};

/// One that could be listened to. Finding out about it doesn't open it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioInput {
    /// What tells it from the others, also after the computer was started again.
    pub id: String,
    pub name: String,
    pub channels: u16,
}

/// An input that is listened to. It closes when this is dropped.
pub struct Listening {
    _stream: cpal::Stream,
    failed: Arc<OnceLock<HostError>>,
}

impl fmt::Debug for Listening {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Listening").finish_non_exhaustive()
    }
}

impl Listening {
    /// Why nothing comes in any more, if something went wrong.
    #[must_use]
    pub fn failed(&self) -> Option<HostError> {
        self.failed.get().cloned()
    }
}

impl AudioInput {
    /// All there are now, the one that the computer has chosen first.
    #[must_use]
    pub fn all() -> Vec<Self> {
        let host = cpal::default_host();
        let id = |device: &cpal::Device| device.id().ok().map(|id| id.id().to_owned());
        let chosen = host.default_input_device().as_ref().and_then(id);
        let all = host.input_devices().into_iter().flatten();
        let input = |device: cpal::Device| {
            Some(Self {
                id: id(&device)?,
                name: device.to_string(),
                channels: device.default_input_config().ok()?.channels(),
            })
        };
        let mut all: Vec<_> = all.filter_map(input).collect();
        all.sort_by_key(|input| Some(&input.id) != chosen.as_ref());
        all
    }

    /// Listen to one, at `rate` if it can do that. The first time, the system asks whether
    /// it may. `begin` is told the rate and the number of channels, and gives back what
    /// runs on the audio thread, so that must not allocate, lock or wait. It gets all
    /// channels of one frame after the other, and when the first of them came in.
    ///
    /// # Errors
    /// It isn't there, or doesn't start.
    pub fn open<Hear>(
        id: &str,
        rate: u32,
        begin: impl FnOnce(u32, u16) -> Hear,
    ) -> Result<Listening, HostError>
    where
        Hear: FnMut(&[f32], u64) + Send + 'static,
    {
        Self::open_with_buffer(id, rate, FRAMES, begin)
    }

    /// Listen as in [`Self::open`], asking for this many frames at a time.
    /// The actual number of frames can differ on each call.
    ///
    /// # Errors
    /// As for [`Self::open`].
    pub fn open_with_buffer<Hear>(
        id: &str,
        rate: u32,
        frames: u32,
        begin: impl FnOnce(u32, u16) -> Hear,
    ) -> Result<Listening, HostError>
    where
        Hear: FnMut(&[f32], u64) + Send + 'static,
    {
        let is_it = |device: &cpal::Device| device.id().is_ok_and(|its| its.id() == id);
        let device = cpal::default_host().input_devices()?.find(is_it);
        let device = device.ok_or(HostError::NoInput)?;
        let usual = device.default_input_config()?;
        let fits = |config: &cpal::SupportedStreamConfigRange| {
            config.channels() == usual.channels() && config.sample_format() == SampleFormat::F32
        };
        let wished = device.supported_input_configs()?.filter(fits);
        let wished = wished.filter_map(|config| config.try_with_sample_rate(rate));
        let supported = wished.into_iter().next().unwrap_or(usual);
        let config = configure(supported, frames)?;
        let way = Way::of(id, Direction::In, config.sample_rate);
        let mut hear = begin(config.sample_rate, config.channels);
        let failed = Arc::<OnceLock<_>>::default();
        let failure = Arc::clone(&failed);
        let callback = move |samples: &[f32], info: &cpal::InputCallbackInfo| {
            let stamp = info.timestamp();
            hear(samples, way.came(stamp.callback, stamp.capture));
        };
        let troubled = move |error: cpal::Error| {
            // What didn't get here can be seen from the time of what comes next.
            if error.kind() != ErrorKind::Xrun {
                let _first = failure.set(HostError::Input(error.to_string()));
            }
        };
        let stream = device.build_input_stream(config, callback, troubled, None)?;
        stream.play()?;
        Ok(Listening {
            _stream: stream,
            failed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_input_that_is_gone_is_not_opened() {
        // A computer without a single one says so in its own words.
        let opened = AudioInput::open("nobody", 48_000, |_, _| |_: &[f32], _| {});
        opened.unwrap_err();
    }
}
