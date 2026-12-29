//! The half that makes sound.

use std::{
    env,
    ffi::CStr,
    ptr, slice,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
};

use vst3::{
    Class, ComPtr, ComRef,
    Steinberg::{
        FUnknown, IBStream, IPluginBaseTrait, TBool, TUID,
        Vst::{
            BusDirection, BusInfo,
            BusInfo_::BusFlags_::{kDefaultActive, kIsControlVoltage},
            BusTypes_, IAttributeListTrait, IAudioProcessor, IAudioProcessorTrait, IComponent,
            IComponentTrait, IConnectionPoint, IConnectionPointTrait, IMessage, IMessageTrait,
            IProcessContextRequirements,
            IProcessContextRequirements_::Flags_,
            IProcessContextRequirementsTrait, IoMode, MediaType, MediaTypes_, ProcessData,
            ProcessSetup, RoutingInfo,
            SpeakerArr::kStereo,
            SpeakerArrangement,
            SymbolicSampleSizes_::kSample32,
            kInfiniteTail,
        },
        int32, kInternalError, kInvalidArgument, kNotImplemented, kNotInitialized, kResultFalse,
        kResultOk, tresult, uint32,
    },
};

use super::{
    CONTROLLER, HEARD, HELLO, N, NOTES, SAID, SEVEN, SIDE_CHAIN, bus, give, keep, lock, number,
    played, read, sides, song, turned, wide, write,
};
use crate::sound::{Settings, Sound, Told};

/// The processor from when it is activated until it is deactivated.
struct Active {
    sound: Sound,
    /// It has been told to start processing, and not to stop.
    is_processing: bool,
    /// What was heard. The host may want the answer in the same place.
    heard: [Vec<f32>; 2],
    room: Vec<crate::routes::Sample>,
    /// Everything that it is told during a block.
    told: Vec<(u32, Told)>,
}

/// The half that makes the sound.
pub(super) struct Processor {
    settings: Settings,
    /// How late it is since it was last activated.
    latency: AtomicU32,
    is_on: [AtomicBool; 4],
    routes: Option<crate::routes::Routes>,
    setup: Mutex<Option<ProcessSetup>>,
    active: Mutex<Option<Active>>,
    peer: Mutex<Option<ComPtr<IConnectionPoint>>>,
    /// The other half has said hello.
    pub(super) is_greeted: AtomicBool,
}

impl Class for Processor {
    type Interfaces = (
        IComponent,
        IAudioProcessor,
        IConnectionPoint,
        IProcessContextRequirements,
    );
}

impl Processor {
    pub(super) fn new() -> Self {
        Self {
            settings: Settings::new(),
            latency: AtomicU32::new(0),
            routes: crate::routes::Routes::open(0),
            is_on: [const { AtomicBool::new(false) }; 4],
            setup: Mutex::new(None),
            active: Mutex::new(None),
            peer: Mutex::new(None),
            is_greeted: AtomicBool::new(false),
        }
    }

    /// Which of our buses this is, if it is there now.
    fn bus(&self, kind: MediaType, direction: BusDirection, index: int32) -> Option<usize> {
        let bus = bus(kind, direction, index);
        bus.filter(|&bus| bus != SAID || self.settings.has_output())
    }

    /// Hear everything that comes with a block, and the frame that each is for. All
    /// settings come before all notes. It doesn't matter which is first on a frame.
    ///
    /// # Safety
    /// `data` is what the host has given to `process`.
    unsafe fn listen(&self, data: &ProcessData, mut tell: impl FnMut(u32, Told)) {
        // SAFETY: the host still owns both, which are null or what they say.
        let (changes, events) = unsafe {
            let changes = ComRef::from_raw(data.inputParameterChanges);
            (changes, ComRef::from_raw(data.inputEvents))
        };
        if let Some(changes) = changes {
            turned(changes, &self.settings, &mut tell);
        }
        if let Some(events) = events
            && self.is_on[NOTES].load(Relaxed)
        {
            played(events, &mut tell);
        }
    }

    /// Take in what has been turned, when there is nothing to play.
    ///
    /// # Safety
    /// `data` is what the host has given to `process`.
    unsafe fn flush(&self, data: &ProcessData) {
        let mut set = |which, value| {
            self.settings.set(which, value);
        };
        let mut active = lock(&self.active);
        let tell = |_, told| match (&mut *active, told) {
            (Some(active), told) => active.sound.hear(told, &mut set),
            (None, Told::Set(which, value)) => set(which, value),
            (None, _) => {}
        };
        // SAFETY: the caller promises this very thing.
        unsafe { self.listen(data, tell) };
    }
}

impl IPluginBaseTrait for Processor {
    unsafe fn initialize(&self, _: *mut FUnknown) -> tresult {
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        keep(&self.peer, None);
        kResultOk
    }
}

impl IComponentTrait for Processor {
    unsafe fn getControllerClassId(&self, id: *mut TUID) -> tresult {
        // SAFETY: the host has room for an id.
        unsafe { give(id, Some(CONTROLLER)) }
    }

    unsafe fn setIoMode(&self, _: IoMode) -> tresult {
        kNotImplemented
    }

    unsafe fn getBusCount(&self, kind: MediaType, direction: BusDirection) -> int32 {
        if kind == number(MediaTypes_::kAudio)
            && let Some(routes) = &self.routes
        {
            return match routes.mode.as_str() {
                "many" => 65,
                "negative" => -1,
                _ => 4,
            };
        }
        let is_there = |index| self.bus(kind, direction, index).is_some();
        (0..2).map(|index| int32::from(is_there(index))).sum()
    }

    unsafe fn getBusInfo(
        &self,
        kind: MediaType,
        direction: BusDirection,
        index: int32,
        info: *mut BusInfo,
    ) -> tresult {
        if kind == number(MediaTypes_::kAudio)
            && let Some(routes) = &self.routes
        {
            let bus =
                super::ports::info(&routes.mode, direction, index, self.settings.restricted());
            // SAFETY: the host has room for one.
            return unsafe { give(info, bus) };
        }
        let about = self.bus(kind, direction, index).map(|bus| {
            // For notes it is how many MIDI channels it listens to.
            let (name, channels) = match bus {
                HEARD => ("In", 2),
                SIDE_CHAIN => ("Side chain", 2),
                SAID => ("Out", 2),
                _ => ("Notes", 16),
            };
            let (is, flags) = if bus == SIDE_CHAIN {
                (BusTypes_::kAux, 0)
            } else {
                (BusTypes_::kMain, number(kDefaultActive))
            };
            let cv = match self.settings.get(crate::sound::MODE) {
                1.0 => HEARD,
                2.0 => SAID,
                _ => SIDE_CHAIN,
            };
            let flags = if self.settings.restricted() && bus == cv {
                flags | number(kIsControlVoltage)
            } else {
                flags
            };
            BusInfo {
                mediaType: kind,
                direction,
                channelCount: channels,
                name: wide(name),
                busType: number(is),
                flags: flags.cast_unsigned(),
            }
        });
        // SAFETY: the host has room for one.
        unsafe { give(info, about) }
    }

    unsafe fn getRoutingInfo(&self, _: *mut RoutingInfo, _: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(
        &self,
        kind: MediaType,
        direction: BusDirection,
        index: int32,
        state: TBool,
    ) -> tresult {
        if kind == number(MediaTypes_::kAudio)
            && let Some(routes) = &self.routes
        {
            return super::ports::set(routes, direction, index, state);
        }
        let Some(bus) = bus(kind, direction, index) else {
            return kInvalidArgument;
        };
        self.is_on[bus].store(state != 0, Relaxed);
        kResultOk
    }

    unsafe fn setActive(&self, state: TBool) -> tresult {
        if state == 0 {
            *lock(&self.active) = None;
            return kResultOk;
        }
        let Some(setup) = *lock(&self.setup) else {
            return kNotInitialized;
        };
        let longest = usize::try_from(setup.maxSamplesPerBlock).unwrap_or(0);
        let latency = self.settings.latency();
        self.latency.store(latency, Relaxed);
        *lock(&self.active) = Some(Active {
            sound: Sound::new(latency, longest, setup.sampleRate),
            is_processing: false,
            room: vec![
                crate::routes::Sample::default();
                if self.routes.is_some() { longest } else { 0 }
            ],
            heard: [(); 2].map(|()| vec![0.0; longest]),
            told: Vec::with_capacity(1_024),
        });
        kResultOk
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        // SAFETY: the host gives a stream or nothing.
        let Some(bytes) = (unsafe { read(state) }) else {
            return kInvalidArgument;
        };
        self.settings.restore(&bytes);
        kResultOk
    }

    /// With `EXACT_REMEMBERS_NOTHING` set it is one of those that never have a state,
    /// and call that a failure.
    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        if self.settings.refuses() || env::var_os("EXACT_REMEMBERS_NOTHING").is_some() {
            return kResultFalse;
        }
        // SAFETY: the host gives a stream or nothing.
        unsafe { write(state, &self.settings.bytes()) }
    }
}

impl IAudioProcessorTrait for Processor {
    unsafe fn setBusArrangements(
        &self,
        inputs: *mut SpeakerArrangement,
        input_count: int32,
        outputs: *mut SpeakerArrangement,
        output_count: int32,
    ) -> tresult {
        if (input_count, output_count) != (2, 1) || inputs.is_null() || outputs.is_null() {
            return kResultFalse;
        }
        // SAFETY: there are as many as the host says.
        let wanted = unsafe { [*inputs, *inputs.add(1), *outputs] };
        if wanted == [kStereo; 3] && lock(&self.active).is_none() {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getBusArrangement(
        &self,
        direction: BusDirection,
        index: int32,
        arrangement: *mut SpeakerArrangement,
    ) -> tresult {
        if let Some(routes) = &self.routes {
            // SAFETY: the host has room for one.
            return unsafe { give(arrangement, super::ports::speakers(&routes.mode, index)) };
        }
        let bus = bus(number(MediaTypes_::kAudio), direction, index);
        // SAFETY: the host has room for one.
        unsafe { give(arrangement, bus.map(|_| kStereo)) }
    }

    unsafe fn canProcessSampleSize(&self, size: int32) -> tresult {
        if size == number(kSample32) {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getLatencySamples(&self) -> uint32 {
        self.latency.load(Relaxed)
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        // SAFETY: the host lends it.
        let Some(setup) = (unsafe { setup.as_ref() }) else {
            return kInvalidArgument;
        };
        let is_known = setup.symbolicSampleSize == number(kSample32)
            && setup.maxSamplesPerBlock > 0
            && setup.sampleRate > 0.0;
        if !is_known {
            return kInvalidArgument;
        }
        if lock(&self.active).is_some() {
            return kResultFalse;
        }
        *lock(&self.setup) = Some(*setup);
        kResultOk
    }

    unsafe fn setProcessing(&self, state: TBool) -> tresult {
        let mut active = lock(&self.active);
        let Some(active) = &mut *active else {
            return kNotInitialized;
        };
        active.is_processing = state != 0;
        if state == 0 {
            active.sound.reset();
        }
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        // SAFETY: the host lends it for as long as this takes.
        let Some(data) = (unsafe { data.as_ref() }) else {
            return kInvalidArgument;
        };
        if data.numSamples == 0 {
            // SAFETY: this is it.
            unsafe { self.flush(data) };
            return kResultOk;
        }
        let mut active = lock(&self.active);
        let Some(active) = active.as_mut().filter(|active| active.is_processing) else {
            return kNotInitialized;
        };
        let Active {
            sound, heard, told, ..
        } = active;
        let Ok(count) = u32::try_from(data.numSamples) else {
            return kInvalidArgument;
        };
        let frames = count as usize;
        if frames > heard[0].len() || data.symbolicSampleSize != number(kSample32) {
            return kInvalidArgument;
        }

        if let Some(routes) = &self.routes {
            // SAFETY: data describes one active block of 32 bit samples.
            return unsafe { super::ports::play(routes, data, &mut active.room) };
        }
        told.clear();
        // SAFETY: this is it.
        unsafe { self.listen(data, |frame, what| told.push((frame, what))) };
        told.sort_by_key(|&(frame, _)| frame);
        // SAFETY: the host puts one there or nothing.
        let song = unsafe { song(data.processContext) };
        let set = |which, value| {
            self.settings.set(which, value);
        };
        sound.plan(count, song, &self.settings, told.drain(..), set);
        let is_nonsense = self.settings.make_trouble();
        if !self.settings.has_output() {
            return kResultOk;
        }

        // SAFETY: the host says that there are this many, in 32 bits.
        let from = unsafe { sides(data.inputs, data.numInputs) };
        let from = from.filter(|_| self.is_on[HEARD].load(Relaxed));
        for (side, heard) in heard.iter_mut().enumerate() {
            match from {
                // SAFETY: both have room for a block, and only one of them is ours.
                Some(from) => unsafe {
                    ptr::copy_nonoverlapping(from[side], heard.as_mut_ptr(), frames);
                },
                None => heard[..frames].fill(0.0),
            }
        }
        // SAFETY: the same as for what is heard.
        let Some(to) = (unsafe { sides(data.outputs, data.numOutputs) }) else {
            return kInvalidArgument;
        };
        for (side, heard) in heard.iter().enumerate() {
            // SAFETY: there is room for a block, and nobody looks at it meanwhile. We
            // are done with what was heard, which can be in the same place.
            let out = unsafe { slice::from_raw_parts_mut(to[side], frames) };
            sound.play(side, Some(&heard[..frames]), out, is_nonsense);
            if !self.is_on[SAID].load(Relaxed) {
                out.fill(0.0);
            }
        }
        // SAFETY: there is one, because it has sides. Nothing says that it is silent.
        unsafe { (*data.outputs).silenceFlags = 0 };
        if self.settings.fails() {
            kInternalError
        } else if self.settings.is_careless() {
            kResultFalse
        } else {
            kResultOk
        }
    }

    /// What it holds back is all that can still come.
    unsafe fn getTailSamples(&self) -> uint32 {
        if self.settings.goes_on() {
            kInfiniteTail
        } else {
            self.settings.latency()
        }
    }
}

impl IProcessContextRequirementsTrait for Processor {
    unsafe fn getProcessContextRequirements(&self) -> uint32 {
        let needs =
            Flags_::kNeedProjectTimeMusic | Flags_::kNeedTempo | Flags_::kNeedTransportState;
        number(needs).cast_unsigned()
    }
}

/// Remember who is at the other end. This says whether there was nobody yet.
///
/// # Safety
/// `other` is null or a connection point.
pub(super) unsafe fn meet(
    peer: &Mutex<Option<ComPtr<IConnectionPoint>>>,
    other: *mut IConnectionPoint,
) -> tresult {
    // SAFETY: the caller promises this very thing.
    let Some(other) = (unsafe { ComRef::from_raw(other) }) else {
        return kInvalidArgument;
    };
    let mut peer = lock(peer);
    if peer.is_some() {
        return kResultFalse;
    }
    *peer = Some(other.to_com_ptr());
    kResultOk
}

/// Forget who is at the other end, if this is who it was.
pub(super) fn part(
    peer: &Mutex<Option<ComPtr<IConnectionPoint>>>,
    other: *mut IConnectionPoint,
) -> tresult {
    let gone = lock(peer).take_if(|peer| ptr::eq(peer.as_ptr(), other));
    if gone.is_some() {
        kResultOk
    } else {
        kResultFalse
    }
}

impl IConnectionPointTrait for Processor {
    unsafe fn connect(&self, other: *mut IConnectionPoint) -> tresult {
        // SAFETY: the host gives one or nothing.
        unsafe { meet(&self.peer, other) }
    }

    unsafe fn disconnect(&self, other: *mut IConnectionPoint) -> tresult {
        part(&self.peer, other)
    }

    /// The first half only takes what the second one says when they are connected. It
    /// says no to anything else, so that the second one knows that it arrived whole.
    unsafe fn notify(&self, message: *mut IMessage) -> tresult {
        // SAFETY: the host gives one or nothing.
        let Some(message) = (unsafe { ComRef::from_raw(message) }) else {
            return kInvalidArgument;
        };
        // SAFETY: its name ends, and lives as long as it does.
        let is_hello = unsafe {
            let id = message.getMessageID();
            !id.is_null() && CStr::from_ptr(id) == HELLO
        };
        let mut n = 0;
        // SAFETY: the message still owns its words, and puts the answer in `n`.
        let went = unsafe {
            ComRef::from_raw(message.getAttributes())
                .map(|words| words.getInt(N.as_ptr(), &raw mut n))
        };
        if is_hello && went == Some(kResultOk) && n == SEVEN {
            self.is_greeted.store(true, Relaxed);
            kResultOk
        } else {
            kResultFalse
        }
    }
}
