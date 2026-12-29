//! The half of a VST3 plugin that makes sound.

use std::sync::mpsc::{Receiver, SyncSender};

use ::vst3::{
    ComPtr, ComWrapper,
    Steinberg::Vst::{
        AudioBusBuffers, AudioBusBuffers__type0, Event,
        Event_::{
            EventTypes,
            EventTypes_::{kNoteOffEvent, kNoteOnEvent},
        },
        IAudioProcessor, IAudioProcessorTrait, IEventList, IParameterChanges, NoteOffEvent,
        NoteOnEvent, ProcessContext,
        ProcessContext_::StatesAndFlags_::{
            kBarPositionValid, kContTimeValid, kPlaying, kProjectTimeMusicValid, kTempoValid,
            kTimeSigValid,
        },
        ProcessData,
        SymbolicSampleSizes_::kSample32,
    },
    Steinberg::{kResultFalse, kResultOk},
};
use engine::{Gesture, MOST_TOLD, Movement, Origin, Piece, SETTINGS, Told, What};
use plugins::{Block, Job, LONGEST};
use touch::{KEYS, Tuning, Velocity};

use crate::{
    gesture::Hands,
    plugin::{Sound, failure, is_quiet},
    vst3::{
        handler::{Edit, Handler, Shown},
        known::Known,
    },
    vst3_objects::{Changes, Events},
};

/// Room for points that the plugin itself reports for one setting.
const TIMES: usize = 2 * (LONGEST / 64 + 2);

/// A lane can have a point on every frame. Settings turned only in the
/// window have a single value at frame zero, even after many turns.
fn inputs(settings: usize) -> ComWrapper<Changes> {
    Changes::with_room(settings, |index| if index < SETTINGS { LONGEST } else { 1 })
}

/// Every incoming strike may also have to release its predecessor. Starting
/// over can release one more of every pitch before those.
const INCOMING: usize = 2 * MOST_TOLD + KEYS as usize;
const OUTGOING: usize = MOST_TOLD + KEYS as usize;

/// A release has the tuning of its strike, even after an edit or a restart.
pub(super) struct Held {
    down: u128,
    tuning: [Tuning; KEYS as usize],
}

impl Default for Held {
    fn default() -> Self {
        Self {
            down: 0,
            tuning: [Tuning::NONE; KEYS as usize],
        }
    }
}

/// Every native bus has room, including those switched off.
struct Buses {
    sound: Vec<Vec<Vec<f32>>>,
    /// Where each side is, for the plugin.
    sides: Vec<Vec<*mut f32>>,
    list: Vec<AudioBusBuffers>,
}

impl Buses {
    /// Buses with this many sides each.
    fn new(sides: &[usize]) -> Self {
        let bus = |&sides: &usize| vec![vec![0.0; LONGEST]; sides];
        let sound = sides.iter().map(bus).collect();
        let sides: Vec<_> = sides
            .iter()
            .map(|&count| vec![std::ptr::null_mut(); count])
            .collect();
        let list = vec![
            AudioBusBuffers {
                numChannels: 0,
                silenceFlags: 0,
                __field0: AudioBusBuffers__type0 {
                    channelBuffers32: std::ptr::null_mut(),
                },
            };
            sides.len()
        ];
        Self { sound, sides, list }
    }

    /// Rebuild the descriptors after writing through the owned
    /// buffers. A plugin can also write silence flags of its own.
    fn prepare(&mut self, side: &crate::ports::Side) {
        for (i, channels) in self.sound.iter_mut().enumerate() {
            let pointers = &mut self.sides[i];
            for (pointer, channel) in pointers.iter_mut().zip(channels.iter_mut()) {
                *pointer = channel.as_mut_ptr();
            }
            self.list[i] = AudioBusBuffers {
                numChannels: i32::try_from(channels.len()).unwrap_or(0),
                silenceFlags: if side.pairs[i].is_none() {
                    crate::ports::mask(channels.len())
                } else {
                    0
                },
                __field0: AudioBusBuffers__type0 {
                    channelBuffers32: pointers.as_mut_ptr(),
                },
            };
        }
    }

    fn count(&self) -> i32 {
        i32::try_from(self.list.len()).unwrap_or(0)
    }
}

/// What it takes to make sound, and what goes back once it no longer does.
pub(crate) struct Playing {
    plugin: ComPtr<IAudioProcessor>,
    pub(super) line: Line,
    hands: Hands,
    closing: bool,
    order: u64,
    rate: f64,
    mode: i32,
    is_on: bool,
    pub(super) layout: crate::ports::Layout,
    heard: Buses,
    said: Buses,
    told: ComWrapper<Events>,
    tells: ComWrapper<Events>,
    turned: ComWrapper<Changes>,
    turns: ComWrapper<Changes>,
    pub(super) held: Box<Held>,
    /// For how many frames nothing has been heard, said or told, and after how many
    /// of them nothing more can come. `None` if that is never so.
    quiet: usize,
    tail: Option<usize>,
}

/// The line between the two halves, by way of the main thread.
pub(super) struct Line {
    /// Only the atomic check of the setting numbers belongs on this thread.
    pub(super) handler: ComWrapper<Handler>,
    pub(super) known: Known,
    /// What was turned in the plugin's window.
    pub(super) from_window: Receiver<Edit>,
    /// What has been turned anywhere else, for the window to show.
    pub(super) to_window: SyncSender<Shown>,
}

impl Line {
    /// Reserve the long queues for the song. A controller change
    /// actually given to the processor owns its sample. A plugin
    /// can also edit unlisted parameters, which have no lane.
    fn take_turned(&self, changes: &Changes, told: &[Told], hands: &mut Hands) -> bool {
        changes.clear();
        let lost = self.handler.lost();
        if lost {
            hands.lose();
        }
        let mut turned = self.from_window.try_iter().take(super::TURNS).peekable();
        if turned.peek().is_none() {
            return false;
        }
        for event in told {
            if let What::Set { setting, value } = event.what
                && value.is_finite()
                && self.known.has(setting)
            {
                changes.reserve(setting);
            }
        }
        let mut any = false;
        let restored = self.handler.restored();
        for Edit {
            id,
            movement,
            order,
        } in turned
        {
            if order <= restored {
                continue;
            }
            if let Movement::Value(value) = movement {
                if !changes.add(id, 0, value) {
                    hands.lose();
                    continue;
                }
                self.known.set((id, value));
                any = true;
            }
            if self.known.has(id) && !lost {
                hands.hear(Gesture {
                    setting: id,
                    movement,
                    at: 0,
                    origin: Origin::Controller,
                });
            }
        }
        any
    }
}

// SAFETY: the pointers in it lead to its own buffers, which don't move with it,
// and only one thread has it at a time.
unsafe impl Send for Playing {}

impl Playing {
    pub(super) fn new(
        plugin: ComPtr<IAudioProcessor>,
        line: Line,
        (rate, mode): (u32, i32),
        layout: crate::ports::Layout,
        (settings, tail): (usize, Option<usize>),
        held: Box<Held>,
    ) -> Self {
        Self {
            plugin,
            line,
            hands: Hands::default(),
            closing: false,
            order: 0,
            rate: rate.into(),
            mode,
            is_on: false,
            heard: Buses::new(&layout.inputs.channels()),
            said: Buses::new(&layout.outputs.channels()),
            layout,
            told: Events::new(INCOMING),
            tells: Events::new(OUTGOING),
            turned: inputs(settings),
            // Not every plugin looks whether there was room for what it says.
            turns: Changes::new(settings + 16, TIMES),
            held,
            quiet: 0,
            tail,
        }
    }

    /// Whether it can be left alone after this block. Some play on by themselves
    /// for as long as a key is down, with long rests.
    fn rests(&mut self, frames: usize, block: &Block) -> bool {
        self.quiet = if self.held.down == 0 && is_quiet(frames, block) {
            self.quiet.saturating_add(frames)
        } else {
            0
        };
        self.quiet > 0 && self.tail.is_some_and(|tail| self.quiet >= tail)
    }

    fn switch(&mut self, on: bool) {
        if self.is_on != on {
            self.is_on = on;
            // SAFETY: it is active for as long as this exists.
            let _some_do_not_care = unsafe { self.plugin.setProcessing(on.into()) };
        }
    }

    fn release(&mut self, key: u8, at: i32, velocity: Velocity) {
        self.held.down &= !(1 << key);
        let tuning = std::mem::take(&mut self.held.tuning[usize::from(key)]);
        self.told.push(&note_off(key, at, velocity, tuning));
    }

    fn tell(&mut self, told: Told) {
        let at = i32::try_from(told.at).unwrap_or(0);
        match told.what {
            What::NoteOn {
                key,
                velocity,
                tuning,
            } if key < KEYS => {
                if self.held.down & (1 << key) != 0 {
                    self.release(key, at, Velocity::NONE);
                }
                self.held.down |= 1 << key;
                self.held.tuning[usize::from(key)] = tuning;
                self.told.push(&note_on(key, at, velocity, tuning));
            }
            What::NoteOff { key, velocity } if key < KEYS => self.release(key, at, velocity),
            What::NoteOn { .. } | What::NoteOff { .. } => {}
            What::Set { value, .. } if !value.is_finite() => {}
            What::Set { setting, value } => {
                let value = value.clamp(0.0, 1.0);
                // In this format a setting goes in a line from one point to the next.
                // So one that jumps is still where it was on the frame before.
                let Some(before) = self.line.known.set((setting, value)) else {
                    return;
                };
                if at > 0 && before.is_finite() {
                    self.turned.add(setting, at - 1, before);
                }
                self.turned.add(setting, at, value);
                // Its window doesn't know of this otherwise.
                let _shown_later = self.line.to_window.try_send((self.order, (setting, value)));
            }
        }
    }

    /// Have it work on this many frames. With none it only takes note of what
    /// has been turned.
    fn process(&mut self, frames: usize, context: &mut ProcessContext) -> bool {
        self.tells.clear();
        self.turns.clear();
        let changes = |changes: &ComWrapper<Changes>| {
            let changes = changes.as_com_ref::<IParameterChanges>();
            changes.map_or(std::ptr::null_mut(), |changes| changes.as_ptr())
        };
        let events = |events: &ComWrapper<Events>| {
            let events = events.as_com_ref::<IEventList>();
            events.map_or(std::ptr::null_mut(), |events| events.as_ptr())
        };
        let (has_sound, nowhere) = (frames > 0, std::ptr::null_mut());
        let mut data = ProcessData {
            processMode: self.mode,
            symbolicSampleSize: super::number(kSample32),
            numSamples: i32::try_from(frames).unwrap_or(0),
            numInputs: if has_sound { self.heard.count() } else { 0 },
            numOutputs: if has_sound { self.said.count() } else { 0 },
            inputs: if has_sound {
                self.heard.list.as_mut_ptr()
            } else {
                nowhere
            },
            outputs: if has_sound {
                self.said.list.as_mut_ptr()
            } else {
                nowhere
            },
            inputParameterChanges: changes(&self.turned),
            outputParameterChanges: changes(&self.turns),
            inputEvents: events(&self.told),
            outputEvents: events(&self.tells),
            processContext: context,
        };
        // A controller can speak up while we put the block together. This also
        // covers settings sent without sound while the song is stopped.
        if !self.line.handler.can_play() {
            return false;
        }
        // SAFETY: everything in it is there until this returns, and as large as it
        // says.
        let said = unsafe { self.plugin.process(&raw mut data) };
        if !self.line.handler.can_play() {
            return false;
        }
        // "False" is no error. Most hosts never look at it, so a plugin can say it for a
        // long time before anybody notices.
        let went = [kResultOk, kResultFalse].contains(&said);
        self.turns.each(&mut |id, _, value| {
            if value.is_finite() {
                // Only the newest matters, and it says so again soon.
                let turned = (id, value.clamp(0.0, 1.0));
                self.line.known.set(turned);
                let _shown_later = self.line.to_window.try_send((self.order, turned));
            }
        });
        went
    }
}

/// The bindings have two sizes for the same number.
fn kind(number: EventTypes) -> u16 {
    u16::try_from(number).unwrap_or(u16::MAX)
}

/// Without a number of its own, a note is known by its key.
const UNKNOWN: i32 = -1;

/// This format has 32 bits for both. They hold every velocity apart from the others.
#[expect(
    clippy::cast_possible_truncation,
    reason = "it is the nearest there is"
)]
const fn short(number: f64) -> f32 {
    number as f32
}

fn note_on(key: u8, at: i32, velocity: Velocity, tuning: Tuning) -> Event {
    let mut event = blank(at, kNoteOnEvent);
    event.__field0.noteOn = NoteOnEvent {
        channel: 0,
        pitch: key.into(),
        tuning: short(tuning.cents()),
        velocity: short(velocity.share()),
        length: 0,
        noteId: UNKNOWN,
    };
    event
}

fn note_off(key: u8, at: i32, velocity: Velocity, tuning: Tuning) -> Event {
    let mut event = blank(at, kNoteOffEvent);
    event.__field0.noteOff = NoteOffEvent {
        channel: 0,
        pitch: key.into(),
        velocity: short(velocity.share()),
        noteId: UNKNOWN,
        tuning: short(tuning.cents()),
    };
    event
}

fn blank(at: i32, number: EventTypes) -> Event {
    // SAFETY: it is only numbers, for which 0 is a value.
    let mut event: Event = unsafe { std::mem::zeroed() };
    event.sampleOffset = at;
    event.r#type = kind(number);
    event
}

/// Where the song is, the way that this format says it.
fn context(piece: &Piece, rate: f64) -> ProcessContext {
    // SAFETY: it is only numbers, for which 0 is a value.
    let mut context: ProcessContext = unsafe { std::mem::zeroed() };
    let valid = kTempoValid | kTimeSigValid | kContTimeValid;
    context.state = u32::from_ne_bytes(valid.to_ne_bytes());
    context.sampleRate = rate;
    context.tempo = piece.speed;
    context.timeSigNumerator = piece.meter.beats().into();
    context.timeSigDenominator = piece.meter.unit().into();
    context.continousTimeSamples = piece.steady.cast_signed();
    if let Some(place) = piece.place {
        let playing = kPlaying | kProjectTimeMusicValid | kBarPositionValid;
        context.state |= u32::from_ne_bytes(playing.to_ne_bytes());
        context.projectTimeMusic = place.beat;
        context.barPositionMusic = place.bar;
        #[expect(clippy::cast_possible_truncation, reason = "it is a whole number")]
        let frames = (place.seconds * rate).round() as i64;
        context.projectTimeSamples = frames;
    }
    context
}

impl Sound for Playing {
    fn arrive(&mut self) {
        if self.line.handler.can_play() {
            self.switch(true);
        }
    }

    /// While no sound goes through it, let it take note of what has been turned.
    fn idle(&mut self) {
        self.order = self.line.handler.order();
        if self.line.take_turned(&self.turned, &[], &mut self.hands) {
            self.told.clear();
            self.process(0, &mut context(&Piece::default(), self.rate));
        }
    }

    fn close_editor(&mut self) {
        self.closing = true;
    }

    fn rest(&mut self) {
        self.switch(false);
    }

    fn play(&mut self, job: Job, block: &mut Block) {
        let Job { frames, piece } = job;
        if block.told.len() > MOST_TOLD || !self.line.handler.can_play() {
            return failure(frames, block);
        }
        self.told.clear();
        if piece.starts_over {
            // That is what empties echoes and such. Not everyone lets go of keys.
            self.switch(false);
            self.switch(true);
            for key in 0..KEYS {
                if self.held.down & (1 << key) != 0 {
                    self.release(key, 0, Velocity::NONE);
                }
            }
        }
        self.order = self.line.handler.order();
        self.line
            .take_turned(&self.turned, &block.told, &mut self.hands);
        if std::mem::take(&mut self.closing) {
            self.hands.close();
        }
        self.hands.withhold(&mut block.told);
        for told in &block.told {
            self.tell(*told);
        }
        self.layout
            .inputs
            .hear(&mut self.heard.sound, block, frames);
        // One that says nothing would leave what it said before.
        for side in self.said.sound.iter_mut().flatten() {
            side[..frames].fill(0.0);
        }
        self.heard.prepare(&self.layout.inputs);
        self.said.prepare(&self.layout.outputs);
        if !self.process(frames, &mut context(&piece, self.rate)) {
            return failure(frames, block);
        }
        self.hands.finish(&mut block.edits);
        self.layout.outputs.say(&self.said.sound, block, frames);
        block.rests = !self.said.sound.is_empty() && self.rests(frames, block);
    }
}

#[cfg(test)]
mod tests {
    use engine::Place;
    use timing::Meter;

    use super::*;

    #[test]
    fn turning_many_settings_in_the_window_leaves_room_for_the_song() {
        use std::sync::mpsc::sync_channel;

        let (send, from_window) = sync_channel(129);
        let line = Line {
            handler: ComWrapper::new(Handler::new(send.clone())),
            known: Known::new((0..129).map(|id| (id, 0.0))),
            from_window,
            to_window: sync_channel(1).0,
        };
        let changes = inputs(129);
        // The last one turned by hand is also turned by a lane.
        for id in 0..129 {
            send.try_send(Edit {
                id,
                movement: Movement::Value(0.5),
                order: 1,
            })
            .unwrap();
        }
        let last = Told {
            at: 1_023,
            what: What::Set {
                setting: 128,
                value: 1.0,
            },
        };
        assert!(line.take_turned(&changes, &[last], &mut Hands::default()));
        for at in 1..1_024 {
            assert!(changes.add(128, at, 1.0));
        }
        let mut window = vec![];
        changes.each(&mut |id, at, value| {
            if at == 0 {
                window.push((id, value));
            }
        });
        window.sort_by_key(|&(id, _)| id);
        assert_eq!(window, (0..129).map(|id| (id, 0.5)).collect::<Vec<_>>());
    }

    /// This format has no word for a tempo that changes along a block. Each block has
    /// the one that it begins with.
    #[test]
    fn a_plugin_hears_of_tempos_and_time_signatures_that_change() {
        let piece = Piece {
            steady: 77,
            place: Some(Place {
                beat: 9.5,
                bar: 8.0,
                bars: 2,
                seconds: 3.25,
            }),
            speed: 150.0,
            speed_change: -0.125,
            meter: Meter::new(7, 8).unwrap(),
            ..Piece::default()
        };
        let context = context(&piece, 48_000.0);
        let numbers = [
            context.projectTimeMusic,
            context.barPositionMusic,
            context.tempo,
        ];
        assert_eq!(
            numbers.map(f64::to_bits),
            [9.5, 8.0, 150.0].map(f64::to_bits)
        );
        assert_eq!(context.projectTimeSamples, 156_000);
        assert_eq!(context.continousTimeSamples, 77);
        let signature = (context.timeSigNumerator, context.timeSigDenominator);
        assert_eq!(signature, (7, 8));
        let valid = kPlaying
            | kTempoValid
            | kTimeSigValid
            | kContTimeValid
            | kProjectTimeMusicValid
            | kBarPositionValid;
        assert_eq!(context.state.to_ne_bytes(), valid.to_ne_bytes());
    }
}

#[cfg(test)]
mod notes;
