//! Speaker arrangements, active buses and the identity of every connection.

use ::vst3::Steinberg::{
    Vst::{
        BusDirections,
        BusDirections_::{kInput, kOutput},
        BusInfo,
        BusInfo_::BusFlags_::kIsControlVoltage,
        BusTypes_::{kAux, kMain},
        IAudioProcessorTrait, IComponentTrait, MediaTypes,
        MediaTypes_::{kAudio, kEvent},
        SpeakerArr, SpeakerArrangement,
    },
    kResultOk,
};
use plugins::{Patch, Socket};

use super::{Vst3, number, text};
use crate::ports::{Layout, Port};

impl Vst3 {
    fn count(&self, media: MediaTypes, way: BusDirections) -> Result<i32, &'static str> {
        // SAFETY: media and way name the type and direction being counted.
        let count = unsafe { self.component.getBusCount(number(media), number(way)) };
        if (0..=64).contains(&count) {
            Ok(count)
        } else {
            Err("its bus count is out of range")
        }
    }

    /// Ask for stereo on the main path, leaving the others as
    /// they are. The actual list can change even on a refusal.
    pub(super) fn arrange(&self) -> Result<(), &'static str> {
        let wanted = |way| -> Result<Vec<SpeakerArrangement>, &'static str> {
            let mut list = vec![];
            for index in 0..self.count(kAudio, way)? {
                let info = self.info(way, index)?;
                let main = index == 0 && info.busType == number(kMain);
                list.push(if main {
                    SpeakerArr::kStereo
                } else {
                    self.speakers(way, index)?
                });
            }
            Ok(list)
        };
        let mut inputs = wanted(kInput)?;
        let mut outputs = wanted(kOutput)?;
        let count = |list: &[_]| i32::try_from(list.len()).unwrap_or(0);
        // SAFETY: both lists contain exactly the number of arrangements passed.
        let _it_may_say_no = unsafe {
            self.processor.setBusArrangements(
                inputs.as_mut_ptr(),
                count(&inputs),
                outputs.as_mut_ptr(),
                count(&outputs),
            )
        };
        Ok(())
    }

    fn info(&self, way: BusDirections, index: i32) -> Result<BusInfo, &'static str> {
        // SAFETY: every field is an integer or an array of integers.
        let mut info: BusInfo = unsafe { std::mem::zeroed() };
        let audio = number(kAudio);
        // SAFETY: the component is live and has room for one answer.
        let went = unsafe {
            self.component
                .getBusInfo(audio, number(way), index, &raw mut info)
        };
        if went != kResultOk
            || info.mediaType != audio
            || info.direction != number(way)
            || ![number(kMain), number(kAux)].contains(&info.busType)
        {
            return Err("it did not describe its audio bus");
        }
        if index == 0 && info.busType == number(kMain) && voltage(&info) {
            return Err("its main bus carries control voltage");
        }
        Ok(info)
    }

    fn speakers(&self, way: BusDirections, index: i32) -> Result<SpeakerArrangement, &'static str> {
        let mut arrangement = 0;
        // SAFETY: the bus index is in range and there is room for its mask.
        let went = unsafe {
            self.processor
                .getBusArrangement(number(way), index, &raw mut arrangement)
        };
        if went != kResultOk {
            return Err("it did not describe its speaker arrangement");
        }
        Ok(arrangement)
    }

    fn ports(&self, way: BusDirections) -> Result<Vec<Port>, &'static str> {
        let mut list = vec![];
        for index in 0..self.count(kAudio, way)? {
            let info = self.info(way, index)?;
            let arrangement = self.speakers(way, index)?;
            let channels =
                u8::try_from(info.channelCount).map_err(|_| "its channel count is out of range")?;
            if u32::from(channels) != arrangement.count_ones() {
                return Err("its channel count and speaker arrangement disagree");
            }
            list.push(Port {
                socket: Socket {
                    number: index.cast_unsigned(),
                    name: text(&info.name),
                    channels,
                    auxiliary: info.busType == number(kAux),
                },
                playable: !voltage(&info)
                    && matches!(arrangement, SpeakerArr::kMono | SpeakerArr::kStereo),
            });
        }
        Ok(list)
    }

    /// A preset can change what a bus carries. The layout must still
    /// fit all buffers and agree on every active port, even at index 0.
    pub(super) fn check_buses(&self, layout: &Layout) -> Result<(), &'static str> {
        for (way, side) in [(kInput, &layout.inputs), (kOutput, &layout.outputs)] {
            let now = self.ports(way)?;
            if now.len() != side.ports.len()
                || now
                    .iter()
                    .zip(&side.ports)
                    .zip(&side.pairs)
                    .any(|((a, b), pair)| {
                        a.socket.channels != b.socket.channels || pair.is_some() && a != b
                    })
            {
                return Err("its audio ports changed. Start the plugin again");
            }
        }
        Ok(())
    }

    pub(super) fn open_buses(&self, patch: &Patch) -> Result<Layout, &'static str> {
        let mut layout = Layout::new([self.ports(kInput)?, self.ports(kOutput)?], patch, true)?;
        for (way, side) in [(kInput, &mut layout.inputs), (kOutput, &mut layout.outputs)] {
            for index in 0..side.pairs.len() {
                let active = side.pairs[index].is_some();
                let at = i32::try_from(index).map_err(|_| "too many audio ports")?;
                // SAFETY: these are indices in the list just returned.
                let went = unsafe {
                    self.component
                        .activateBus(number(kAudio), number(way), at, u8::from(active))
                };
                if went != kResultOk {
                    if active {
                        return Err("it refused an audio port");
                    }
                    side.stays_on(index);
                }
            }
        }
        for way in [kInput, kOutput] {
            for index in 0..self.count(kEvent, way)? {
                let on = u8::from(index == 0 && way == kInput);
                // SAFETY: these are indices in its list of event buses.
                unsafe {
                    self.component
                        .activateBus(number(kEvent), number(way), index, on);
                }
            }
        }
        Ok(layout)
    }
}

fn voltage(info: &BusInfo) -> bool {
    info.flags & number(kIsControlVoltage).cast_unsigned() != 0
}
