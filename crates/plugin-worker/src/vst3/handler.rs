//! What a VST3 plugin can tell us from inside its own code.

use std::sync::{
    atomic::{
        AtomicBool, AtomicI32, AtomicU32, AtomicU64,
        Ordering::{Acquire, Relaxed, Release},
    },
    mpsc::SyncSender,
};

use super::TURNS;
use ::vst3::{
    Class,
    Steinberg::{
        FIDString, TBool,
        Vst::{
            IComponentHandler, IComponentHandler2, IComponentHandler2Trait, IComponentHandlerTrait,
            ParamID, ParamValue,
            RestartFlags_::{
                kIoChanged, kIoTitlesChanged, kLatencyChanged, kParamIDMappingChanged,
                kParamTitlesChanged, kParamValuesChanged, kPrefetchableSupportChanged,
                kReloadComponent,
            },
        },
        kInvalidArgument, kResultFalse, kResultOk, tresult,
    },
};
use engine::Movement;

#[cfg(target_os = "macos")]
use crate::plugin::{Pane, Size};
#[cfg(target_os = "macos")]
use ::vst3::{
    ComRef,
    Steinberg::{IPlugFrame, IPlugFrameTrait, IPlugView, IPlugViewTrait, ViewRect},
};
#[cfg(target_os = "macos")]
use std::rc::Rc;

/// A setting by its number, and what it was turned to, from 0 to 1.
pub(super) type Turned = (u32, f64);

/// One controller callback, ordered even for several on one sample.
#[derive(Clone, Copy, Debug)]
pub(super) struct Edit {
    pub(super) id: u32,
    pub(super) movement: Movement,
    pub(super) order: u64,
}

pub(super) type Shown = (u64, Turned);

pub(super) struct Showing<'a>(&'a AtomicBool);

impl Drop for Showing<'_> {
    fn drop(&mut self) {
        self.0.store(false, Release);
    }
}

/// Whatever needs the plugin to be stopped and started again.
const PORTS: i32 = kIoChanged | kIoTitlesChanged;
const AGAIN: i32 = kReloadComponent | PORTS | kLatencyChanged | kPrefetchableSupportChanged;

const VALUES: i32 = kParamValuesChanged;

/// Takes what somebody turns in the plugin's window to the half that makes
/// sound. The two halves can't be sure to know each other.
#[derive(Debug)]
pub(super) struct Handler {
    /// What the plugin wants to have done again.
    again: AtomicI32,
    ports: AtomicBool,
    changed: AtomicBool,
    /// One more than the number of the setting that was last turned. 0 if none was.
    touched: AtomicU64,
    to_sound: SyncSender<Edit>,
    /// The controller can call us back when told what to show.
    showing: AtomicBool,
    lost: AtomicBool,
    /// A display change can already be out of date by the time the
    /// main thread comes to show it. Keep recent knob numbers.
    order: AtomicU64,
    recent: Box<[AtomicU32]>,
    restored: AtomicU64,
}

/// What a plugin wants us to know.
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent VST3 restart flags and a dirty notification can arrive in any combination"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct News {
    /// It has to start again.
    pub(super) restart: bool,
    /// Includes steps, units and whether automation is allowed.
    pub(super) settings: bool,
    /// All of its settings can be somewhere else.
    pub(super) values: bool,
    /// It has something new to remember.
    pub(super) changed: bool,
    /// Somebody has turned this setting.
    pub(super) touched: Option<u32>,
}

impl Handler {
    pub(super) fn new(to_sound: SyncSender<Edit>) -> Self {
        Self {
            again: AtomicI32::new(0),
            ports: AtomicBool::new(false),
            changed: AtomicBool::new(false),
            touched: AtomicU64::new(0),
            to_sound,
            showing: AtomicBool::new(false),
            lost: AtomicBool::new(false),
            order: AtomicU64::new(0),
            recent: (0..TURNS).map(|_| AtomicU32::new(0)).collect(),
            restored: AtomicU64::new(0),
        }
    }

    /// Only a new scan on the stopped component can give the processing
    /// thread permission to use the buses again. Taking the news cannot.
    pub(super) fn read_ports(&self) {
        self.ports.store(false, Release);
    }

    pub(super) fn ports_changed(&self) -> bool {
        self.ports.load(Acquire)
    }

    pub(super) fn can_play(&self) -> bool {
        !self.ports_changed() && self.check_ids().is_ok()
    }

    /// The song can still name a setting that now does something else. A restart
    /// or a fresh list of settings cannot put the old numbers back.
    pub(super) fn check_ids(&self) -> Result<(), &'static str> {
        if self.again.load(Relaxed) & kParamIDMappingChanged != 0 {
            return Err("its setting numbers changed");
        }
        Ok(())
    }

    /// What has come up since the last time. A change of numbers lasts for
    /// the life of this instance, including on the thread that makes sound.
    pub(super) fn take(&self) -> Result<News, &'static str> {
        let again = self.again.fetch_and(kParamIDMappingChanged, Relaxed);
        self.check_ids()?;
        let (restart, values) = (again & AGAIN != 0, again & VALUES != 0);
        let changed = self.changed.swap(false, Relaxed) || values;
        let touched = self.touched.swap(0, Relaxed).checked_sub(1);
        Ok(News {
            settings: again & kParamTitlesChanged != 0,
            restart,
            values,
            changed,
            touched: touched.and_then(|touched| u32::try_from(touched).ok()),
        })
    }

    /// As if the plugin had asked to be started again.
    pub(super) fn start_again(&self) {
        self.again.fetch_or(AGAIN, Relaxed);
    }

    pub(super) fn showing(&self) -> Showing<'_> {
        self.showing.store(true, Release);
        Showing(&self.showing)
    }

    pub(super) fn restoring(&self) -> Showing<'_> {
        let guard = self.showing();
        let boundary = self.order.fetch_add(1, Release).wrapping_add(1);
        self.restored.store(boundary, Release);
        guard
    }

    pub(super) fn restored(&self) -> u64 {
        self.restored.load(Acquire)
    }

    pub(super) fn lost(&self) -> bool {
        self.lost.swap(false, Acquire)
    }

    pub(super) fn order(&self) -> u64 {
        self.order.load(Acquire)
    }

    fn recent(&self, order: u64) -> &AtomicU32 {
        let index = order % self.recent.len() as u64;
        &self.recent[usize::try_from(index).unwrap_or(0)]
    }

    pub(super) fn current(&self, order: u64, id: u32) -> bool {
        let now = self.order();
        if order < self.restored() || now.wrapping_sub(order) > self.recent.len() as u64 {
            return false;
        }
        !(order..now).any(|n| self.recent(n).load(Relaxed) == id)
    }

    fn post(&self, id: u32, movement: Movement) -> tresult {
        if self.showing.load(Acquire) {
            return kResultOk;
        }
        if id > ::vst3::Steinberg::Vst::kMaxParamId {
            return kInvalidArgument;
        }
        if let Movement::Value(value) = movement {
            if !(0.0..=1.0).contains(&value) {
                return kInvalidArgument;
            }
            self.touched.store(u64::from(id) + 1, Relaxed);
        }
        if movement != Movement::Begin {
            self.changed.store(true, Relaxed);
        }
        // Controller callbacks run on the main thread. Never wait for
        // the audio thread, including on a misbehaving plugin.
        let before = self.order();
        let order = before.wrapping_add(1);
        self.recent(before).store(id, Relaxed);
        self.order.store(order, Release);
        if self
            .to_sound
            .try_send(Edit {
                id,
                movement,
                order,
            })
            .is_err()
        {
            self.lost.store(true, Release);
            return kResultFalse;
        }
        kResultOk
    }
}

impl Class for Handler {
    type Interfaces = (IComponentHandler, IComponentHandler2);
}

impl IComponentHandlerTrait for Handler {
    unsafe fn beginEdit(&self, id: ParamID) -> tresult {
        self.post(id, Movement::Begin)
    }

    unsafe fn performEdit(&self, id: ParamID, value: ParamValue) -> tresult {
        self.post(id, Movement::Value(value))
    }

    unsafe fn endEdit(&self, id: ParamID) -> tresult {
        self.post(id, Movement::End)
    }

    unsafe fn restartComponent(&self, flags: i32) -> tresult {
        if flags & PORTS != 0 {
            self.ports.store(true, Release);
        }
        self.again.fetch_or(flags, Relaxed);
        if flags & kParamIDMappingChanged != 0 {
            return kResultFalse;
        }
        kResultOk
    }
}

impl IComponentHandler2Trait for Handler {
    unsafe fn setDirty(&self, state: TBool) -> tresult {
        if state != 0 {
            self.changed.store(true, Relaxed);
        }
        kResultOk
    }

    /// Only a musician opens windows.
    unsafe fn requestOpenEditor(&self, _: FIDString) -> tresult {
        kResultFalse
    }

    unsafe fn startGroupEdit(&self) -> tresult {
        kResultOk
    }

    unsafe fn finishGroupEdit(&self) -> tresult {
        kResultOk
    }
}

#[cfg(target_os = "macos")]
pub(super) fn size_of(place: &ViewRect) -> Size {
    let length = |from: i32, to: i32| u32::try_from(i64::from(to) - i64::from(from)).unwrap_or(0);
    Size {
        width: length(place.left, place.right),
        height: length(place.top, place.bottom),
    }
}

#[cfg(target_os = "macos")]
pub(super) fn place_of(size: Size) -> ViewRect {
    let end = |length: u32| i32::try_from(length).unwrap_or(i32::MAX);
    ViewRect {
        left: 0,
        top: 0,
        right: end(size.width),
        bottom: end(size.height),
    }
}

/// The window as the plugin sees it. Everything happens on the main thread.
#[cfg(target_os = "macos")]
pub(super) struct Frame(pub(super) Rc<dyn Pane>);

#[cfg(target_os = "macos")]
impl Class for Frame {
    type Interfaces = (IPlugFrame,);
}

#[cfg(target_os = "macos")]
impl IPlugFrameTrait for Frame {
    /// The plugin has to hear of its new size before this returns.
    unsafe fn resizeView(&self, view: *mut IPlugView, wanted: *mut ViewRect) -> tresult {
        // SAFETY: a plugin passes its own view and room for a size, or nothing.
        let (view, wanted) = unsafe { (ComRef::from_raw(view), wanted.as_ref()) };
        let (Some(view), Some(wanted)) = (view, wanted) else {
            return kInvalidArgument;
        };
        let size = size_of(wanted);
        if size.width == 0 || size.height == 0 {
            return kInvalidArgument;
        }
        self.0.resize(size);
        let mut place = place_of(size);
        // SAFETY: it is the plugin's own view, which has just called us.
        unsafe { view.onSize(&raw mut place) }
    }
}
