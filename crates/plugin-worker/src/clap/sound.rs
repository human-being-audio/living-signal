//! The part of a CLAP plugin that makes sound.

mod notice;

use crate::gesture::Hands;
use notice::Notice;
use std::{sync::atomic::Ordering::Relaxed, thread};

use super::input::{Input, Notes};
use clack_extensions::{
    note_ports::NoteDialect,
    params::PluginParams,
    tail::{PluginTail, TailLength},
};
use clack_host::{
    events::{
        EventFlags,
        event_types::{TransportEvent, TransportFlags},
        io::OutputEvents,
    },
    prelude::*,
    utils::{BeatTime, SecondsTime},
};
use engine::{MOST_TOLD, Piece, Told, What};
use plugins::{Block, Job, LONGEST};

use crate::{
    clap::host::{Host, Shared},
    plugin::{Sound, failure, is_quiet},
};

/// What a plugin's sound goes in and out by.
#[derive(Clone, Debug, Default)]
pub(crate) struct Ports {
    pub(crate) layout: crate::ports::Layout,
    /// How it wants to be told of notes, if it does.
    pub(crate) notes: Option<NoteDialect>,
}

/// Every setting of a plugin by its number, the lowest first, and how far it goes.
#[derive(Debug, Default)]
pub(crate) struct Settings(Vec<(u32, [f64; 2], bool)>);

impl Settings {
    pub(crate) fn new(mut all: Vec<(u32, [f64; 2], bool)>) -> Self {
        all.sort_by_key(|each| each.0);
        Self(all)
    }

    fn range(&self, setting: u32) -> Option<([f64; 2], bool)> {
        let at = self.0.binary_search_by_key(&setting, |each| each.0).ok()?;
        Some((self.0[at].1, self.0[at].2))
    }

    /// The same thing, as far as the plugin can do it. `None` if it can't at all.
    fn within(&self, told: Told) -> Option<Told> {
        let What::Set { setting, value } = told.what else {
            return Some(told);
        };
        let ([least, most], _) = self.range(setting)?;
        if !value.is_finite() {
            return None;
        }
        let value = value.max(least).min(most);
        let what = What::Set { setting, value };
        Some(Told { what, ..told })
    }
}

/// A plugin that is ready to make sound, and room for it.
pub(crate) struct Playing {
    plugin: PluginAudioProcessor<Host>,
    pub(super) settings: Settings,
    hands: Hands,
    layout: crate::ports::Layout,
    heard: Vec<Vec<Vec<f32>>>,
    said: Vec<Vec<Vec<f32>>>,
    inputs: AudioPorts,
    outputs: AudioPorts,
    told: Input,
    /// For how many frames nothing has been heard, said or told.
    quiet: usize,
}

impl Playing {
    pub(super) fn new(
        plugin: StoppedPluginAudioProcessor<Host>,
        ports: Ports,
        settings: Settings,
        notes: Box<Notes>,
    ) -> Self {
        let room = |ports: &[usize]| {
            let port = |&channels: &usize| vec![vec![0.0; LONGEST]; channels];
            ports.iter().map(port).collect::<Vec<Vec<_>>>()
        };
        let list = |ports: &[usize]| AudioPorts::with_capacity(ports.iter().sum(), ports.len());
        let heard = ports.layout.inputs.channels();
        let said = ports.layout.outputs.channels();
        Self {
            layout: ports.layout,
            plugin: plugin.into(),
            heard: room(&heard),
            said: room(&said),
            inputs: list(&heard),
            outputs: list(&said),
            told: Input::new(ports.notes, notes),
            settings,
            hands: Hands::default(),
            quiet: 0,
        }
    }

    pub(super) fn stop(self) -> (StoppedPluginAudioProcessor<Host>, Box<Notes>) {
        (self.plugin.into_stopped(), self.told.notes)
    }
}

impl Sound for Playing {
    fn arrive(&mut self) {
        self.plugin.access_shared_handler(|shared| {
            shared.sound.get_or_init(|| thread::current().id());
        });
    }

    /// While no sound goes through it, let it pass on what has been turned.
    fn close_editor(&mut self) {
        self.hands.close();
    }

    fn idle(&mut self) {
        let is_asked = |shared: &Shared| shared.flush.swap(false, Relaxed);
        if !self.plugin.access_shared_handler(is_asked) {
            return;
        }
        let settings = self.plugin.shared_plugin_handle();
        let Some(settings) = settings.get_extension::<PluginParams>() else {
            return;
        };
        self.told.clear();
        let mut notice = Notice::new(&mut self.hands, &self.settings, &[], None);
        settings.flush_active(
            &mut self.plugin.plugin_handle(),
            &self.told.as_input(),
            &mut OutputEvents::from_buffer(&mut notice),
        );
        notice.pass_on(&self.plugin);
    }

    fn rest(&mut self) {
        self.plugin.ensure_processing_stopped();
    }

    fn play(&mut self, job: Job, block: &mut Block) {
        let Job { frames, piece } = job;
        if block.told.len() > MOST_TOLD
            || self
                .plugin
                .access_shared_handler(|shared| shared.exhausted.load(Relaxed))
        {
            return failure(frames, block);
        }
        if piece.starts_over {
            self.plugin.reset();
            self.told.reset();
        }
        self.layout.inputs.hear(&mut self.heard, block, frames);
        self.told.clear();
        self.hands.withhold(&mut block.told);
        for told in &block.told {
            if let Some(told) = self.settings.within(*told)
                && self.told.tell(told).is_err()
            {
                self.plugin
                    .access_shared_handler(|shared| shared.exhausted.store(true, Relaxed));
                return failure(frames, block);
            }
        }
        let mut notice = Notice::new(
            &mut self.hands,
            &self.settings,
            &block.told,
            u32::try_from(frames).ok(),
        );
        let transport = transport(&piece);
        let Ok(plugin) = self.plugin.ensure_processing_started() else {
            return failure(frames, block);
        };
        let inputs = super::audio::inputs(
            &mut self.inputs,
            &self.layout.inputs,
            &mut self.heard,
            frames,
        );
        let mut outputs = super::audio::buffers(
            &mut self.outputs,
            &self.layout.outputs,
            &mut self.said,
            frames,
            true,
        );
        let went = plugin.process(
            &inputs,
            &mut outputs,
            &self.told.as_input(),
            &mut OutputEvents::from_buffer(&mut notice),
            Some(piece.steady),
            Some(&transport),
        );
        notice.pass_on(&self.plugin);
        self.hands.finish(&mut block.edits);
        match went {
            Ok(status) => {
                self.layout.outputs.say(&self.said, block, frames);
                block.rests = !self.said.is_empty() && self.rests(status, frames, block);
            }
            Err(_) => failure(frames, block),
        }
    }
}

impl Playing {
    /// Whether it can be left alone, going by what it said of this block.
    fn rests(&mut self, status: ProcessStatus, frames: usize, block: &Block) -> bool {
        let is_quiet = is_quiet(frames, block);
        self.quiet = if is_quiet {
            self.quiet.saturating_add(frames)
        } else {
            0
        };
        match status {
            ProcessStatus::Continue => false,
            ProcessStatus::ContinueIfNotQuiet => is_quiet,
            ProcessStatus::Tail => match self.tail() {
                TailLength::Finite(tail) => self.quiet > 0 && self.quiet >= tail as usize,
                TailLength::Infinite => false,
            },
            ProcessStatus::Sleep => true,
        }
    }

    fn tail(&mut self) -> TailLength {
        let tail = self.plugin.shared_plugin_handle();
        let tail = tail.get_extension::<PluginTail>();
        tail.map_or_default(|tail| tail.get(&self.plugin.plugin_handle()))
    }
}

fn transport(piece: &Piece) -> TransportEvent {
    let mut flags = TransportFlags::HAS_TEMPO | TransportFlags::HAS_TIME_SIGNATURE;
    let place = piece.place.unwrap_or_default();
    if piece.place.is_some() {
        flags |= TransportFlags::HAS_BEATS_TIMELINE
            | TransportFlags::HAS_SECONDS_TIMELINE
            | TransportFlags::IS_PLAYING;
    }
    TransportEvent {
        header: EventHeader::new_core(0, EventFlags::empty()),
        flags,
        song_pos_beats: BeatTime::from_float(place.beat),
        song_pos_seconds: SecondsTime::from_float(place.seconds),
        tempo: piece.speed,
        tempo_inc: piece.speed_change,
        loop_start_beats: BeatTime::default(),
        loop_end_beats: BeatTime::default(),
        loop_start_seconds: SecondsTime::default(),
        loop_end_seconds: SecondsTime::default(),
        bar_start: BeatTime::from_float(place.bar),
        bar_number: place.bars,
        time_signature_numerator: piece.meter.beats().into(),
        time_signature_denominator: piece.meter.unit().into(),
    }
}

#[cfg(test)]
mod tests {
    use clack_host::events::event_types::{
        MidiEvent, NoteExpressionEvent, NoteExpressionType, NoteOffEvent, NoteOnEvent,
        ParamValueEvent,
    };
    use clack_host::events::spaces::CoreEventSpace;
    use touch::{Tuning, Velocity};

    use super::*;

    #[test]
    fn only_the_last_value_is_needed_however_many_the_plugin_sends() {
        use clack_host::events::event_types::ParamGestureEndEvent;

        let mut notice = Notice::default();
        let note = MidiEvent::new(0, 0, [0x90, 60, 127]);
        let end = ParamGestureEndEvent::new(0, ClapId::new(7));
        OutputEvents::from_buffer(&mut notice)
            .try_push(note)
            .unwrap();
        assert!(!notice.changed);
        OutputEvents::from_buffer(&mut notice)
            .try_push(end)
            .unwrap();
        assert!(notice.changed);
        assert_eq!(notice.touched, None);

        let mut notice = Notice::default();
        let mut events = OutputEvents::from_buffer(&mut notice);
        for id in 0..4_096 {
            let turn = ParamValueEvent::new(0, ClapId::new(id), Pckn::match_all(), 0.5);
            events.try_push(turn).unwrap();
        }
        events.try_push(end).unwrap();
        events.try_push(note).unwrap();
        assert!(notice.changed);
        assert_eq!(notice.touched, Some(ClapId::new(4_095)));
    }

    fn on(velocity: u16, tuning: i32) -> What {
        What::NoteOn {
            key: 60,
            velocity: Velocity::new(velocity),
            tuning: Tuning::new(tuning),
        }
    }

    fn off(velocity: u16) -> What {
        let velocity = Velocity::new(velocity);
        What::NoteOff { key: 60, velocity }
    }

    #[test]
    fn a_plugin_hears_of_tempos_and_time_signatures_that_change() {
        let piece = Piece {
            place: Some(engine::Place {
                beat: 9.5,
                bar: 8.0,
                bars: 2,
                seconds: 3.25,
            }),
            speed: 150.0,
            speed_change: -0.125,
            meter: timing::Meter::new(7, 8).unwrap(),
            ..Piece::default()
        };
        let event = transport(&piece);
        let all = TransportFlags::HAS_TEMPO
            | TransportFlags::HAS_TIME_SIGNATURE
            | TransportFlags::HAS_BEATS_TIMELINE
            | TransportFlags::HAS_SECONDS_TIMELINE
            | TransportFlags::IS_PLAYING;
        assert_eq!(event.flags, all);
        let numbers = [
            event.song_pos_beats.to_float(),
            event.bar_start.to_float(),
            event.song_pos_seconds.to_float(),
            event.tempo,
            event.tempo_inc,
        ];
        let expected = [9.5, 8.0, 3.25, 150.0, -0.125];
        assert_eq!(numbers.map(f64::to_bits), expected.map(f64::to_bits));
        let signature = (
            event.time_signature_numerator,
            event.time_signature_denominator,
        );
        assert_eq!((event.bar_number, signature), (2, (7, 8)));
    }

    /// Everything that a plugin is told, one after the other.
    fn told(what: What, notes: NoteDialect) -> Input {
        let mut events = Input::new(Some(notes), Box::default());
        if let What::NoteOff { key, .. } = what {
            events
                .tell(Told {
                    at: 0,
                    what: What::on(key),
                })
                .unwrap();
            events.clear();
        }
        events.tell(Told { at: 7, what }).unwrap();
        events
    }

    #[test]
    fn a_note_is_tuned_right_after_it_starts_and_only_if_it_is_off() {
        let key = Pckn::new(0_u16, 0_u16, 60_u16, 1_u32);
        let start = |velocity| NoteOnEvent::new(7, key, velocity);
        let events = told(on(65_535, -(1 << 24)), NoteDialect::Clap);
        assert_eq!(events.as_input().len(), 2);
        assert_eq!(&events.as_input()[0], &start(1.0));
        let flat = NoteExpressionEvent::new(7, key, NoteExpressionType::Tuning, -0.5);
        assert_eq!(&events.as_input()[1], &flat);
        // The one that plugins have always been told.
        let events = told(What::on(60), NoteDialect::Clap);
        assert_eq!(events.as_input().len(), 1);
        assert_eq!(&events.as_input()[0], &start(0.8));
        let events = told(What::off(60), NoteDialect::Clap);
        assert_eq!(events.as_input().len(), 1);
        assert_eq!(&events.as_input()[0], &NoteOffEvent::new(7, key, 0.0));
    }

    /// Whoever is told in MIDI 1.0 takes a key that is pressed with 0 for one that is
    /// let go.
    #[test]
    fn in_midi_a_soft_note_still_starts() {
        for (what, bytes) in [
            (What::on(60), [0x90, 60, 102]),
            (on(0, 0), [0x90, 60, 1]),
            (on(511, 0), [0x90, 60, 1]),
            (on(1_024, 1 << 24), [0x90, 60, 2]),
            (on(65_535, 0), [0x90, 60, 127]),
            (What::off(60), [0x80, 60, 0]),
            (off(65_535), [0x80, 60, 127]),
        ] {
            let events = told(what, NoteDialect::Midi);
            assert_eq!(events.as_input().len(), 1);
            assert_eq!(
                &events.as_input()[0],
                &MidiEvent::new(7, 0, bytes),
                "{what:?}"
            );
        }
    }

    /// A polyphonic instrument can still be releasing the last voice of this
    /// pitch. It applies expressions to every voice named by their address.
    #[test]
    fn a_new_strike_does_not_retune_the_release_of_the_old_one() {
        let mut events = Input::new(Some(NoteDialect::Clap), Box::default());
        for (at, what) in [
            (1, on(65_535, 1 << 24)),
            (4, off(0)),
            (4, on(0, -(1 << 24))),
            (8, off(65_535)),
        ] {
            events.tell(Told { at, what }).unwrap();
        }

        // Keep the release tails alive until the end of the block.
        let mut voices = Vec::new();
        for event in events.as_input().iter() {
            match event.as_core_event().unwrap() {
                CoreEventSpace::NoteOn(on) => voices.push((on.pckn(), on.velocity(), 0.0, None)),
                CoreEventSpace::NoteOff(off) => {
                    for (address, _, _, release) in &mut voices {
                        if address.matches(&off.pckn()) {
                            *release = Some(off.velocity());
                        }
                    }
                }
                CoreEventSpace::NoteExpression(tune) => {
                    assert_eq!(tune.expression_type(), Some(NoteExpressionType::Tuning));
                    for (address, _, tuning, _) in &mut voices {
                        if address.matches(&tune.pckn()) {
                            *tuning = tune.value();
                        }
                    }
                }
                _ => unreachable!(),
            }
        }
        let heard: Vec<_> = voices.into_iter().map(|(_, v, t, r)| (v, t, r)).collect();
        assert_eq!(heard, [(1.0, 0.5, Some(0.0)), (0.0, -0.5, Some(1.0))]);
    }

    #[test]
    fn a_bare_midi_replacement_lets_go_before_its_new_strike() {
        let mut events = Input::new(Some(NoteDialect::Midi), Box::default());
        for (at, what) in [(2, on(65_535, 0)), (4, on(0, i32::MAX)), (5, off(65_535))] {
            events.tell(Told { at, what }).unwrap();
        }
        let expected = [
            (2, [0x90, 60, 127]),
            (4, [0x80, 60, 0]),
            (4, [0x90, 60, 1]),
            (5, [0x80, 60, 127]),
        ];
        assert_eq!(events.as_input().len(), 4);
        for ((at, bytes), event) in expected.into_iter().zip(events.as_input().iter()) {
            assert_eq!(event, &MidiEvent::new(at, 0, bytes));
        }
    }
}
