//! The VST3 can refuse the proposed arrangement, expose a different
//! number of speakers, or change a port on restoring a preset.

use std::slice;
use vst3::Steinberg::{
    Vst::{
        BusDirection, BusDirections_, BusInfo, BusInfo_::BusFlags_::kIsControlVoltage, BusTypes_,
        MediaTypes_, ProcessData, SpeakerArr, SpeakerArrangement,
    },
    kInvalidArgument, kResultOk, tresult,
};

use super::{number, wide};
use crate::routes::{NAMES, Routes, Sample, WIDTH};

pub(super) fn info(
    mode: &str,
    direction: BusDirection,
    index: i32,
    changed: bool,
) -> Option<BusInfo> {
    let at = usize::try_from(index).ok()?;
    let mut name = *NAMES.get(at)?;
    let mut cv = false;
    if changed && index == 1 {
        if mode == "changed" {
            name = "Hats";
        } else {
            cv = true;
        }
    }
    Some(BusInfo {
        mediaType: number(MediaTypes_::kAudio),
        direction,
        channelCount: WIDTH[at].cast_signed(),
        name: wide(name),
        busType: number(if at == 0 {
            BusTypes_::kMain
        } else {
            BusTypes_::kAux
        }),
        flags: if cv {
            number(kIsControlVoltage).cast_unsigned()
        } else {
            0
        },
    })
}

pub(super) fn speakers(mode: &str, index: i32) -> Option<SpeakerArrangement> {
    match index {
        0..=2 => Some(SpeakerArr::kStereo),
        3 if mode == "disagree" => Some(SpeakerArr::kStereo),
        3 => Some(SpeakerArr::kMono),
        _ => None,
    }
}

pub(super) fn set(routes: &Routes, direction: BusDirection, index: i32, state: u8) -> tresult {
    let input = direction == number(BusDirections_::kInput);
    if routes.set(input, index.cast_unsigned() as usize, state != 0) {
        kResultOk
    } else {
        kInvalidArgument
    }
}

/// # Safety
/// One 32 bit process call. All of its non-null channel pointers
/// lead to storage for the entire piece, including silent buses.
pub(super) unsafe fn play(routes: &Routes, data: &ProcessData, room: &mut [Sample]) -> tresult {
    if data.numInputs != 4
        || data.numOutputs != 4
        || data.inputs.is_null()
        || data.outputs.is_null()
    {
        return kInvalidArgument;
    }
    let Some(heard) = room.get_mut(..data.numSamples.cast_unsigned() as usize) else {
        return kInvalidArgument;
    };
    heard.fill(Sample::default());
    for (input, list) in [(true, data.inputs), (false, data.outputs)] {
        // SAFETY: there are four buses as checked above.
        let buses = unsafe { slice::from_raw_parts_mut(list, 4) };
        for (index, bus) in buses.iter_mut().enumerate() {
            if !routes.ready(input, index, index, bus.silenceFlags)
                || bus.numChannels != WIDTH[index].cast_signed()
            {
                return kInvalidArgument;
            }
            // SAFETY: only 32 bit samples are supported.
            let ptr = unsafe { bus.__field0.channelBuffers32 };
            if ptr.is_null() {
                return kInvalidArgument;
            }
            // SAFETY: there is one pointer per channel.
            let sides = unsafe { slice::from_raw_parts(ptr, WIDTH[index] as usize) };
            for (side, &ptr) in sides.iter().enumerate() {
                if ptr.is_null() {
                    return kInvalidArgument;
                }
                // SAFETY: only one channel is borrowed at a time. All inputs
                // are read before we write any output.
                let samples = unsafe { slice::from_raw_parts_mut(ptr, heard.len()) };
                for (frame, sample) in heard.iter_mut().zip(samples) {
                    if (!input || !routes.connected(index)) && *sample != 0.0 {
                        return kInvalidArgument;
                    }
                    if input {
                        frame.0[index][side] = *sample;
                    } else if routes.connected(index) {
                        *sample = frame.out(index, side);
                    }
                }
            }
            if !input {
                bus.silenceFlags = 0;
            }
        }
    }
    kResultOk
}
