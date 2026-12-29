//! What the plugin does, whichever way a host talks to it.

use std::{
    collections::VecDeque,
    process,
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::Duration,
};

pub(crate) const NAME: &str = "Exact";
pub(crate) const VENDOR: &str = "Tests";
pub(crate) const VERSION: &str = "1.2.3";

/// What can be set, in the order of their numbers: how much louder, what comes
/// out, how late it says it is, and what goes wrong.
pub(crate) const NAMES: [&str; 4] = ["Gain", "Mode", "Latency", "Trouble"];
pub(crate) const MOST: [f32; 4] = [4.0, 2.0, 4_096.0, 8.0];
pub(crate) const USUAL: [f32; 4] = [1.0, 0.0, 0.0, 0.0];
/// What each belongs to, and in how many steps it goes if it isn't smooth.
pub(crate) const GROUPS: [&str; 4] = ["", "", "Rare", "Rare/Odd"];
pub(crate) const STEPS: [i32; 4] = [0, 0, 0, 8];

pub(crate) const GAIN: usize = 0;
/// 0 lets the sound through. 1 is a steady tone for as long as a note is held, at
/// its key in 127 parts. 2 says which beat of the song it is on every frame.
///
/// 0.75 says how far off the last note is while it dies away.
/// What is between 1 and 2 says something else about that note, just as it was told:
/// 1.25 how hard it was pressed, 1.5 how the last one was let go, and 1.75 how many
/// semitones it is away from its key.
pub(crate) const MODE: usize = 1;
/// It takes effect the next time the plugin is started.
const LATENCY: usize = 2;
/// 1 ends the process, 2 never comes back, 3 puts out something that is not a
/// number, 4 takes 20 ms, and 5 says that it failed, with a sound that nobody should
/// use. With 6 it has no way out for sound the next time it is started, and that is no
/// failure. With 7 it plays as always, but as a VST3 it says "false" to that.
/// With 8 only Trouble accepts automation and one VST3 bus is control voltage.
const TROUBLE: usize = 3;

/// Numbers with a fraction, as bits.
pub(crate) struct Settings([AtomicU32; 4]);

impl Settings {
    pub(crate) fn new() -> Self {
        Self(USUAL.map(|usual| AtomicU32::new(usual.to_bits())))
    }

    pub(crate) fn get(&self, which: usize) -> f32 {
        f32::from_bits(self.0[which].load(Ordering::Relaxed))
    }

    /// Set it, if there is such a setting. This says whether the plugin has to be
    /// started again, because it will be earlier or later than before.
    pub(crate) fn set(&self, which: usize, value: f32) -> bool {
        self.0.get(which).is_some_and(|setting| {
            let before = setting.swap(value.to_bits(), Ordering::Relaxed);
            which == LATENCY && before != value.to_bits()
        })
    }

    /// Whether it says something without being told or hearing anything.
    pub(crate) fn goes_on(&self) -> bool {
        self.get(MODE) >= 2.0
    }

    /// Halfway between passing sound through and playing notes it says that it can't
    /// say what to remember.
    pub(crate) fn refuses(&self) -> bool {
        matches!(self.get(MODE), 0.5)
    }

    /// Whether it says of every block that it failed.
    pub(crate) fn fails(&self) -> bool {
        matches!(self.get(TROUBLE), 5.0)
    }

    /// Whether it is careless about what it says of a block that went well.
    pub(crate) fn is_careless(&self) -> bool {
        matches!(self.get(TROUBLE), 7.0)
    }

    pub(crate) fn restricted(&self) -> bool {
        matches!(self.get(TROUBLE), 8.0)
    }

    /// Whether there is a way out for its sound.
    pub(crate) fn has_output(&self) -> bool {
        !matches!(self.get(TROUBLE), 6.0)
    }

    /// How late it will be once it is started.
    pub(crate) fn latency(&self) -> u32 {
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is from 0 to 4,096"
        )]
        let latency = self.get(LATENCY) as u32;
        latency
    }

    /// All that there is to remember: every setting in 4 bytes, the lowest first.
    pub(crate) fn bytes(&self) -> [u8; 16] {
        let mut bytes = [0; 16];
        for (bytes, setting) in bytes.as_chunks_mut().0.iter_mut().zip(&self.0) {
            *bytes = setting.load(Ordering::Relaxed).to_le_bytes();
        }
        bytes
    }

    /// Set everything to what `bytes` has said. This says the same as `set`.
    pub(crate) fn restore(&self, bytes: &[u8; 16]) -> bool {
        let values = bytes.as_chunks().0.iter();
        let values = values.map(|&value| f32::from_le_bytes(value));
        values.enumerate().fold(false, |is_later, (which, value)| {
            self.set(which, value) || is_later
        })
    }

    /// Cause the trouble that is asked for. This says whether what comes out has to
    /// be nonsense.
    pub(crate) fn make_trouble(&self) -> bool {
        match self.get(TROUBLE) {
            1.0 => process::abort(),
            2.0 => loop {
                thread::sleep(Duration::from_secs(60));
            },
            3.0 => return true,
            4.0 => thread::sleep(Duration::from_millis(20)),
            _ => {}
        }
        false
    }
}

/// Something that a host says to the plugin while it plays.
#[derive(Clone, Copy)]
pub(crate) enum Told {
    /// With its key, if it is about only one.
    NoteOn(Option<u16>, Touch),
    /// How fast it is let go, and at what tuning if the host says.
    NoteOff(Option<u16>, f64, Option<f64>),
    /// Which voices this tuning is for.
    Tuned { tuning: f64, held: bool, tail: bool },
    /// Which setting, and to what.
    Set(usize, f32),
}

/// How a note is played.
#[derive(Clone, Copy, Default)]
pub(crate) struct Touch {
    pub(crate) velocity: f64,
    /// In semitones.
    pub(crate) tuning: f64,
}

/// Where the song is at the start of a block.
#[derive(Clone, Copy)]
pub(crate) struct Song {
    pub(crate) is_playing: bool,
    pub(crate) beat: f64,
    /// In beats a minute, and what that gains on every frame.
    pub(crate) tempo: f64,
    pub(crate) tempo_inc: f64,
}

/// The plugin from when it is started until it is stopped.
pub(crate) struct Sound {
    /// The key of the note that is held, and how it is played.
    held: Option<u16>,
    touch: Touch,
    /// How the last one was let go.
    release: f64,
    tail: f64,
    /// What is still to come out, for as long as it is late.
    waiting: [VecDeque<f32>; 2],
    /// For every frame of a block, what the sound is multiplied by and what is
    /// said instead of it.
    plan: Vec<(f32, Option<f32>)>,
    rate: f64,
}

impl Sound {
    pub(crate) fn new(latency: u32, longest: usize, rate: f64) -> Self {
        Self {
            held: None,
            touch: Touch::default(),
            release: 0.0,
            tail: 0.0,
            waiting: [(); 2].map(|()| vec![0.0; latency as usize].into()),
            plan: Vec::with_capacity(longest),
            rate,
        }
    }

    /// Forget what is held and what is still to come out.
    pub(crate) fn reset(&mut self) {
        (self.held, self.touch, self.release) = (None, Touch::default(), 0.0);
        self.tail = 0.0;
        for side in &mut self.waiting {
            for sample in side {
                *sample = 0.0;
            }
        }
    }

    /// Take in one thing. Whoever talks to the host does the setting.
    pub(crate) fn hear(&mut self, told: Told, set: &mut impl FnMut(usize, f32)) {
        match told {
            Told::NoteOn(key, touch) => (self.held, self.touch) = (key, touch),
            Told::NoteOff(key, release, tuning) if key == self.held => {
                self.tail = tuning.unwrap_or(self.touch.tuning);
                (self.held, self.touch, self.release) = (None, Touch::default(), release);
            }
            Told::Tuned { tuning, held, tail } => {
                if held {
                    self.touch.tuning = tuning;
                }
                if tail {
                    self.tail = tuning;
                }
            }
            Told::NoteOff(..) => {}
            Told::Set(which, value) => set(which, value),
        }
    }

    /// Decide what every frame of a block will be. Everything it is told comes with
    /// the frame that it is for, in that order.
    pub(crate) fn plan(
        &mut self,
        frames: u32,
        song: Option<Song>,
        settings: &Settings,
        told: impl IntoIterator<Item = (u32, Told)>,
        mut set: impl FnMut(usize, f32),
    ) {
        self.plan.clear();
        let mut told = told.into_iter().peekable();
        for frame in 0..frames {
            while let Some((_, told)) = told.next_if(|&(at, _)| at <= frame) {
                self.hear(told, &mut set);
            }
            #[expect(clippy::cast_possible_truncation, reason = "a sample")]
            let said = match settings.get(MODE) {
                0.75 => Some(self.tail as f32),
                1.0 => Some(self.held.map_or(0.0, |key| f32::from(key) / 127.0)),
                1.25 => Some(self.touch.velocity as f32),
                1.5 => Some(self.release as f32),
                1.75 => Some(self.touch.tuning as f32),
                2.0 => song.map(|song| {
                    let gained = song.tempo_inc * f64::from(frame) / 2.0;
                    let since = f64::from(frame) * (song.tempo + gained) / 60.0 / self.rate;
                    let beat = song.beat + since;
                    if song.is_playing { beat as f32 } else { -1.0 }
                }),
                _ => None,
            };
            self.plan.push((settings.get(GAIN), said));
        }
    }

    /// Play one side of the block that was planned. Without anything to hear, that is
    /// in `out` already.
    pub(crate) fn play(
        &mut self,
        side: usize,
        heard: Option<&[f32]>,
        out: &mut [f32],
        is_nonsense: bool,
    ) {
        let waiting = &mut self.waiting[side];
        for (at, (out, &(gain, said))) in out.iter_mut().zip(&self.plan).enumerate() {
            let heard = heard.map_or(*out, |heard| heard[at]);
            waiting.push_back(said.unwrap_or(heard * gain));
            *out = waiting.pop_front().unwrap_or(0.0);
            if is_nonsense {
                *out = f32::NAN;
            }
        }
    }
}
