//! The plugin as a CLAP.

mod ports;

use std::{
    ffi::CStr,
    fmt::Write as _,
    io::{Read, Write as _},
    sync::atomic::{AtomicU32, Ordering},
};

use clack_extensions::{
    audio_ports::PluginAudioPorts,
    audio_ports_activation::PluginAudioPortsActivation,
    latency::{PluginLatency, PluginLatencyImpl},
    note_ports::{
        NoteDialect, NotePortInfo, NotePortInfoWriter, PluginNotePorts, PluginNotePortsImpl,
    },
    params::{
        ParamDisplayWriter, ParamInfo, ParamInfoFlags, ParamInfoWriter, PluginAudioProcessorParams,
        PluginMainThreadParams, PluginParams,
    },
    state::{PluginState, PluginStateImpl},
};
use clack_plugin::{
    events::{
        Pckn, UnknownEvent,
        event_types::{NoteExpressionType, TransportFlags},
        spaces::CoreEventSpace,
    },
    prelude::*,
    process::audio::ChannelPair,
    stream::{InputStream, OutputStream},
    utils::Cookie,
};

use crate::sound::{
    self, GROUPS, MOST, NAME, NAMES, STEPS, Settings, Song, Told, Touch, USUAL, VENDOR, VERSION,
};

struct Test;

struct Shared<'a> {
    host: HostSharedHandle<'a>,
    settings: Settings,
    editor: AtomicU32,
    /// Two ways for an event-only plugin to say there is no audio.
    routes: Option<crate::routes::Routes>,
    audio_ports: Option<String>,
    /// After one piece leave the right channel unwritten.
    only_left: bool,
    /// How late it is since it was last started.
    latency: AtomicU32,
}

impl Shared<'_> {
    fn set(&self, which: usize, value: f32) {
        if self.settings.set(which, value) {
            self.host.request_restart();
        }
    }
}

impl<'a> PluginShared<'a> for Shared<'a> {}

struct MainThread<'a> {
    shared: &'a Shared<'a>,
}

impl<'a> PluginMainThread<'a, Shared<'a>> for MainThread<'a> {}

struct Processor<'a> {
    shared: &'a Shared<'a>,
    sound: sound::Sound,
    voices: Voices,
    room: Vec<crate::routes::Sample>,
}

/// A held note and the last one still dying away. Both can be tuned.
#[derive(Default)]
struct Voices {
    held: Option<Pckn>,
    tail: Option<Pckn>,
}

impl Plugin for Test {
    type AudioProcessor<'a> = Processor<'a>;
    type Shared<'a> = Shared<'a>;
    type MainThread<'a> = MainThread<'a>;

    fn declare_extensions(builder: &mut PluginExtensions<Self>, shared: Option<&Shared<'_>>) {
        if shared.and_then(|s| s.audio_ports.as_deref()) != Some("absent") {
            builder.register::<PluginAudioPorts>();
        }
        if shared
            .and_then(|s| s.routes.as_ref())
            .is_some_and(|r| r.mode != "always")
        {
            builder.register::<PluginAudioPortsActivation>();
        }
        builder
            .register::<PluginLatency>()
            .register::<PluginNotePorts>()
            .register::<PluginParams>()
            .register::<PluginState>();
    }
}

impl DefaultPluginFactory for Test {
    fn get_descriptor() -> PluginDescriptor {
        use clack_plugin::plugin::features::{INSTRUMENT, STEREO};
        PluginDescriptor::new("test.exact", NAME)
            .with_vendor(VENDOR)
            .with_version(VERSION)
            .with_features([INSTRUMENT, STEREO])
    }

    fn new_shared(host: HostSharedHandle<'_>) -> Result<Shared<'_>, PluginError> {
        Ok(Shared {
            host,
            settings: Settings::new(),
            editor: AtomicU32::new(0),
            routes: crate::routes::Routes::open(15),
            audio_ports: std::env::var("EXACT_AUDIO_PORTS").ok(),
            only_left: std::env::var_os("EXACT_ONLY_LEFT").is_some(),
            latency: AtomicU32::new(0),
        })
    }

    fn new_main_thread<'a>(
        _: HostMainThreadHandle<'a>,
        shared: &'a Shared<'a>,
    ) -> Result<MainThread<'a>, PluginError> {
        Ok(MainThread { shared })
    }
}

impl<'a> PluginAudioProcessor<'a, Shared<'a>, MainThread<'a>> for Processor<'a> {
    fn activate(
        _: HostAudioProcessorHandle<'a>,
        _: &MainThread<'a>,
        shared: &'a Shared<'a>,
        config: PluginAudioConfiguration,
    ) -> Result<Self, PluginError> {
        let latency = shared.settings.latency();
        shared.latency.store(latency, Ordering::Relaxed);
        let longest = config.max_frames_count as usize;
        Ok(Self {
            shared,
            sound: sound::Sound::new(latency, longest, config.sample_rate),
            voices: Voices::default(),
            room: vec![
                crate::routes::Sample::default();
                if shared.routes.is_some() { longest } else { 0 }
            ],
        })
    }

    fn process(
        &mut self,
        process: Process,
        mut audio: Audio,
        events: Events,
    ) -> Result<ProcessStatus, PluginError> {
        let shared = self.shared;
        if let Some(routes) = &shared.routes {
            return ports::play(routes, audio, &mut self.room);
        }
        let song = process.transport.map(|transport| Song {
            is_playing: transport.flags.contains(TransportFlags::IS_PLAYING),
            beat: transport.song_pos_beats.to_float(),
            tempo: transport.tempo,
            tempo_inc: transport.tempo_inc,
        });
        let mut editor = shared.gesture(events.output, audio.frames_count());
        let mut input = events
            .input
            .iter()
            .filter_map(|event| Some((event.header().time(), told(event, &mut self.voices)?)))
            .peekable();
        let told = std::iter::from_fn(|| {
            if let Some((at, _)) = &editor
                && input.peek().is_none_or(|(time, _)| time > at)
            {
                return editor.take();
            }
            input.next()
        });
        let set = |which, value| shared.set(which, value);
        if shared.audio_ports.is_some()
            && (audio.input_port_count() != 0 || audio.output_port_count() != 0)
        {
            return Err(PluginError::Message("unexpected audio ports"));
        }
        let frames = audio.frames_count();
        self.sound.plan(frames, song, &shared.settings, told, set);
        let is_nonsense = shared.settings.make_trouble();
        if audio.output_port_count() == 0 {
            return Ok(ProcessStatus::Continue);
        }
        let mut port = audio.port_pair(0).ok_or(PluginError::Message("no port"))?;
        let mut channels = port
            .channels()?
            .into_f32()
            .ok_or(PluginError::Message("only 32 bits"))?;
        for side in 0..2 {
            if side == 1 && shared.only_left && process.steady_time != Some(0) {
                continue;
            }
            let (heard, out) = match channels.channel_pair(side) {
                Some(ChannelPair::InputOutput(heard, out)) => (Some(heard), out),
                Some(ChannelPair::InPlace(out) | ChannelPair::OutputOnly(out)) => (None, out),
                Some(ChannelPair::InputOnly(_)) | None => continue,
            };
            self.sound.play(side, heard, out, is_nonsense);
        }
        if shared.settings.fails() {
            return Err(PluginError::Message("asked to fail"));
        }
        Ok(if self.shared.settings.goes_on() {
            ProcessStatus::Continue
        } else {
            ProcessStatus::ContinueIfNotQuiet
        })
    }

    fn reset(&mut self) {
        self.sound.reset();
        self.voices = Voices::default();
    }
}

/// What an event says, if it matters to this plugin.
fn told(event: &UnknownEvent, voices: &mut Voices) -> Option<Told> {
    let press = |velocity| Touch {
        velocity,
        tuning: 0.0,
    };
    match event.as_core_event()? {
        CoreEventSpace::NoteOn(on) => {
            voices.held = Some(on.pckn());
            let key = on.key().into_specific();
            Some(Told::NoteOn(key, press(on.velocity())))
        }
        CoreEventSpace::NoteOff(off) => {
            let note = voices.held.filter(|held| held.matches(&off.pckn()))?;
            voices.tail = voices.held.take();
            let key = note.key.into_specific();
            Some(Told::NoteOff(key, off.velocity(), None))
        }
        CoreEventSpace::NoteExpression(tuned) => {
            let is_it = tuned.expression_type() == Some(NoteExpressionType::Tuning);
            let matches = |note: Pckn| note.matches(&tuned.pckn());
            is_it.then(|| Told::Tuned {
                tuning: tuned.value(),
                held: voices.held.is_some_and(matches),
                tail: voices.tail.is_some_and(matches),
            })
        }
        CoreEventSpace::Midi(midi) if midi.port_index() == 0 => {
            let [status, key, byte] = midi.data();
            let key = Some(u16::from(key));
            let velocity = f64::from(byte) / 127.0;
            match status {
                0x90 if byte != 0 => Some(Told::NoteOn(key, press(velocity))),
                0x80 | 0x90 => Some(Told::NoteOff(key, velocity, None)),
                _ => None,
            }
        }
        CoreEventSpace::ParamValue(to) => {
            #[expect(clippy::cast_possible_truncation, reason = "they are small numbers")]
            let value = to.value() as f32;
            Some(Told::Set(to.param_id()?.get() as usize, value))
        }
        _ => None,
    }
}

impl PluginNotePortsImpl for MainThread<'_> {
    fn count(&self, is_input: bool) -> u32 {
        u32::from(is_input)
    }

    fn get(&self, _: u32, _: bool, writer: &mut NotePortInfoWriter) {
        let dialect = if std::env::var_os("EXACT_MIDI_ONLY").is_some() {
            NoteDialect::Midi
        } else {
            NoteDialect::Clap
        };
        writer.set(&NotePortInfo {
            id: ClapId::new(0),
            name: b"Notes",
            supported_dialects: dialect.into(),
            preferred_dialect: Some(dialect),
        });
    }
}

impl PluginLatencyImpl for MainThread<'_> {
    fn get(&self) -> u32 {
        self.shared.latency.load(Ordering::Relaxed)
    }
}

impl PluginStateImpl for MainThread<'_> {
    fn save(&self, output: &mut OutputStream) -> Result<(), PluginError> {
        if self.shared.settings.refuses() {
            return Err(PluginError::Message("cannot save"));
        }
        output.write_all(&self.shared.settings.bytes())?;
        Ok(())
    }

    fn load(&self, input: &mut InputStream) -> Result<(), PluginError> {
        for which in 0..NAMES.len() {
            let mut value = [0; 4];
            input.read_exact(&mut value)?;
            self.shared.set(which, f32::from_le_bytes(value));
        }
        Ok(())
    }
}

impl PluginMainThreadParams for MainThread<'_> {
    fn count(&self) -> u32 {
        4
    }

    fn get_info(&self, index: u32, info: &mut ParamInfoWriter) {
        let which = index as usize;
        if let Some(name) = NAMES.get(which) {
            info.set(&ParamInfo {
                id: ClapId::new(index),
                flags: if self.shared.settings.restricted() && which < 3 {
                    match which {
                        0 => ParamInfoFlags::IS_AUTOMATABLE | ParamInfoFlags::IS_READONLY,
                        1 => ParamInfoFlags::empty(),
                        _ => ParamInfoFlags::IS_AUTOMATABLE | ParamInfoFlags::IS_HIDDEN,
                    }
                } else if STEPS[which] > 0 {
                    ParamInfoFlags::IS_AUTOMATABLE | ParamInfoFlags::IS_STEPPED
                } else {
                    ParamInfoFlags::IS_AUTOMATABLE
                },
                cookie: Cookie::default(),
                name: name.as_bytes(),
                module: GROUPS[which].as_bytes(),
                min_value: 0.0,
                max_value: MOST[which].into(),
                default_value: USUAL[which].into(),
            });
        }
    }

    fn get_value(&self, id: ClapId) -> Option<f64> {
        let which = id.get() as usize;
        (which < NAMES.len()).then(|| self.shared.settings.get(which).into())
    }

    fn value_to_text(
        &self,
        _: ClapId,
        value: f64,
        writer: &mut ParamDisplayWriter,
    ) -> std::fmt::Result {
        write!(writer, "{value:.2}")
    }

    fn text_to_value(&self, id: ClapId, text: &CStr) -> Option<f64> {
        let text = text.to_str().ok()?;
        if id.get() == 0
            && let Some(action) = editor_request(text)
        {
            self.shared.editor.store(action, Ordering::Release);
            return None;
        }
        text.parse().ok()
    }

    fn flush(&self, input: &InputEvents, _: &mut OutputEvents) {
        for event in input {
            if let Some(Told::Set(which, value)) = told(event, &mut Voices::default()) {
                self.shared.set(which, value);
            }
        }
    }
}

impl PluginAudioProcessorParams for Processor<'_> {
    fn flush(&mut self, input: &InputEvents, _: &mut OutputEvents) {
        let shared = self.shared;
        let events = input.iter();
        for told in events.filter_map(|event| told(event, &mut self.voices)) {
            self.sound
                .hear(told, &mut |which, value| shared.set(which, value));
        }
    }
}

clack_export_entry!(SinglePluginEntry<Test>);

/// Test commands let another process use the real callback without
/// opening a window. No setting or state changes on this thread.
fn editor_request(text: &str) -> Option<u32> {
    match text {
        "editor turn" => Some(1),
        "editor hold" => Some(2),
        "editor lift" => Some(3),
        "editor veto" => Some(4),
        _ => None,
    }
}

impl Shared<'_> {
    fn gesture(&self, output: &mut OutputEvents, frames: u32) -> Option<(u32, Told)> {
        use clack_plugin::events::{
            EventFlags,
            event_types::{ParamGestureBeginEvent, ParamGestureEndEvent, ParamValueEvent},
        };
        if frames == 0 {
            return None;
        }
        let action = self.editor.swap(0, Ordering::Acquire);
        if action == 0 {
            return None;
        }
        let id = ClapId::new(0);
        let at = 17.min(frames - 1);
        if action != 3 {
            output.try_push(ParamGestureBeginEvent::new(at, id)).ok()?;
            let mut value = ParamValueEvent::new(at, id, Pckn::match_all(), 3.0);
            if action == 4 {
                value.set_flags(EventFlags::DONT_RECORD);
            }
            output.try_push(value).ok()?;
        }
        if action != 2 {
            output.try_push(ParamGestureEndEvent::new(at, id)).ok()?;
        }
        (action != 3).then_some((at, Told::Set(sound::GAIN, 3.0)))
    }
}
