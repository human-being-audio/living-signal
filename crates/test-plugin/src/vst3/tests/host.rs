//! A host that is just enough to try the plugin with.

use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_void},
    ptr, slice,
    sync::Mutex,
};

use vst3::{
    Class, ComPtr, ComWrapper, Interface,
    Steinberg::{
        FIDString, FUnknown, IBStream, IBStreamTrait, IPluginBaseTrait, IPluginFactory,
        IPluginFactoryTrait, TUID,
        Vst::{
            AudioBusBuffers, AudioBusBuffers__type0, Event, Event_::EventTypes_, Event__type0,
            IAttributeList, IAttributeListTrait, IAudioProcessor, IAudioProcessorTrait, IComponent,
            IComponentHandler, IComponentHandlerTrait, IComponentTrait, IConnectionPoint,
            IConnectionPointTrait, IEditController, IEditControllerTrait, IEventList,
            IEventListTrait, IHostApplication, IHostApplicationTrait, IMessage, IMessageTrait,
            IParamValueQueue, IParamValueQueueTrait, IParameterChanges, IParameterChangesTrait,
            MediaTypes, NoteOffEvent, NoteOnEvent, ParamID, ParamValue, ProcessContext,
            ProcessData, ProcessSetup, String128, TChar,
        },
        int16, int32, int64, kNotImplemented, kResultOk, tresult, uint32,
    },
    com_scrape_types::Guid,
};

use super::{
    super::{GetPluginFactory, PROCESSOR, give, lock, wide},
    RATE, UNTOUCHED,
};

/// A stream that gives and takes no more than `most` bytes at a time.
pub(super) struct Stream {
    pub(super) bytes: Mutex<Vec<u8>>,
    pub(super) at: Mutex<usize>,
    pub(super) most: usize,
}

impl Class for Stream {
    type Interfaces = (IBStream,);
}

impl Stream {
    pub(super) fn new(bytes: &[u8], most: usize) -> ComWrapper<Self> {
        ComWrapper::new(Self {
            bytes: Mutex::new(bytes.into()),
            at: Mutex::new(0),
            most,
        })
    }
}

impl IBStreamTrait for Stream {
    unsafe fn read(&self, to: *mut c_void, count: int32, done: *mut int32) -> tresult {
        let (bytes, mut at) = (lock(&self.bytes), lock(&self.at));
        let left = &bytes[*at..];
        let count = usize::try_from(count).unwrap().min(self.most);
        let next = &left[..count.min(left.len())];
        // SAFETY: the plugin has room for that many.
        unsafe {
            ptr::copy_nonoverlapping(next.as_ptr(), to.cast(), next.len());
            done.write(next.len().try_into().unwrap());
        }
        *at += next.len();
        // The end of it is no error, as in the streams of the SDK.
        kResultOk
    }

    unsafe fn write(&self, from: *mut c_void, count: int32, done: *mut int32) -> tresult {
        let count = usize::try_from(count).unwrap().min(self.most);
        // SAFETY: there are at least that many.
        let new = unsafe { slice::from_raw_parts(from.cast::<u8>(), count) };
        lock(&self.bytes).extend_from_slice(new);
        // SAFETY: the plugin has room for the answer.
        unsafe { done.write(count.try_into().unwrap()) };
        kResultOk
    }

    unsafe fn seek(&self, _: int64, _: int32, _: *mut int64) -> tresult {
        kNotImplemented
    }

    unsafe fn tell(&self, _: *mut int64) -> tresult {
        kNotImplemented
    }
}

/// The words of a message. It only knows whole numbers.
#[derive(Default)]
pub(super) struct Words(pub(super) Mutex<HashMap<CString, i64>>);

impl Class for Words {
    type Interfaces = (IAttributeList,);
}

impl IAttributeListTrait for Words {
    unsafe fn setInt(&self, id: *const c_char, value: int64) -> tresult {
        // SAFETY: it ends.
        let id = unsafe { CStr::from_ptr(id) };
        lock(&self.0).insert(id.into(), value);
        kResultOk
    }

    unsafe fn getInt(&self, id: *const c_char, value: *mut int64) -> tresult {
        // SAFETY: it ends.
        let id = unsafe { CStr::from_ptr(id) };
        // SAFETY: there is room for the answer.
        unsafe { give(value, lock(&self.0).get(id).copied()) }
    }

    unsafe fn setFloat(&self, _: *const c_char, _: f64) -> tresult {
        kNotImplemented
    }

    unsafe fn getFloat(&self, _: *const c_char, _: *mut f64) -> tresult {
        kNotImplemented
    }

    unsafe fn setString(&self, _: *const c_char, _: *const TChar) -> tresult {
        kNotImplemented
    }

    unsafe fn getString(&self, _: *const c_char, _: *mut TChar, _: uint32) -> tresult {
        kNotImplemented
    }

    unsafe fn setBinary(&self, _: *const c_char, _: *const c_void, _: uint32) -> tresult {
        kNotImplemented
    }

    unsafe fn getBinary(&self, _: *const c_char, _: *mut *const c_void, _: *mut uint32) -> tresult {
        kNotImplemented
    }
}

pub(super) struct Message {
    pub(super) id: Mutex<CString>,
    pub(super) words: ComWrapper<Words>,
}

impl Class for Message {
    type Interfaces = (IMessage,);
}

impl Message {
    pub(super) fn new() -> ComWrapper<Self> {
        ComWrapper::new(Self {
            id: Mutex::default(),
            words: ComWrapper::new(Words::default()),
        })
    }
}

impl IMessageTrait for Message {
    unsafe fn getMessageID(&self) -> FIDString {
        lock(&self.id).as_ptr()
    }

    unsafe fn setMessageID(&self, id: FIDString) {
        // SAFETY: it ends.
        *lock(&self.id) = unsafe { CStr::from_ptr(id) }.into();
    }

    /// The message still owns them.
    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        self.words.as_com_ref().unwrap().as_ptr()
    }
}

/// The host itself.
pub(super) struct Host {
    pub(super) makes_messages: bool,
}

impl Class for Host {
    type Interfaces = (IHostApplication,);
}

impl IHostApplicationTrait for Host {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        // SAFETY: there is room for it.
        unsafe { give(name, Some(wide("A test"))) }
    }

    unsafe fn createInstance(
        &self,
        class: *mut TUID,
        interface: *mut TUID,
        made: *mut *mut c_void,
    ) -> tresult {
        // SAFETY: both are there.
        let wanted = unsafe { [class.cast::<Guid>().read(), interface.cast::<Guid>().read()] };
        let can = self.makes_messages && wanted == [IMessage::IID; 2];
        let message = can.then(|| Message::new().to_com_ptr::<IMessage>().unwrap());
        // SAFETY: there is room for the answer.
        unsafe { give(made, message.map(|message| message.into_raw().cast())) }
    }
}

/// What the host was asked to do.
#[derive(Default)]
pub(super) struct Handler(pub(super) Mutex<Vec<int32>>);

impl Class for Handler {
    type Interfaces = (IComponentHandler,);
}

impl IComponentHandlerTrait for Handler {
    unsafe fn beginEdit(&self, _: ParamID) -> tresult {
        kNotImplemented
    }

    unsafe fn performEdit(&self, _: ParamID, _: ParamValue) -> tresult {
        kNotImplemented
    }

    unsafe fn endEdit(&self, _: ParamID) -> tresult {
        kNotImplemented
    }

    unsafe fn restartComponent(&self, flags: int32) -> tresult {
        lock(&self.0).push(flags);
        kResultOk
    }
}

/// Where one setting goes during a block.
struct Points {
    pub(super) id: ParamID,
    pub(super) all: Vec<(int32, ParamValue)>,
}

impl Class for Points {
    type Interfaces = (IParamValueQueue,);
}

impl IParamValueQueueTrait for Points {
    unsafe fn getParameterId(&self) -> ParamID {
        self.id
    }

    unsafe fn getPointCount(&self) -> int32 {
        self.all.len().try_into().unwrap()
    }

    unsafe fn getPoint(&self, index: int32, at: *mut int32, value: *mut ParamValue) -> tresult {
        let point = self.all[usize::try_from(index).unwrap()];
        // SAFETY: there is room for both.
        unsafe {
            at.write(point.0);
            value.write(point.1);
        }
        kResultOk
    }

    unsafe fn addPoint(&self, _: int32, _: ParamValue, _: *mut int32) -> tresult {
        kNotImplemented
    }
}

struct Changes(pub(super) Vec<ComWrapper<Points>>);

impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}

impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> int32 {
        self.0.len().try_into().unwrap()
    }

    /// The host still owns it.
    unsafe fn getParameterData(&self, index: int32) -> *mut IParamValueQueue {
        let points = &self.0[usize::try_from(index).unwrap()];
        points.as_com_ref().unwrap().as_ptr()
    }

    unsafe fn addParameterData(&self, _: *const ParamID, _: *mut int32) -> *mut IParamValueQueue {
        ptr::null_mut()
    }
}

struct Events(pub(super) Vec<Event>);

impl Class for Events {
    type Interfaces = (IEventList,);
}

impl IEventListTrait for Events {
    unsafe fn getEventCount(&self) -> int32 {
        self.0.len().try_into().unwrap()
    }

    unsafe fn getEvent(&self, index: int32, event: *mut Event) -> tresult {
        // SAFETY: there is room for one.
        unsafe { give(event, self.0.get(usize::try_from(index).unwrap()).copied()) }
    }

    unsafe fn addEvent(&self, _: *mut Event) -> tresult {
        kNotImplemented
    }
}

fn event(at: int32, kind: MediaTypes, what: Event__type0) -> Event {
    Event {
        busIndex: 0,
        sampleOffset: at,
        ppqPosition: 0.0,
        flags: 0,
        r#type: kind.try_into().unwrap(),
        __field0: what,
    }
}

pub(super) fn on(at: int32, key: int16) -> Event {
    let note = NoteOnEvent {
        channel: 0,
        pitch: key,
        tuning: 0.0,
        velocity: 0.8,
        length: 0,
        noteId: -1,
    };
    let what = Event__type0 { noteOn: note };
    event(at, EventTypes_::kNoteOnEvent, what)
}

pub(super) fn off(at: int32, key: int16) -> Event {
    let note = NoteOffEvent {
        channel: 0,
        pitch: key,
        velocity: 0.0,
        noteId: -1,
        tuning: 0.0,
    };
    let what = Event__type0 { noteOff: note };
    event(at, EventTypes_::kNoteOffEvent, what)
}

/// What comes with a block besides its sound.
#[derive(Default)]
pub(super) struct Said<'a> {
    pub(super) settings: &'a [(ParamID, &'a [(int32, ParamValue)])],
    pub(super) notes: &'a [Event],
    pub(super) song: Option<ProcessContext>,
}

impl Said<'_> {
    /// Give all of it to `process`, with these buses.
    pub(super) fn process(
        &self,
        plugin: &ComPtr<IAudioProcessor>,
        frames: usize,
        inputs: &mut [AudioBusBuffers],
        outputs: &mut [AudioBusBuffers],
    ) -> tresult {
        let points = self.settings.iter().map(|&(id, all)| {
            ComWrapper::new(Points {
                id,
                all: all.into(),
            })
        });
        let changes = ComWrapper::new(Changes(points.collect()));
        let events = ComWrapper::new(Events(self.notes.into()));
        let mut song = self.song;
        let mut data = ProcessData {
            processMode: 0,
            symbolicSampleSize: 0,
            numSamples: frames.try_into().unwrap(),
            numInputs: inputs.len().try_into().unwrap(),
            numOutputs: outputs.len().try_into().unwrap(),
            inputs: inputs.as_mut_ptr(),
            outputs: outputs.as_mut_ptr(),
            inputParameterChanges: changes.as_com_ref().unwrap().as_ptr(),
            outputParameterChanges: ptr::null_mut(),
            inputEvents: events.as_com_ref().unwrap().as_ptr(),
            outputEvents: ptr::null_mut(),
            processContext: song.as_mut().map_or(ptr::null_mut(), ptr::from_mut),
        };
        // SAFETY: all of it lives until this is over.
        unsafe { plugin.process(&raw mut data) }
    }
}

pub(super) fn two_sides(sides: &mut [*mut f32; 2]) -> AudioBusBuffers {
    AudioBusBuffers {
        numChannels: 2,
        // All of it is silent, which it would be wrong to leave like this.
        silenceFlags: 3,
        __field0: AudioBusBuffers__type0 {
            channelBuffers32: sides.as_mut_ptr(),
        },
    }
}

pub(super) fn factory() -> ComPtr<IPluginFactory> {
    // SAFETY: we own what it gives.
    unsafe { ComPtr::from_raw(GetPluginFactory()) }.expect("a factory")
}

pub(super) fn make<I: Interface>(class: &TUID) -> ComPtr<I> {
    let mut made = ptr::null_mut();
    // SAFETY: both ids are there, and what is made is of the second.
    let made = unsafe {
        let went = factory().createInstance(class.as_ptr(), I::IID.as_ptr().cast(), &raw mut made);
        assert_eq!(went, kResultOk);
        ComPtr::from_raw(made.cast::<I>())
    };
    made.expect("it is made")
}

/// The two halves, connected and ready to play. Dropping it takes them apart.
pub(super) struct Plugin {
    pub(super) component: ComPtr<IComponent>,
    pub(super) sound: ComPtr<IAudioProcessor>,
    pub(super) controller: ComPtr<IEditController>,
    pub(super) handler: ComWrapper<Handler>,
}

impl Plugin {
    pub(super) fn new(set: &[(ParamID, ParamValue)]) -> Self {
        let plugin = Self::with(true);
        plugin.flush(set);
        plugin.restart();
        plugin
    }

    /// It is set up in the order that the SDK's own host has.
    pub(super) fn with(makes_messages: bool) -> Self {
        let host = ComWrapper::new(Host { makes_messages });
        let host = host.to_com_ptr::<FUnknown>().unwrap();
        let handler = ComWrapper::new(Handler::default());
        let component: ComPtr<IComponent> = make(&PROCESSOR);
        let sound = component.cast::<IAudioProcessor>().unwrap();
        let mut id = [0; 16];
        // SAFETY: every pointer is to something that is there.
        let controller = unsafe {
            assert_eq!(component.initialize(host.as_ptr()), kResultOk);
            assert_eq!(component.getControllerClassId(&raw mut id), kResultOk);
            let controller: ComPtr<IEditController> = make(&id);
            assert_eq!(controller.initialize(host.as_ptr()), kResultOk);
            let handler = handler.as_com_ref().unwrap();
            let went = controller.setComponentHandler(handler.as_ptr());
            assert_eq!(went, kResultOk);
            controller
        };
        let plugin = Self {
            component,
            sound,
            controller,
            handler,
        };
        let (first, second) = plugin.ends();
        let mut setup = ProcessSetup {
            processMode: 0,
            symbolicSampleSize: 0,
            maxSamplesPerBlock: 1_024,
            sampleRate: RATE,
        };
        // SAFETY: the same.
        unsafe {
            assert_eq!(first.connect(second.as_ptr()), kResultOk);
            assert_eq!(second.connect(first.as_ptr()), kResultOk);
            assert_eq!(plugin.sound.setupProcessing(&raw mut setup), kResultOk);
            for (kind, direction) in [(0, 0), (0, 1), (1, 0)] {
                let went = plugin.component.activateBus(kind, direction, 0, 1);
                assert_eq!(went, kResultOk);
            }
        }
        plugin.restart();
        plugin
    }

    pub(super) fn ends(&self) -> (ComPtr<IConnectionPoint>, ComPtr<IConnectionPoint>) {
        let (first, second) = (self.component.cast(), self.controller.cast());
        (first.unwrap(), second.unwrap())
    }

    pub(super) fn restart(&self) {
        // SAFETY: plain calls, in the order that they have to be in.
        unsafe {
            self.sound.setProcessing(0);
            assert_eq!(self.component.setActive(0), kResultOk);
            assert_eq!(self.component.setActive(1), kResultOk);
            assert_eq!(self.sound.setProcessing(1), kResultOk);
        }
    }

    /// Turn settings in both halves, without any sound.
    pub(super) fn flush(&self, set: &[(ParamID, ParamValue)]) {
        for &(id, value) in set {
            let said = Said {
                settings: &[(id, &[(0, value)])],
                ..Said::default()
            };
            let went = said.process(&self.sound, 0, &mut [], &mut []);
            assert_eq!(went, kResultOk);
            self.tell(id, value);
        }
    }

    /// Tell the second half that something was turned.
    pub(super) fn tell(&self, id: ParamID, value: ParamValue) {
        // SAFETY: a plain call.
        let went = unsafe { self.controller.setParamNormalized(id, value) };
        assert_eq!(went, kResultOk);
    }

    pub(super) fn play(&self, heard: &[[f32; 2]], said: &Said<'_>) -> Vec<[f32; 2]> {
        let side = |side: usize| heard.iter().map(|frame| frame[side]).collect::<Vec<_>>();
        let (mut left, mut right) = (side(0), side(1));
        let mut out = [0; 2].map(|_| vec![UNTOUCHED; heard.len()]);
        let mut heard_at = [left.as_mut_ptr(), right.as_mut_ptr()];
        // The host gives a place for the side chain too, even while it is off.
        let mut nowhere = [ptr::null_mut(); 2];
        let mut inputs = [two_sides(&mut heard_at), two_sides(&mut nowhere)];
        let [out_left, out_right] = &mut out;
        let mut out_at = [out_left.as_mut_ptr(), out_right.as_mut_ptr()];
        let mut outputs = [two_sides(&mut out_at)];
        let went = said.process(&self.sound, heard.len(), &mut inputs, &mut outputs);
        assert_eq!(went, kResultOk);
        assert_eq!(outputs[0].silenceFlags, 0);
        out[0].iter().zip(&out[1]).map(|(&l, &r)| [l, r]).collect()
    }

    pub(super) fn latency(&self) -> uint32 {
        // SAFETY: a plain question.
        unsafe { self.sound.getLatencySamples() }
    }

    pub(super) fn text(&self, id: ParamID, value: ParamValue) -> String {
        let mut text = [0; 128];
        // SAFETY: there is room for the text.
        let went = unsafe {
            self.controller
                .getParamStringByValue(id, value, &raw mut text)
        };
        assert_eq!(went, kResultOk);
        words(&text)
    }

    pub(super) fn now(&self, id: ParamID) -> ParamValue {
        // SAFETY: a plain question.
        unsafe { self.controller.getParamNormalized(id) }
    }

    pub(super) fn state(&self) -> Vec<u8> {
        let stream = Stream::new(&[], 5);
        let to = stream.as_com_ref().unwrap();
        // SAFETY: the stream is there.
        assert_eq!(unsafe { self.component.getState(to.as_ptr()) }, kResultOk);
        lock(&stream.bytes).clone()
    }
}

impl Drop for Plugin {
    fn drop(&mut self) {
        let (first, second) = self.ends();
        // SAFETY: plain calls, in the order that they have to be in.
        unsafe {
            self.sound.setProcessing(0);
            self.component.setActive(0);
            first.disconnect(second.as_ptr());
            second.disconnect(first.as_ptr());
            self.component.terminate();
            self.controller.terminate();
        }
    }
}

pub(super) fn words(text: &[TChar]) -> String {
    let text: Vec<_> = text.iter().copied().take_while(|&unit| unit != 0).collect();
    String::from_utf16(&text).unwrap()
}

pub(super) fn letters(text: &[c_char]) -> String {
    let text = text.iter().take_while(|&&byte| byte != 0);
    text.map(|byte| char::from(byte.to_ne_bytes()[0])).collect()
}

pub(super) fn hex(id: &TUID) -> String {
    let byte = |byte: &c_char| format!("{:02X}", byte.to_ne_bytes()[0]);
    id.iter().map(byte).collect()
}
