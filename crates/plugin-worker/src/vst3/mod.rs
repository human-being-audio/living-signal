//! Plugins in the VST3 format.
//!
//! A plugin has two halves: a component that makes sound, and a controller that
//! knows its settings and draws. They can be one object or two that hardly know
//! each other, so whatever one of them learns is passed on here.

#![expect(
    unsafe_code,
    reason = "every call into a plugin goes through a raw pointer"
)]

mod buses;
mod settings;

use std::{
    collections::HashMap,
    path::Path,
    sync::mpsc::{Receiver, SyncSender, sync_channel},
};
#[cfg(target_os = "macos")]
use std::{ffi::c_void, rc::Rc};

#[cfg(target_os = "macos")]
use crate::{
    plugin::{Pane, Size},
    vst3::handler::{Frame, place_of, size_of},
};
#[cfg(target_os = "macos")]
use ::vst3::Steinberg::{IPlugFrame, Vst::ViewType::kEditor, kPlatformTypeNSView};
use ::vst3::{
    ComPtr, ComWrapper,
    Steinberg::{
        FUnknown, IBStream, IPlugView, IPlugViewTrait, IPluginBaseTrait, TUID,
        Vst::{
            IAudioProcessor, IAudioProcessorTrait, IComponent, IComponentHandler, IComponentTrait,
            IConnectionPoint, IConnectionPointTrait, IEditController, IEditControllerTrait,
            MediaTypes, ParameterInfo,
            ParameterInfo_::ParameterFlags_::{kCanAutomate, kIsHidden, kIsReadOnly},
            ProcessModes_::{kOffline, kRealtime},
            ProcessSetup,
            SymbolicSampleSizes_::kSample32,
            kInfiniteTail,
        },
        kResultOk,
    },
};
use plugins::{Found, LONGEST, Press, Reading, Setting};

use crate::{
    Anything, HOST,
    plugin::{Asks, Plugin},
    vst3::{
        handler::{Edit, Handler, News, Shown},
        known::Known,
        module::{Class, Module},
        sound::{Held, Line, Playing},
    },
    vst3_objects::{Application, Stream, text, write_text},
};
use settings::{given, groups, value};

mod handler;
mod keys;
mod known;
mod module;
mod sound;

/// The bindings use signed enum constants on Windows and unsigned ones elsewhere.
/// VST3 takes these same bits as an int32.
const fn number(value: MediaTypes) -> i32 {
    i32::from_ne_bytes(value.to_ne_bytes())
}

/// How much can be turned before the other half hears of it.
const TURNS: usize = 1_024;

pub(crate) fn scan(path: &Path) -> Result<Vec<Found>, Anything> {
    let classes = Module::open(path)?.classes().into_iter();
    Ok(classes.map(|class| class.found).collect())
}

pub(crate) struct Vst3 {
    found: Found,
    component: ComPtr<IComponent>,
    processor: ComPtr<IAudioProcessor>,
    controller: Option<ComPtr<IEditController>>,
    /// Both halves are one object, which must not be told goodbye twice.
    is_one: bool,
    handler: ComWrapper<Handler>,
    /// Both ends of the line between the halves, if they have one.
    line: Option<[ComPtr<IConnectionPoint>; 2]>,
    view: Option<ComPtr<IPlugView>>,
    /// The half that makes the sound has said something to remember, or was given it.
    has_state: bool,
    is_offline: bool,
    /// Is here while it makes no sound.
    from_window: Option<Receiver<Edit>>,
    held: Option<Box<Held>>,
    to_window: SyncSender<Shown>,
    turned: Receiver<Shown>,
    known: Known,
    units: HashMap<u32, String>,
    _host: ComWrapper<Application>,
    _module: Module,
}

impl Vst3 {
    pub(crate) fn load(path: &Path, id: &str, offline: bool) -> Result<Self, Anything> {
        let module = Module::open(path)?;
        let mut classes = module.classes().into_iter();
        let class = classes.find(|class| class.found.id == id);
        let Class { id, found } = class.ok_or("it is not in that file")?;
        let application = Application::new(HOST);
        let host = given::<FUnknown, _>(&application);
        module.meet(host);

        let failed = "it could not be started";
        let component = module.make::<IComponent>(&id).ok_or(failed)?;
        // SAFETY: the host stays until the plugin is gone, here and below.
        if unsafe { component.initialize(host) } != kResultOk {
            return Err(failed.into());
        }
        let processor = component
            .cast::<IAudioProcessor>()
            .ok_or("it makes no sound")?;
        let (one, is_one) = (component.cast::<IEditController>(), true);
        let (controller, is_one) = match one {
            Some(one) => (Some(one), is_one),
            None => (controller(&module, &component, host), false),
        };
        let (to_sound, from_window) = sync_channel(TURNS);
        let (to_window, turned) = sync_channel(TURNS);
        let handler = ComWrapper::new(Handler::new(to_sound));
        let mut plugin = Self {
            found,
            component,
            processor,
            controller,
            is_one,
            handler,
            line: None,
            view: None,
            has_state: false,
            is_offline: offline,
            from_window: Some(from_window),
            held: None,
            to_window,
            turned,
            known: Known::default(),
            units: HashMap::new(),
            _host: application,
            _module: module,
        };
        plugin.connect();
        plugin.introduce()?;
        plugin.handler.check_ids()?;
        Ok(plugin)
    }

    /// Let the two halves know each other and us.
    fn connect(&mut self) {
        let Some(controller) = &self.controller else {
            return;
        };
        // SAFETY: we keep it for as long as the plugin.
        unsafe {
            controller.setComponentHandler(given::<IComponentHandler, _>(&self.handler));
        }
        let ends = [
            self.component.cast::<IConnectionPoint>(),
            controller.cast::<IConnectionPoint>(),
        ];
        if let ([Some(sound), Some(window)], false) = (&ends, self.is_one) {
            // SAFETY: both stay until they are told to let go of each other.
            unsafe {
                sound.connect(window.as_ptr());
                window.connect(sound.as_ptr());
            }
            self.line = Some([sound.clone(), window.clone()]);
        }
    }

    /// Show the controller how its other half is set.
    fn introduce(&mut self) -> Result<(), Anything> {
        if self.controller.is_none() {
            return Ok(());
        }
        let state = self.sound_state()?;
        if let Some(controller) = self.controller.as_ref().filter(|_| !state.is_empty()) {
            read(&state, |stream| {
                // SAFETY: the stream is there until this returns.
                unsafe { controller.setComponentState(stream) }
            });
        }
        Ok(())
    }

    /// What the half that makes sound remembers.
    ///
    /// Some have nothing, and say that they can't. That is only believed of one that
    /// has never had anything. From any other it is a failure, or whatever was kept of
    /// it would be lost.
    fn sound_state(&mut self) -> Result<Vec<u8>, Anything> {
        let stream = Stream::new(vec![]);
        // SAFETY: the stream is there until this returns.
        let went = unsafe { self.component.getState(given::<IBStream, _>(&stream)) };
        let state = stream.take();
        self.has_state |= !state.is_empty();
        if went != kResultOk && self.has_state {
            return Err("it could not say what to remember".into());
        }
        Ok(state)
    }
}

/// Make the half that knows the settings, if there is one.
fn controller(
    module: &Module,
    component: &ComPtr<IComponent>,
    host: *mut FUnknown,
) -> Option<ComPtr<IEditController>> {
    let mut id: TUID = [0; 16];
    // SAFETY: there is room for what it writes.
    if unsafe { component.getControllerClassId(&raw mut id) } != kResultOk {
        return None;
    }
    let controller = module.make::<IEditController>(&id)?;
    // SAFETY: the host stays until the plugin is gone.
    let went = unsafe { controller.initialize(host) };
    (went == kResultOk).then_some(controller)
}

/// Let someone read some bytes. `false` if they made no sense to them.
fn read(bytes: &[u8], reader: impl FnOnce(*mut IBStream) -> i32) -> bool {
    let stream = Stream::new(bytes.to_vec());
    reader(given::<IBStream, _>(&stream)) == kResultOk
}

/// Both states in one: how long the first is, that, and then the other.
fn joined(sound: &[u8], window: &[u8]) -> Result<Vec<u8>, Anything> {
    let length = u32::try_from(sound.len())?.to_le_bytes();
    Ok([&length, sound, window].concat())
}

/// `None` if nobody wrote it this way.
fn parted(state: &[u8]) -> Option<(&[u8], &[u8])> {
    let (length, rest) = state.split_first_chunk::<4>()?;
    rest.split_at_checked(usize::try_from(u32::from_le_bytes(*length)).ok()?)
}

fn automatable(info: &ParameterInfo) -> bool {
    info.id <= ::vst3::Steinberg::Vst::kMaxParamId
        && info.flags & (kIsHidden | kIsReadOnly | kCanAutomate) == kCanAutomate
        && info.defaultNormalizedValue.is_finite()
}

impl Plugin for Vst3 {
    type Sound = Playing;

    fn check(&self) -> Result<(), Anything> {
        self.handler.check_ids()?;
        Ok(())
    }

    fn found(&self) -> &Found {
        &self.found
    }

    /// They all go from 0 to 1 here, and only the plugin knows what that means.
    fn settings(&mut self) -> Vec<Setting> {
        let Some(controller) = &self.controller else {
            return vec![];
        };
        let groups = groups(controller);
        let settings = (0..self.count_settings()).filter_map(|index| {
            // SAFETY: it is only numbers, for which 0 is a value.
            let mut info: ParameterInfo = unsafe { std::mem::zeroed() };
            // SAFETY: there is room for what it writes.
            let went = unsafe { controller.getParameterInfo(index, &raw mut info) };
            if went != kResultOk || !automatable(&info) {
                return None;
            }
            // SAFETY: that is how it is called.
            let now = unsafe { controller.getParamNormalized(info.id) };
            let sane = |value: f64| value.is_finite().then(|| value.clamp(0.0, 1.0));
            let usual = sane(info.defaultNormalizedValue)?;
            Some(Setting {
                id: info.id,
                name: text(&info.title),
                group: groups.get(&info.unitId).cloned().unwrap_or_default(),
                steps: u32::try_from(info.stepCount).unwrap_or(0),
                least: 0.0,
                most: 1.0,
                usual,
                now: sane(now).unwrap_or(usual),
            })
        });
        settings.collect()
    }

    fn read(&mut self, setting: u32, wanted: Option<f64>) -> Option<Reading> {
        self.handler.check_ids().ok()?;
        // Not every plugin says so if it has none like that.
        self.known.has(setting).then_some(())?;
        let controller = self.controller.as_ref()?;
        let value = wanted.unwrap_or_else(|| value(controller, setting));
        if !value.is_finite() {
            return None;
        }
        let value = value.clamp(0.0, 1.0);
        let mut room = [0; 128];
        // SAFETY: there is room for what it writes.
        let went = unsafe { controller.getParamStringByValue(setting, value, &raw mut room) };
        let words = if went == kResultOk {
            text(&room).trim().to_owned()
        } else {
            String::new()
        };
        // Some have the unit in there, and others leave that to us.
        let unit = self.units.get(&setting).map_or("", String::as_str);
        let words = if words.is_empty() || unit.is_empty() || words.ends_with(unit) {
            words
        } else {
            format!("{words} {unit}")
        };
        Some(Reading { value, words })
    }

    fn understand(&mut self, setting: u32, typed: &str) -> Option<f64> {
        self.handler.check_ids().ok()?;
        // A null would end it early, and it would mean something else.
        let is_whole = self.known.has(setting) && !typed.contains('\0');
        is_whole.then_some(())?;
        let controller = self.controller.as_ref()?;
        let mut text = [0; 128];
        write_text(typed, &mut text);
        let mut value = f64::NAN;
        // SAFETY: the text ends, and there is room for what it writes.
        let went =
            unsafe { controller.getParamValueByString(setting, text.as_mut_ptr(), &raw mut value) };
        let value = (went == kResultOk && value.is_finite()).then_some(value)?;
        Some(value.clamp(0.0, 1.0))
    }

    fn save(&mut self) -> Result<Vec<u8>, Anything> {
        self.handler.check_ids()?;
        let (sound, window) = (self.sound_state()?, Stream::new(vec![]));
        if let Some(controller) = self.controller.as_ref().filter(|_| !self.is_one) {
            // SAFETY: the stream is there until this returns. Most have nothing
            // of their own to say.
            let _nothing = unsafe { controller.getState(given::<IBStream, _>(&window)) };
        }
        self.handler.check_ids()?;
        joined(&sound, &window.take())
    }

    fn restore(&mut self, state: &[u8]) -> Result<(), Anything> {
        self.handler.check_ids()?;
        let unknown = "it does not know what it remembered";
        let (sound, window) = parted(state).ok_or(unknown)?;
        let handler = self.handler.clone();
        let _restore = handler.restoring();
        if !sound.is_empty() {
            // SAFETY: the stream is there until this returns, here and below.
            let knows = read(sound, |stream| unsafe { self.component.setState(stream) });
            if !knows {
                return Err(unknown.into());
            }
            self.has_state = true;
        }
        if let Some(controller) = &self.controller {
            if !sound.is_empty() {
                // SAFETY: as above.
                read(sound, |stream| unsafe {
                    controller.setComponentState(stream)
                });
            }
            if !window.is_empty() {
                // SAFETY: as above.
                read(window, |stream| unsafe { controller.setState(stream) });
            }
        }
        if self.handler.take()?.restart {
            self.handler.start_again();
        }
        self.look_up();
        Ok(())
    }

    fn refresh(&mut self, sound: &mut Playing) -> Result<(), Anything> {
        self.handler.check_ids()?;
        self.check_buses(&sound.layout)?;
        self.known = Known::new(self.values());
        sound.line.known = self.known.clone();
        Ok(())
    }

    fn start(
        &mut self,
        rate: u32,
        patch: &plugins::Patch,
    ) -> Result<(Playing, u32, plugins::Panel), Anything> {
        self.handler.check_ids()?;
        let mode = if self.is_offline { kOffline } else { kRealtime };
        let mode = number(mode);
        self.arrange()?;
        // SAFETY: it is not active, and what is passed stays until this returns.
        let (latency, tail, layout) = unsafe {
            if self.processor.canProcessSampleSize(number(kSample32)) != kResultOk {
                return Err("it only works with twice the precision".into());
            }
            let mut setup = ProcessSetup {
                processMode: mode,
                symbolicSampleSize: number(kSample32),
                maxSamplesPerBlock: i32::try_from(LONGEST)?,
                sampleRate: rate.into(),
            };
            if self.processor.setupProcessing(&raw mut setup) != kResultOk {
                return Err("it could not get ready to play".into());
            }
            self.handler.read_ports();
            let layout = self.open_buses(patch)?;
            // Some answer that they have not done anything, and mean it well.
            self.component.setActive(1);
            let latency = self.processor.getLatencySamples();
            (latency, self.processor.getTailSamples(), layout)
        };
        let tail = usize::try_from(tail).ok().filter(|_| tail != kInfiniteTail);
        let from_window = self.from_window.take().ok_or("it plays already")?;
        // It can have others than the last time.
        self.known = Known::new(self.values());
        let line = Line {
            handler: self.handler.clone(),
            known: self.known.clone(),
            from_window,
            to_window: self.to_window.clone(),
        };
        let settings = usize::try_from(self.count_settings()).unwrap_or(0);
        let panel = layout.panel();
        let limits = (settings, tail);
        let held = self.held.take().unwrap_or_default();
        let playing = Playing::new(
            self.processor.clone(),
            line,
            (rate, mode),
            layout,
            limits,
            held,
        );
        // A request to restart while it starts is harmless. New numbers are not.
        if let Err(why) = self.handler.take() {
            self.stop(playing);
            return Err(why.into());
        }
        if let Err(why) = self.check_buses(&playing.layout) {
            self.stop(playing);
            return Err(why.into());
        }
        if self.handler.ports_changed() {
            self.stop(playing);
            return Err("its audio ports changed while starting".into());
        }
        Ok((playing, latency, panel))
    }

    fn stop(&mut self, sound: Playing) {
        self.from_window = Some(sound.line.from_window);
        self.held = Some(sound.held);
        // SAFETY: nobody uses it any more on the other thread.
        unsafe {
            self.component.setActive(0);
        }
    }

    fn look_after(&mut self) -> Asks {
        if let Some(controller) = &self.controller {
            for (order, (id, value)) in self.turned.try_iter().take(TURNS) {
                if !self.handler.current(order, id) {
                    continue;
                }
                let _show = self.handler.showing();
                if self.handler.check_ids().is_err() {
                    break;
                }
                // SAFETY: that is how it is called. It only shows it.
                unsafe {
                    controller.setParamNormalized(id, value);
                }
            }
        }
        let Ok(News {
            settings,
            restart,
            values,
            changed,
            touched,
        }) = self.handler.take()
        else {
            // The worker checks for a refusal before acting on any request.
            return Asks::default();
        };
        if values {
            self.look_up();
        }
        Asks {
            settings,
            restart,
            changed,
            size: None,
            touched,
        }
    }

    /// Only making it would tell, and that can take a while.
    fn has_view(&mut self) -> bool {
        self.controller.is_some()
    }

    #[cfg(target_os = "macos")]
    fn open_view(&mut self) -> Result<(Size, bool), Anything> {
        let nothing = "it has nothing to show";
        let controller = self.controller.as_ref().ok_or(nothing)?;
        // SAFETY: what comes back is ours.
        let view = unsafe { ComPtr::from_raw(controller.createView(kEditor)) };
        let view = view.ok_or(nothing)?;
        // SAFETY: that is how it is called.
        if unsafe { view.isPlatformTypeSupported(kPlatformTypeNSView) } != kResultOk {
            return Err("it can't be shown on this system".into());
        }
        // SAFETY: that is how it is called.
        let can_resize = unsafe { view.canResize() } == kResultOk;
        self.view = Some(view);
        let usual = Size {
            width: 640,
            height: 400,
        };
        Ok((self.view_size().unwrap_or(usual), can_resize))
    }

    #[cfg(target_os = "macos")]
    unsafe fn attach_view(
        &mut self,
        parent: *mut c_void,
        pane: Rc<dyn Pane>,
    ) -> Result<(), Anything> {
        let view = self.view.as_ref().ok_or("it has nothing to show")?;
        let frame = ComWrapper::new(Frame(pane)).to_com_ptr::<IPlugFrame>();
        let frame = frame.ok_or("it has nothing to show")?;
        // SAFETY: the view keeps the frame. Whoever calls this promises that the
        // parent is of this kind and stays.
        unsafe {
            view.setFrame(frame.as_ptr());
            if view.attached(parent, kPlatformTypeNSView) != kResultOk {
                return Err("it could not be shown".into());
            }
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn view_size(&mut self) -> Option<Size> {
        let mut place = place_of(Size::default());
        // SAFETY: there is room for what it writes.
        let went = unsafe { self.view.as_ref()?.getSize(&raw mut place) };
        let size = size_of(&place);
        (went == kResultOk && size.width > 0 && size.height > 0).then_some(size)
    }

    #[cfg(target_os = "macos")]
    fn fit_view(&mut self, size: Size) -> Size {
        let Some(view) = &self.view else { return size };
        let mut place = place_of(size);
        // SAFETY: there is room for what it writes.
        let went = unsafe { view.checkSizeConstraint(&raw mut place) };
        let fits = size_of(&place);
        if went == kResultOk && fits.width > 0 && fits.height > 0 {
            fits
        } else {
            size
        }
    }

    #[cfg(target_os = "macos")]
    fn resize_view(&mut self, size: Size) -> Result<(), Anything> {
        let view = self.view.as_ref().ok_or("it has nothing to show")?;
        let mut place = place_of(size);
        // SAFETY: the size is there until this returns.
        let went = unsafe { view.onSize(&raw mut place) };
        (went == kResultOk)
            .then_some(())
            .ok_or_else(|| "it stays as it is".into())
    }

    fn press(&mut self, press: &Press) -> bool {
        let Some(view) = &self.view else { return false };
        let Some((letter, code, held)) = keys::of(press) else {
            return false;
        };
        // SAFETY: that is how it is called. Whoever lets go of the key does so
        // right after.
        unsafe {
            let used = view.onKeyDown(letter, code, held) == kResultOk;
            view.onKeyUp(letter, code, held);
            used
        }
    }

    fn close_view(&mut self) {
        if let Some(view) = self.view.take() {
            // SAFETY: that is the order in which it is taken apart.
            unsafe {
                view.setFrame(std::ptr::null_mut());
                view.removed();
            }
        }
    }
}

impl Drop for Vst3 {
    /// It is put away the way it was put together, only backwards.
    fn drop(&mut self) {
        self.close_view();
        // SAFETY: it is not active any more, and nobody uses it after this.
        unsafe {
            if let Some([sound, window]) = self.line.take() {
                sound.disconnect(window.as_ptr());
                window.disconnect(sound.as_ptr());
            }
            if let Some(controller) = self.controller.take() {
                controller.setComponentHandler(std::ptr::null_mut());
                if !self.is_one {
                    controller.terminate();
                }
            }
            self.component.terminate();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_states_are_one_and_come_apart_again() {
        let both = joined(&[1, 2, 3], &[4, 5]).unwrap();
        assert_eq!(both, [3, 0, 0, 0, 1, 2, 3, 4, 5]);
        assert_eq!(parted(&both), Some((&[1, 2, 3][..], &[4, 5][..])));
        assert_eq!(parted(&[0, 0, 0, 0]), Some((&[][..], &[][..])));
        for nonsense in [&[][..], &[1, 0, 0], &[2, 0, 0, 0, 1], &[255; 9]] {
            assert_eq!(parted(nonsense), None);
        }
    }
}

#[cfg(test)]
mod remap;
