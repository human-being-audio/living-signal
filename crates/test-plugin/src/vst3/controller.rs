//! The half that knows what can be set.

use std::{
    ffi::c_char,
    ptr,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};

use vst3::{
    Class, ComPtr, ComRef, Interface,
    Steinberg::{
        FIDString, FUnknown, IBStream, IPlugView, IPluginBaseTrait, TUID,
        Vst::{
            BusDirection, CString, IAttributeListTrait, IComponentHandler, IComponentHandlerTrait,
            IConnectionPoint, IConnectionPointTrait, IEditController, IEditControllerTrait,
            IHostApplication, IHostApplicationTrait, IMessage, IMessageTrait, IUnitInfo,
            IUnitInfoTrait, MediaType, ParamID, ParamValue, ParameterInfo,
            ParameterInfo_::ParameterFlags_::{kCanAutomate, kIsHidden, kIsReadOnly},
            ProgramListID, ProgramListInfo,
            RestartFlags_::kLatencyChanged,
            String128, TChar, UnitID, UnitInfo, kNoParentUnitId, kNoProgramListId, kRootUnitId,
        },
        int16, int32, kInvalidArgument, kNotImplemented, kResultFalse, kResultOk, tresult,
    },
};

use super::{
    HELLO, MAGIC, N, SEVEN, give, keep, lock, normalized, plain,
    processor::{meet, part},
    read, setting, short, wide, write,
};
use crate::sound::{GAIN, MODE, NAMES, STEPS, Settings, USUAL};

/// The half that knows what can be set. The host tells it of everything that is
/// turned, because it can't ask the other half.
pub(super) struct Controller {
    settings: Settings,
    host: Mutex<Option<ComPtr<IHostApplication>>>,
    handler: Mutex<Option<ComPtr<IComponentHandler>>>,
    peer: Mutex<Option<ComPtr<IConnectionPoint>>>,
    /// What it said has arrived at the other half.
    is_connected: AtomicBool,
    echo: AtomicBool,
}

impl Class for Controller {
    type Interfaces = (IEditController, IConnectionPoint, IUnitInfo);
}

/// The unit of each setting, and the units themselves: their numbers, what they are
/// in, and their names.
const UNITS: [UnitID; 4] = [kRootUnitId, kRootUnitId, 7, 3];
const NAMED: [(UnitID, UnitID, &str); 3] = [
    (kRootUnitId, kNoParentUnitId, "Root"),
    (3, 7, "Odd"),
    (7, kRootUnitId, "Rare"),
];

impl IUnitInfoTrait for Controller {
    unsafe fn getUnitCount(&self) -> int32 {
        3
    }

    unsafe fn getUnitInfo(&self, index: int32, info: *mut UnitInfo) -> tresult {
        let unit = usize::try_from(index).ok().and_then(|at| NAMED.get(at));
        let about = unit.map(|&(id, parent, name)| UnitInfo {
            id,
            parentUnitId: parent,
            name: wide(name),
            programListId: kNoProgramListId,
        });
        // SAFETY: the host has room for one.
        unsafe { give(info, about) }
    }

    unsafe fn getProgramListCount(&self) -> int32 {
        0
    }

    unsafe fn getProgramListInfo(&self, _: int32, _: *mut ProgramListInfo) -> tresult {
        kNotImplemented
    }

    unsafe fn getProgramName(&self, _: ProgramListID, _: int32, _: *mut String128) -> tresult {
        kNotImplemented
    }

    unsafe fn getProgramInfo(
        &self,
        _: ProgramListID,
        _: int32,
        _: CString,
        _: *mut String128,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn hasProgramPitchNames(&self, _: ProgramListID, _: int32) -> tresult {
        kNotImplemented
    }

    unsafe fn getProgramPitchName(
        &self,
        _: ProgramListID,
        _: int32,
        _: int16,
        _: *mut String128,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn getSelectedUnit(&self) -> UnitID {
        kRootUnitId
    }

    unsafe fn selectUnit(&self, _: UnitID) -> tresult {
        kNotImplemented
    }

    unsafe fn getUnitByBus(
        &self,
        _: MediaType,
        _: BusDirection,
        _: int32,
        _: int32,
        _: *mut UnitID,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn setUnitProgramData(&self, _: int32, _: int32, _: *mut IBStream) -> tresult {
        kNotImplemented
    }
}

impl Controller {
    pub(super) fn new() -> Self {
        Self {
            settings: Settings::new(),
            host: Mutex::new(None),
            handler: Mutex::new(None),
            peer: Mutex::new(None),
            is_connected: AtomicBool::new(false),
            echo: AtomicBool::new(false),
        }
    }

    /// Have the host start the plugin again. This is only ever called while the host
    /// tells us something, which it does on its main thread.
    fn ask_for_restart(&self) {
        let handler = lock(&self.handler).clone();
        if let Some(handler) = handler {
            // SAFETY: we own a part of it. A host that says no has its reasons.
            let _refused = unsafe { handler.restartComponent(kLatencyChanged) };
        }
    }

    /// Say hello to the other half, with a message that the host has to make.
    fn greet(&self) -> Option<()> {
        let (host, peer) = (lock(&self.host).clone()?, lock(&self.peer).clone()?);
        let id: TUID = IMessage::IID.map(|byte| c_char::from_ne_bytes([byte]));
        let (mut class, mut interface, mut made) = (id, id, ptr::null_mut());
        // SAFETY: what is made is of the interface that was asked for, and ours.
        let message = unsafe {
            let went = host.createInstance(&raw mut class, &raw mut interface, &raw mut made);
            ComPtr::from_raw(made.cast::<IMessage>()).filter(|_| went == kResultOk)?
        };
        // SAFETY: both texts end, and the message still owns its words.
        let went = unsafe {
            message.setMessageID(HELLO.as_ptr());
            let words = ComRef::from_raw(message.getAttributes())?;
            [
                words.setInt(N.as_ptr(), SEVEN),
                peer.notify(message.as_ptr()),
            ]
        };
        (went == [kResultOk; 2]).then_some(())
    }
}

impl IPluginBaseTrait for Controller {
    unsafe fn initialize(&self, context: *mut FUnknown) -> tresult {
        // SAFETY: the host gives itself or nothing.
        let host = unsafe { ComRef::from_raw(context) }.and_then(|context| context.cast());
        keep(&self.host, host);
        kResultOk
    }

    /// Nothing of the host's may be kept after this.
    unsafe fn terminate(&self) -> tresult {
        keep(&self.host, None);
        keep(&self.handler, None);
        keep(&self.peer, None);
        self.is_connected.store(false, Relaxed);
        kResultOk
    }
}

impl IConnectionPointTrait for Controller {
    unsafe fn connect(&self, other: *mut IConnectionPoint) -> tresult {
        // SAFETY: the host gives one or nothing.
        let met = unsafe { meet(&self.peer, other) };
        if met == kResultOk {
            self.is_connected.store(self.greet().is_some(), Relaxed);
        }
        met
    }

    unsafe fn disconnect(&self, other: *mut IConnectionPoint) -> tresult {
        let parted = part(&self.peer, other);
        if parted == kResultOk {
            self.is_connected.store(false, Relaxed);
        }
        parted
    }

    /// The other half never says anything.
    unsafe fn notify(&self, _: *mut IMessage) -> tresult {
        kResultFalse
    }
}

impl IEditControllerTrait for Controller {
    unsafe fn setComponentState(&self, state: *mut IBStream) -> tresult {
        // SAFETY: the host gives a stream or nothing.
        let Some(bytes) = (unsafe { read(state) }) else {
            return kInvalidArgument;
        };
        if self.settings.restore(&bytes) {
            self.ask_for_restart();
        }
        kResultOk
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        // SAFETY: the host gives a stream or nothing.
        if unsafe { read(state) } == Some(MAGIC) {
            kResultOk
        } else {
            kInvalidArgument
        }
    }

    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        // SAFETY: the host gives a stream or nothing.
        unsafe { write(state, &MAGIC) }
    }

    unsafe fn getParameterCount(&self) -> int32 {
        4
    }

    unsafe fn getParameterInfo(&self, index: int32, info: *mut ParameterInfo) -> tresult {
        let id = ParamID::try_from(index).ok();
        let about = id.and_then(|id| Some((id, setting(id)?)));
        let about = about.map(|(id, which)| ParameterInfo {
            id,
            title: wide(NAMES[which]),
            shortTitle: wide(NAMES[which]),
            units: wide(if which == GAIN { "x" } else { "" }),
            stepCount: STEPS[which],
            defaultNormalizedValue: normalized(which, USUAL[which].into()),
            // The root has nothing but the first two.
            unitId: UNITS[which],
            flags: if self.settings.restricted() {
                match which {
                    0 => kCanAutomate | kIsReadOnly,
                    1 => 0,
                    2 => kCanAutomate | kIsHidden,
                    _ => kCanAutomate,
                }
            } else {
                kCanAutomate
            },
        });
        // SAFETY: the host has room for one.
        unsafe { give(info, about) }
    }

    unsafe fn getParamStringByValue(
        &self,
        id: ParamID,
        value: ParamValue,
        text: *mut String128,
    ) -> tresult {
        let said = setting(id).map(|which| {
            if which == MODE && !self.is_connected.load(Relaxed) {
                wide("unconnected")
            } else {
                wide(&format!("{:.2}", plain(which, value)))
            }
        });
        // SAFETY: the host has room for one.
        unsafe { give(text, said) }
    }

    unsafe fn getParamValueByString(
        &self,
        id: ParamID,
        text: *mut TChar,
        value: *mut ParamValue,
    ) -> tresult {
        if text.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: it ends, and nobody looks past its end.
        let units = (0..size_of::<String128>() / 2).map(|at| unsafe { text.add(at).read() });
        let units: Vec<_> = units.take_while(|&unit| unit != 0).collect();
        let said = String::from_utf16(&units).ok();
        if id == 0
            && let Some(text) = said.as_deref()
            && self.gesture(text)
        {
            return kResultFalse;
        }
        let said = said.and_then(|said| said.parse().ok());
        let said = setting(id).and_then(|which| Some(normalized(which, said?)));
        // SAFETY: the host has room for one.
        unsafe { give(value, said) }
    }

    unsafe fn normalizedParamToPlain(&self, id: ParamID, value: ParamValue) -> ParamValue {
        setting(id).map_or(value, |which| plain(which, value))
    }

    unsafe fn plainParamToNormalized(&self, id: ParamID, value: ParamValue) -> ParamValue {
        setting(id).map_or(value, |which| normalized(which, value))
    }

    unsafe fn getParamNormalized(&self, id: ParamID) -> ParamValue {
        let now = |which| normalized(which, self.settings.get(which).into());
        setting(id).map_or(0.0, now)
    }

    unsafe fn setParamNormalized(&self, id: ParamID, value: ParamValue) -> tresult {
        let Some(which) = setting(id) else {
            return kInvalidArgument;
        };
        if self.echo.load(Relaxed) && id == 0 {
            self.turn(value, true, true);
        }
        if self.settings.set(which, short(plain(which, value))) {
            self.ask_for_restart();
        }
        kResultOk
    }

    unsafe fn setComponentHandler(&self, handler: *mut IComponentHandler) -> tresult {
        // SAFETY: the host gives one or nothing.
        let handler = unsafe { ComRef::from_raw(handler) }.map(|handler| handler.to_com_ptr());
        keep(&self.handler, handler);
        kResultOk
    }

    /// It has no window.
    unsafe fn createView(&self, _: FIDString) -> *mut IPlugView {
        ptr::null_mut()
    }
}

/// Drive the controller callbacks from the main thread, even on a
/// computer with no display. Gain 3 is 0.75 in processor units.
impl Controller {
    fn gesture(&self, text: &str) -> bool {
        match text {
            "editor turn" => self.turn(0.75, true, true),
            "editor hold" => self.turn(0.75, true, false),
            "editor lift" => self.turn(0.75, false, true),
            "editor echo" => self.echo.store(true, Relaxed),
            _ => return false,
        }
        true
    }

    fn turn(&self, value: f64, begin: bool, end: bool) {
        let Some(handler) = lock(&self.handler).clone() else {
            return;
        };
        // SAFETY: a live handler, a known parameter and a normalized number.
        unsafe {
            if begin {
                handler.beginEdit(0);
                self.settings.set(GAIN, short(plain(GAIN, value)));
                handler.performEdit(0, value);
            }
            if end {
                handler.endEdit(0);
            }
        }
    }
}
