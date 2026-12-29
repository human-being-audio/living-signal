//! When a frame was really heard, or came in.
//!
//! On macOS the time stamp of a callback is that of its first frame at the edge of the
//! hardware, in both directions (`AudioDeviceIOProc` in Apple's `AudioHardware.h`). What is
//! missing is the way between there and the air, which the device and its stream each say
//! a part of. cpal takes the stamp for the time at which the callback runs. So it adds the
//! buffer again, and it leaves out the stream.

use std::time::Duration;

use cpal::StreamInstant;

/// The way between the edge of the hardware and the air.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Way {
    /// `None` if the system doesn't say. Then cpal's own idea is the best there is.
    known: Option<Duration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Direction {
    In,
    Out,
}

impl Way {
    pub(crate) fn of(device: &str, direction: Direction, rate: u32) -> Self {
        let long = |frames| {
            Duration::from_nanos(u64::from(frames) * 1_000_000_000 / u64::from(rate.max(1)))
        };
        Self {
            known: frames(device, direction).map(long),
        }
    }

    /// When the first frame of a callback is heard, in nanoseconds of the computer's clock.
    pub(crate) fn out(self, callback: StreamInstant, playback: StreamInstant) -> u64 {
        nanos(
            self.known
                .map_or(Some(playback), |way| callback.checked_add(way)),
        )
    }

    /// When it came in.
    pub(crate) fn came(self, callback: StreamInstant, capture: StreamInstant) -> u64 {
        nanos(
            self.known
                .map_or(Some(capture), |way| callback.checked_sub(way)),
        )
    }
}

fn nanos(at: Option<StreamInstant>) -> u64 {
    at.map_or(0, |at| u64::try_from(at.as_nanos()).unwrap_or(u64::MAX))
}

#[cfg(target_os = "macos")]
fn frames(device: &str, direction: Direction) -> Option<u32> {
    system::frames(device, direction)
}

#[cfg(not(target_os = "macos"))]
const fn frames(_: &str, _: Direction) -> Option<u32> {
    None
}

#[cfg(target_os = "macos")]
mod system {
    use std::{ffi::c_void, ptr::NonNull};

    use objc2_core_audio::{
        AudioObjectGetPropertyData, AudioObjectID, AudioObjectPropertyAddress,
        AudioObjectPropertyScope, AudioObjectPropertySelector, kAudioDevicePropertyLatency,
        kAudioDevicePropertyStreams, kAudioHardwarePropertyTranslateUIDToDevice,
        kAudioObjectPropertyElementMain, kAudioObjectPropertyScopeGlobal,
        kAudioObjectPropertyScopeInput, kAudioObjectPropertyScopeOutput, kAudioObjectSystemObject,
        kAudioStreamPropertyLatency,
    };
    use objc2_core_foundation::{CFRetained, CFString};

    use super::Direction;

    /// What a device and its first stream say of themselves, together.
    pub(super) fn frames(device: &str, direction: Direction) -> Option<u32> {
        let scope = match direction {
            Direction::In => kAudioObjectPropertyScopeInput,
            Direction::Out => kAudioObjectPropertyScopeOutput,
        };
        let system = AudioObjectID::try_from(kAudioObjectSystemObject).ok()?;
        let name = CFString::from_str(device);
        let translate = kAudioHardwarePropertyTranslateUIDToDevice;
        let device = number(
            system,
            translate,
            kAudioObjectPropertyScopeGlobal,
            Some(&name),
        )?;
        // There is no such device any more.
        let device = Some(device).filter(|&device| device != 0)?;
        let own = number(device, kAudioDevicePropertyLatency, scope, None)?;
        let stream = number(device, kAudioDevicePropertyStreams, scope, None)?;
        let global = kAudioObjectPropertyScopeGlobal;
        let more = number(stream, kAudioStreamPropertyLatency, global, None)?;
        own.checked_add(more)
    }

    /// The first number of a property.
    fn number(
        object: AudioObjectID,
        what: AudioObjectPropertySelector,
        scope: AudioObjectPropertyScope,
        name: Option<&CFRetained<CFString>>,
    ) -> Option<u32> {
        let address = AudioObjectPropertyAddress {
            mSelector: what,
            mScope: scope,
            mElement: kAudioObjectPropertyElementMain,
        };
        let (mut number, mut size) = (0_u32, 4_u32);
        let name = name.map(CFRetained::as_ptr);
        let (length, name) = name.as_ref().map_or((0, std::ptr::null()), |name| {
            let bytes = u32::try_from(size_of_val(name)).unwrap_or(0);
            (bytes, std::ptr::from_ref(name).cast::<c_void>())
        });
        #[expect(unsafe_code, reason = "the system has no other way to ask")]
        // SAFETY: all of these are alive until it returns. It writes no more than the four
        // bytes that it is told there are, and the name is a pointer to a string.
        let status = unsafe {
            AudioObjectGetPropertyData(
                object,
                NonNull::from(&address),
                length,
                name,
                NonNull::from(&mut size),
                NonNull::from(&mut number).cast(),
            )
        };
        (status == 0 && size == 4).then_some(number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stamp_that_the_system_explains_is_not_taken_from_cpal() {
        let at = StreamInstant::from_micros;
        let known = Way {
            known: Some(Duration::from_micros(10_000)),
        };
        assert_eq!(known.out(at(50_000), at(58_416)), 60_000_000);
        assert_eq!(known.came(at(50_000), at(41_584)), 40_000_000);
        let unknown = Way::default();
        assert_eq!(unknown.out(at(50_000), at(58_416)), 58_416_000);
        assert_eq!(unknown.came(at(50_000), at(41_584)), 41_584_000);
    }

    #[test]
    fn a_device_that_is_not_there_says_nothing() {
        assert_eq!(Way::of("nobody", Direction::In, 48_000), Way::default());
    }
}
