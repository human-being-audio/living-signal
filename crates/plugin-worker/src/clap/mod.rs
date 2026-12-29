//! Plugins in the CLAP format.

mod audio;
mod host;
mod input;
mod sound;

#[cfg(target_os = "macos")]
use std::{ffi::c_void, rc::Rc};
use std::{
    ffi::{CStr, CString},
    path::Path,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

#[cfg(target_os = "macos")]
use crate::plugin::Pane;
#[cfg(target_os = "macos")]
use clack_extensions::gui::Window;
use clack_extensions::{
    gui::{GuiApiType, GuiConfiguration, GuiSize, PluginGui},
    latency::PluginLatency,
    note_ports::{NoteDialect, NoteDialects, NotePortInfoBuffer, PluginNotePorts},
    params::{ParamInfoBuffer, ParamInfoFlags, PluginParams},
    render::{PluginRender, RenderMode},
    state::PluginState,
    timer::PluginTimer,
};
use clack_host::{
    factory::plugin::PluginFactory,
    plugin::{PluginDescriptor, features},
    prelude::*,
    stream::{InputStream, OutputStream},
};
use plugins::{Found, LONGEST, Reading, Setting};

use crate::{
    Anything, HOST,
    clap::{
        host::{Host, Main, Shared},
        input::Notes,
        sound::{Playing, Ports, Settings},
    },
    plugin::{Asks, Plugin, Size},
};

/// The most settings that are looked at. Some samplers have a few thousand.
const SETTINGS: u32 = 1 << 14;

/// It draws inside a window of ours, so that every plugin's looks the same.
const INSIDE: GuiConfiguration<'static> = GuiConfiguration {
    api_type: GuiApiType::COCOA,
    is_floating: false,
};

/// The first input is addressed by its index. A plugin can report
/// different ports on its next activation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct NotePort {
    id: ClapId,
    dialect: NoteDialect,
}

fn note_port(
    held: Option<NotePort>,
    first: Option<(ClapId, NoteDialects)>,
) -> Result<Option<NotePort>, &'static str> {
    if let Some(port) = held {
        // A release must be understood by the port that got the strike.
        if first.is_some_and(|(id, known)| id == port.id && known.supports(port.dialect)) {
            return Ok(held);
        }
        return Err("its note input changed while a key was down");
    }
    Ok(first.and_then(|(id, supported)| {
        let mut dialects = [NoteDialect::Clap, NoteDialect::Midi].into_iter();
        let dialect = dialects.find(|&d| supported.supports(d))?;
        Some(NotePort { id, dialect })
    }))
}

pub(crate) struct Clap {
    plugin: PluginInstance<Host>,
    notes: Option<Box<Notes>>,
    last_port: Option<NotePort>,
    found: Found,
}

/// Open a file with plugins in it.
fn open(path: &Path) -> Result<PluginEntry, Anything> {
    #[expect(unsafe_code, reason = "a plugin is code that anyone has written")]
    // SAFETY: there is no way to know what it does. That is why this is a process
    // of its own.
    let entry = unsafe { PluginEntry::load(path) };
    entry.map_err(|_| "it could not be opened".into())
}

fn factory(entry: &PluginEntry) -> Result<PluginFactory<'_>, Anything> {
    entry
        .get_plugin_factory()
        .ok_or_else(|| "there are no plugins in it".into())
}

pub(crate) fn scan(path: &Path) -> Result<Vec<Found>, Anything> {
    let entry = open(path)?;
    let factory = factory(&entry)?;
    Ok(factory.plugin_descriptors().filter_map(found).collect())
}

fn found(about: &PluginDescriptor) -> Option<Found> {
    let text = |text: Option<&CStr>| text.unwrap_or_default().to_string_lossy().into_owned();
    Some(Found {
        id: about.id()?.to_str().ok()?.to_owned(),
        name: text(about.name()),
        vendor: text(about.vendor()),
        version: text(about.version()),
        is_instrument: about
            .features()
            .any(|feature| feature == features::INSTRUMENT),
    })
}

impl Clap {
    pub(crate) fn load(path: &Path, id: &str, offline: bool) -> Result<Self, Anything> {
        let entry = open(path)?;
        let factory = factory(&entry)?;
        let id = CString::new(id)?;
        let mut all = factory.plugin_descriptors();
        let about = all.find(|about| about.id() == Some(&id));
        let found = about.and_then(found).ok_or("it is not in that file")?;
        let host = HostInfo::new(HOST, "", "", env!("CARGO_PKG_VERSION"))?;
        let plugin = PluginInstance::<Host>::new(
            |()| Shared::new(),
            |shared| Main::new(shared),
            &entry,
            &id,
            &host,
        );
        let mut plugin = plugin.map_err(|_| "it could not be started")?;
        if offline {
            let plugin = plugin.plugin_handle();
            if let Some(render) = plugin.get_extension::<PluginRender>() {
                // One that can't is as good as it ever is.
                let _refused = render.set(&plugin, RenderMode::Offline);
            }
        }
        Ok(Self {
            plugin,
            found,
            notes: None,
            last_port: None,
        })
    }

    /// Something that the plugin has asked for, which it only gets once.
    fn taken(&self, what: impl Fn(&Shared) -> &AtomicBool) -> bool {
        self.plugin
            .access_shared_handler(|shared| what(shared).swap(false, Relaxed))
    }

    fn ports(&mut self, patch: &plugins::Patch) -> Result<Ports, Anything> {
        let layout = self.audio(patch)?;
        let plugin = self.plugin.plugin_handle();
        let first = plugin.get_extension::<PluginNotePorts>().and_then(|notes| {
            if notes.count(&plugin, true) == 0 {
                return None;
            }
            let mut room = NotePortInfoBuffer::new();
            let port = notes.get(&plugin, 0, true, &mut room)?;
            Some((port.id, port.supported_dialects))
        });
        let held = self
            .last_port
            .filter(|_| self.notes.as_deref().is_some_and(Notes::held));
        self.last_port = note_port(held, first)?;
        Ok(Ports {
            layout,
            notes: self.last_port.map(|port| port.dialect),
        })
    }

    fn gui(&mut self) -> Option<(PluginGui, PluginMainThreadHandle<'_>)> {
        let plugin = self.plugin.plugin_handle();
        Some((plugin.get_extension::<PluginGui>()?, plugin))
    }
}

const fn ours(size: GuiSize) -> Size {
    let GuiSize { width, height } = size;
    Size { width, height }
}

#[cfg(target_os = "macos")]
const fn theirs(size: Size) -> GuiSize {
    let Size { width, height } = size;
    GuiSize { width, height }
}

impl Clap {
    /// Check the same permissions here as in the list in the window.
    fn ranges(&mut self) -> Settings {
        let plugin = self.plugin.plugin_handle();
        let Some(settings) = plugin.get_extension::<PluginParams>() else {
            return Settings::default();
        };
        let mut room = ParamInfoBuffer::default();
        let mut all = vec![];
        for index in 0..settings.count(&plugin).min(SETTINGS) {
            if let Some(info) = settings.get_info(&plugin, index, &mut room)
                && automatable(
                    info.flags,
                    [info.min_value, info.max_value, info.default_value],
                )
            {
                let stepped = info.flags.contains(ParamInfoFlags::IS_STEPPED);
                all.push((info.id.get(), [info.min_value, info.max_value], stepped));
            }
        }
        Settings::new(all)
    }
}

fn automatable(flags: ParamInfoFlags, [least, most, usual]: [f64; 3]) -> bool {
    flags.contains(ParamInfoFlags::IS_AUTOMATABLE)
        && !flags.intersects(ParamInfoFlags::IS_HIDDEN | ParamInfoFlags::IS_READONLY)
        && [least, most, usual].into_iter().all(f64::is_finite)
        && least <= most
}

impl Plugin for Clap {
    type Sound = Playing;

    fn check(&self) -> Result<(), Anything> {
        if self
            .plugin
            .access_shared_handler(|shared| shared.exhausted.load(Relaxed))
        {
            return Err("it ran out of note numbers".into());
        }
        Ok(())
    }

    fn found(&self) -> &Found {
        &self.found
    }

    fn settings(&mut self) -> Vec<Setting> {
        let plugin = self.plugin.plugin_handle();
        let Some(settings) = plugin.get_extension::<PluginParams>() else {
            return vec![];
        };
        let mut room = ParamInfoBuffer::default();
        let mut all = vec![];
        for index in 0..settings.count(&plugin).min(SETTINGS) {
            let Some(info) = settings.get_info(&plugin, index, &mut room) else {
                continue;
            };
            if !automatable(
                info.flags,
                [info.min_value, info.max_value, info.default_value],
            ) {
                continue;
            }
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "it is a small whole number, or as near as it gets"
            )]
            let steps = if info.flags.contains(ParamInfoFlags::IS_STEPPED) {
                (info.max_value - info.min_value).round() as u32
            } else {
                0
            };
            let setting = Setting {
                id: info.id.get(),
                name: String::from_utf8_lossy(info.name).into_owned(),
                group: String::from_utf8_lossy(info.module).into_owned(),
                steps,
                least: info.min_value,
                most: info.max_value,
                usual: info.default_value,
                now: info.default_value,
            };
            let now = settings.get_value(&plugin, info.id);
            let now = now.filter(|now| now.is_finite()).unwrap_or(setting.usual);
            all.push(Setting { now, ..setting });
        }
        all
    }

    fn read(&mut self, setting: u32, value: Option<f64>) -> Option<Reading> {
        let plugin = self.plugin.plugin_handle();
        let settings = plugin.get_extension::<PluginParams>()?;
        let id = ClapId::from_raw(setting)?;
        let now = settings.get_value(&plugin, id)?;
        let value = value.unwrap_or(now);
        if !value.is_finite() {
            return None;
        }
        let mut room = [0; 256];
        let words = settings.value_to_text(&plugin, id, value, &mut room);
        let words = words.map(|words| String::from_utf8_lossy(words).trim().to_owned());
        let words = words.unwrap_or_default();
        Some(Reading { value, words })
    }

    fn understand(&mut self, setting: u32, typed: &str) -> Option<f64> {
        let plugin = self.plugin.plugin_handle();
        let settings = plugin.get_extension::<PluginParams>()?;
        let id = ClapId::from_raw(setting)?;
        settings.get_value(&plugin, id)?;
        let typed = CString::new(typed).ok()?;
        settings.text_to_value(&plugin, id, &typed)
    }

    fn save(&mut self) -> Result<Vec<u8>, Anything> {
        let plugin = self.plugin.plugin_handle();
        let mut saved = vec![];
        if let Some(state) = plugin.get_extension::<PluginState>() {
            let mut to = OutputStream::from_writer(&mut saved);
            let went = state.save(&plugin, &mut to);
            went.map_err(|_| "it could not say what to remember")?;
        }
        Ok(saved)
    }

    fn restore(&mut self, mut state: &[u8]) -> Result<(), Anything> {
        let plugin = self.plugin.plugin_handle();
        let extension = plugin.get_extension::<PluginState>();
        let extension = extension.ok_or("it remembers nothing")?;
        let mut from = InputStream::from_reader(&mut state);
        let went = extension.load(&plugin, &mut from);
        self.taken(|shared| &shared.changed);
        went.map_err(|_| "it does not know what it remembered".into())
    }

    fn refresh(&mut self, sound: &mut Playing) -> Result<(), Anything> {
        sound.settings = self.ranges();
        Ok(())
    }

    fn start(
        &mut self,
        rate: u32,
        patch: &plugins::Patch,
    ) -> Result<(Playing, u32, plugins::Panel), Anything> {
        let configuration = PluginAudioConfiguration {
            sample_rate: rate.into(),
            min_frames_count: 1,
            max_frames_count: LONGEST.try_into()?,
        };
        let ports = self.ports(patch)?;
        let panel = ports.layout.panel();
        let sound = self.plugin.activate(|_, _| (), configuration);
        let sound = sound.map_err(|_| "it could not get ready to play")?;
        let plugin = self.plugin.plugin_handle();
        let latency = plugin.get_extension::<PluginLatency>();
        let latency = latency.map_or(0, |latency| latency.get(&plugin));
        // Asking for that while it does it is only polite.
        self.taken(|shared| &shared.restart);
        let ranges = self.ranges();
        let notes = self.notes.take().unwrap_or_default();
        Ok((Playing::new(sound, ports, ranges, notes), latency, panel))
    }

    fn stop(&mut self, sound: Playing) {
        let (stopped, notes) = sound.stop();
        self.notes = Some(notes);
        self.plugin.deactivate(stopped);
    }

    fn look_after(&mut self) -> Asks {
        if self.taken(|shared| &shared.callback) {
            self.plugin.call_on_main_thread_callback();
        }
        #[expect(
            clippy::redundant_closure_for_method_calls,
            reason = "the method is not general enough about how long it lives"
        )]
        let due = self.plugin.access_handler(|main| main.due());
        if !due.is_empty() {
            let plugin = self.plugin.plugin_handle();
            if let Some(timer) = plugin.get_extension::<PluginTimer>() {
                for id in due {
                    timer.on_timer(&plugin, id);
                }
            }
        }
        let plugin = &self.plugin;
        let size = plugin.access_shared_handler(|shared| shared.size.swap(0, Relaxed));
        let touched = plugin.access_shared_handler(|shared| shared.touched.swap(0, Relaxed));
        let touched = touched.checked_sub(1);
        Asks {
            settings: self.taken(|shared| &shared.settings),
            restart: self.taken(|shared| &shared.restart),
            changed: self.taken(|shared| &shared.changed),
            size: (size != 0).then(|| ours(GuiSize::unpack_from_u64(size))),
            touched: touched.and_then(|touched| u32::try_from(touched).ok()),
        }
    }

    fn has_view(&mut self) -> bool {
        self.gui()
            .is_some_and(|(gui, plugin)| gui.is_api_supported(&plugin, INSIDE))
    }

    #[cfg(target_os = "macos")]
    fn open_view(&mut self) -> Result<(Size, bool), Anything> {
        let (gui, plugin) = self.gui().ok_or("it has nothing to show")?;
        gui.create(&plugin, INSIDE)?;
        let size = gui.get_size(&plugin).unwrap_or(GuiSize {
            width: 640,
            height: 400,
        });
        Ok((ours(size), gui.can_resize(&plugin)))
    }

    #[cfg(target_os = "macos")]
    #[expect(unsafe_code, reason = "a window can only be passed on that way")]
    unsafe fn attach_view(&mut self, parent: *mut c_void, _: Rc<dyn Pane>) -> Result<(), Anything> {
        let (gui, plugin) = self.gui().ok_or("it has nothing to show")?;
        // SAFETY: whoever calls this promises that it is one, and that it stays.
        let window = unsafe { Window::from_cocoa_nsview(parent) };
        // SAFETY: the same.
        unsafe { gui.set_parent(&plugin, window) }?;
        // Some only say after this that they can't, and show themselves anyway.
        let _shown_already = gui.show(&plugin);
        Ok(())
    }

    #[cfg(target_os = "macos")]
    fn view_size(&mut self) -> Option<Size> {
        let (gui, plugin) = self.gui()?;
        gui.get_size(&plugin).map(ours)
    }

    #[cfg(target_os = "macos")]
    fn fit_view(&mut self, size: Size) -> Size {
        let gui = self.gui();
        let fits = gui.and_then(|(gui, plugin)| gui.adjust_size(&plugin, theirs(size)));
        fits.map_or(size, ours)
    }

    #[cfg(target_os = "macos")]
    fn resize_view(&mut self, size: Size) -> Result<(), Anything> {
        let (gui, plugin) = self.gui().ok_or("it has nothing to show")?;
        Ok(gui.set_size(&plugin, theirs(size))?)
    }

    fn close_view(&mut self) {
        if let Some((gui, plugin)) = self.gui() {
            let _hidden_already = gui.hide(&plugin);
            gui.destroy(&plugin);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restart_keeps_the_address_of_a_held_key_or_refuses_the_port() {
        let id = ClapId::new(17);
        let other = ClapId::new(18);
        let both = NoteDialects::MIDI | NoteDialects::CLAP;
        let native = Some(NotePort {
            id,
            dialect: NoteDialect::Clap,
        });
        let midi = Some(NotePort {
            id,
            dialect: NoteDialect::Midi,
        });
        assert_eq!(note_port(None, Some((id, both))), Ok(native));
        assert_eq!(note_port(midi, Some((id, both))), Ok(midi));
        assert_eq!(note_port(native, Some((id, both))), Ok(native));
        note_port(native, Some((id, NoteDialects::MIDI))).unwrap_err();
        note_port(midi, Some((id, NoteDialects::CLAP))).unwrap_err();
        note_port(native, Some((other, both))).unwrap_err();
        note_port(midi, None).unwrap_err();
        assert_eq!(note_port(None, Some((id, NoteDialects::MIDI))), Ok(midi));
        assert_eq!(note_port(None, Some((id, NoteDialects::MIDI2))), Ok(None));
        assert_eq!(note_port(None, None), Ok(None));
    }
}
