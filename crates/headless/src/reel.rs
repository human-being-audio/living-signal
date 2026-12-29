//! Plays the sounds that a track's clips hold.

mod following;
mod long;
mod original;
mod starts;
pub use starts::LaunchPages;
mod table;
pub(crate) use long::{Groove, Waits};
pub(crate) use table::Table;

use std::{mem, sync::Arc};

use engine::{Frame, Inputs, Now, Outputs, Payload, Processor};
use following::Curve;
use model::{Cue, SoundWindow};
use original::Original;
use sound::{Patience, Sound};
use timing::NodeId;

use crate::FindSound;

/// A file played as it is, or one particular edit of it.
pub(crate) type Source = (u64, Option<SoundWindow>);

/// What one track can play, in the same order as the prepared player.
#[derive(Clone, Debug)]
pub struct ReelInfo {
    pub track: u64,
    pub node: NodeId,
    pub(crate) table: Table,
    /// What each of them reads, if that isn't in memory as a whole.
    pub(crate) grooves: Arc<[Option<Groove>]>,
    pub(crate) waits: Waits,
}

impl ReelInfo {
    /// Have the disk begin with what a cue needs.
    fn prepare(&self, place: usize, at: i64) {
        if let Some(Some(groove)) = self.grooves.get(place) {
            groove.prepare(at, &self.waits);
        }
    }

    /// Resolve a cue before it reaches audio. During an edit a retiring reel can
    /// still be asked about a source that only the next one knows.
    pub(crate) fn payload(&self, cue: Cue) -> Payload {
        let (key, at, begins) = match cue {
            Cue::Sound { sound, at, begins } => ((sound, None), at, begins),
            Cue::Window {
                sound,
                window,
                at,
                begins,
            } => ((sound, Some(window)), at, begins),
            Cue::Crossfade {
                incoming: (sound, window),
                outgoing,
                at,
                other,
            } => {
                let pair = self.table.pair((sound, Some(window)), outgoing);
                return pair.map_or(Payload::Silence, |pair| {
                    if let Some(&(new, old)) = self.table.pairs.get(pair as usize) {
                        self.prepare(new, at);
                        self.prepare(old, other);
                    }
                    Payload::Crossfade { pair, at, other }
                });
            }
            Cue::Continue { sound, window, at } => {
                let index = self.table.keys.binary_search(&(sound, Some(window))).ok();
                return index.map_or(Payload::Silence, |i| Payload::Continue {
                    sound: i as u64,
                    at,
                });
            }
            Cue::Motion { .. } | Cue::Silence => return Payload::Silence,
        };
        let index = self.table.keys.binary_search(&key).ok();
        let Some(sound) = index.and_then(|i| u64::try_from(i).ok()) else {
            return Payload::Silence;
        };
        self.prepare(index.unwrap_or(0), at);
        Payload::Sound { sound, at, begins }
    }
}

/// How many frames a sound takes to come in part way and to stop there.
/// At 48 kHz this lasts about 1.33 ms. Allow that much lead-in before a hit.
pub const FADE: u8 = 64;

/// How many can fade out at once. A clip lasts longer than a fade unless it is very short.
const FADING: usize = 4;

/// Plays one sound at a time, frame by frame as it is, and lets the one before fade out.
pub(crate) struct Reel {
    /// Indexed by the scheduler, even when the file is missing.
    sounds: Vec<Piece>,
    pairs: Arc<[(usize, usize)]>,
    now: Option<Voice>,
    before: [Option<Voice>; FADING],
    waits: Waits,
}

/// The physical source and the selected edges stay pinned until the
/// player retires. Building a reader may allocate or wait for its bank.
enum Samples {
    Converted(Sound),
    Original(Box<Original>),
    Mapped(sound::varispeed::Follower),
}

struct Piece {
    samples: Option<Samples>,
    level: f32,
    window: Option<SoundWindow>,
    groove: Option<Groove>,
}

const BAD_ORIGINAL: &str = "the original recording cannot play at this speed";

fn gained(frame: Frame, gain: f32) -> Frame {
    if gain.to_bits() == 1.0_f32.to_bits() {
        frame
    } else {
        frame.map(|sample| sample * gain)
    }
}

/// Silence preceding the first frame of a selected or fading voice.
fn leading(age: i64, limit: usize) -> usize {
    usize::try_from(age.min(0).unsigned_abs())
        .unwrap_or(usize::MAX)
        .min(limit)
}

impl Piece {
    fn prepare(
        file: Option<&Sound>,
        window: Option<SoundWindow>,
        room: &mut usize,
    ) -> Result<Self, &'static str> {
        let samples = if let Some(file) = file {
            if let Some(w) = window
                && let Some(rate) = w.map_rate
            {
                if file.is_playback_only() {
                    None
                } else {
                    let source = file.original(rate).ok_or(BAD_ORIGINAL)?;
                    if w.first < 0
                        || w.first >= w.end
                        || usize::try_from(w.end)
                            .ok()
                            .is_none_or(|end| end > source.length())
                    {
                        return Err(BAD_ORIGINAL);
                    }
                    let reader = sound::varispeed::Follower::new(source, w.reverse)
                        .map_err(|_| BAD_ORIGINAL)?;
                    Some(Samples::Mapped(reader))
                }
            } else if let Some(w) = window
                && w.original.is_some()
            {
                if file.is_playback_only() {
                    None
                } else {
                    let reader = project::speed_reader(file, w).ok_or(BAD_ORIGINAL)?;
                    Some(Samples::Original(Box::new(Original::prepare(
                        reader, w, room,
                    ))))
                }
            } else {
                Some(Samples::Converted(file.playback_only()))
            }
        } else {
            None
        };
        let level = window.map_or(1.0, |w| project::sound_level(w.gain));
        let groove = file.filter(|_| samples.is_some());
        Ok(Self {
            samples,
            level,
            window,
            groove: groove.and_then(|file| Groove::of(file, window)),
        })
    }

    /// Leave gaps untouched. In a written crossfade only the old side
    /// needs its envelope here. The new side's envelope weights the blend.
    fn copy<const ENVELOPE: bool>(
        &mut self,
        next: i64,
        out: &mut [Frame],
        who: Patience,
        curve: &Curve,
    ) {
        let Some(samples) = &mut self.samples else {
            return;
        };
        if let Some(groove) = &self.groove
            && !matches!(samples, Samples::Mapped(_))
        {
            groove.want(next);
        }
        let Some(window) = self.window else {
            if let Samples::Converted(sound) = samples
                && let Ok(next) = usize::try_from(next)
            {
                let length = sound.length().saturating_sub(next).min(out.len());
                sound.read(next, &mut out[..length], who);
            }
            return;
        };
        // Silence is exact, including when this is the incoming
        // half of a join. Its ramp still fades out the other reading.
        if self.level == 0.0 {
            out.fill([0.0; 2]);
            return;
        }
        let window = window.timed(curve.duration);
        let end = window.end.saturating_sub(window.first);
        match samples {
            Samples::Converted(file) => {
                let Some(frames) = file.whole() else {
                    long::copy::<ENVELOPE>(file, (window, self.level), next, out, who);
                    return;
                };
                for (frame, age) in out.iter_mut().zip(next..end) {
                    if let Some(at) = window.frame_at(age)
                        && let Ok(index) = usize::try_from(at)
                        && let Some(&read) = frames.get(index)
                    {
                        let read = gained(read, self.level);
                        *frame = if ENVELOPE {
                            gained(read, window.gain_at(age))
                        } else {
                            read
                        };
                    }
                }
            }
            Samples::Original(_) | Samples::Mapped(_) => {
                let before = leading(next, out.len());
                let out = &mut out[before..];
                let age = next.max(0);
                let Some(start) = window.frame_at(age) else {
                    return;
                };
                let length = usize::try_from(end - age)
                    .unwrap_or(usize::MAX)
                    .min(out.len());
                let out = &mut out[..length];
                match samples {
                    Samples::Original(reader) => reader.render(start, out, who),
                    // The curve already mirrors the recording's beat.
                    // Its parameter is always forward age.
                    Samples::Mapped(reader) => curve.render(reader, age, out, who),
                    Samples::Converted(_) => {}
                }
                if self.level.to_bits() != 1.0_f32.to_bits() {
                    for frame in &mut *out {
                        *frame = gained(*frame, self.level);
                    }
                }
                if ENVELOPE && (window.fade_in != 0 || window.fade_out != 0) {
                    for (frame, at) in out.iter_mut().zip(age..end) {
                        *frame = gained(*frame, window.gain_at(at));
                    }
                }
            }
        }
    }
}

/// Both ages advance together even during a stop or a seek.
#[derive(Clone, Copy, PartialEq)]
struct Previous {
    place: usize,
    ahead: i64,
}

/// Preserve either endpoint and the exact level of identical takes.
#[expect(
    clippy::cast_possible_truncation,
    reason = "round the sum once to the sample format"
)]
fn blend(old: Frame, new: Frame, gain: f32) -> Frame {
    if gain == 0.0 {
        return old;
    }
    if gain.to_bits() == 1.0_f32.to_bits() {
        return new;
    }
    let g = f64::from(gain);
    std::array::from_fn(|i| (f64::from(old[i]) * (1.0 - g) + f64::from(new[i]) * g) as f32)
}

/// One sound that is heard.
#[derive(Clone, Copy)]
struct Voice {
    place: usize,
    previous: Option<Previous>,
    curves: [Curve; 2],
    /// Age in the selection, or the next absolute file frame for a plain sound.
    next: i64,
    /// How loud it is, from 0 to [`FADE`].
    level: u8,
}

impl Voice {
    /// A finished selection has no tail. Once it ends the next piece can
    /// play at unity without mixing, preserving even the sign of a zero.
    fn finished(&self, sounds: &[Piece]) -> bool {
        self.window(sounds)
            .is_some_and(|window| window.frame_at(self.next).is_none())
    }

    /// Count the final step to zero but stop at the exact selected end.
    fn remaining(&self, sounds: &[Piece]) -> usize {
        let frames = usize::from(self.level).max(1);
        if let Some(w) = self.window(sounds) {
            let length = w.end.saturating_sub(w.first).saturating_sub(self.next);
            return frames.min(usize::try_from(length).unwrap_or(0).max(1));
        }
        frames
    }

    /// Add this voice to the output before adding the next. Each sample
    /// sees the same order and the same ramp as a sequence of single frames.
    fn fade(&mut self, sounds: &mut [Piece], up: bool, out: &mut [Frame], who: Patience) {
        let mut frames = [[0.0; 2]; FADE as usize];
        let skip = leading(self.next, out.len());
        self.next = self
            .next
            .saturating_add(i64::try_from(skip).expect("one fade"));
        self.copy(sounds, &mut frames[skip..out.len()], who);
        for (dst, frame) in out.iter_mut().zip(&frames) {
            self.level = if up {
                self.level.saturating_add(1).min(FADE)
            } else {
                self.level.saturating_sub(1)
            };
            let level = f32::from(self.level) / f32::from(FADE);
            for (out, side) in dst.iter_mut().zip(frame) {
                *out += side * level;
            }
        }
    }

    /// The next frames as they are.
    fn copy(&mut self, sounds: &mut [Piece], out: &mut [Frame], who: Patience) {
        let mut out = out;
        if let (Some(previous), Some(window)) = (self.previous, self.window(sounds))
            && self.next < window.fade_in
        {
            let before = leading(self.next, out.len());
            let (lead, rest) = out.split_at_mut(before);
            lead.fill([0.0; 2]);
            self.next = self
                .next
                .saturating_add(i64::try_from(before).unwrap_or(i64::MAX));
            let overlap = window.fade_in.saturating_sub(self.next);
            let (joined, rest) = rest.split_at_mut(
                usize::try_from(overlap)
                    .unwrap_or(usize::MAX)
                    .min(rest.len()),
            );
            out = rest;
            // A missing side contributes zeros, even for a short file.
            joined.fill([0.0; 2]);
            sounds[self.place].copy::<false>(self.next, joined, who, &self.curves[0]);
            for part in joined.chunks_mut(FADE as usize) {
                let mut old = [[0.0; 2]; FADE as usize];
                let at = self.next.saturating_add(previous.ahead);
                let skip = leading(at, part.len());
                sounds[previous.place].copy::<true>(
                    at.max(0),
                    &mut old[skip..part.len()],
                    who,
                    &self.curves[1],
                );
                for (new, earlier) in part.iter_mut().zip(&old) {
                    *new = blend(*earlier, *new, window.gain_at(self.next));
                    self.next += 1;
                }
            }
        }
        let length = i64::try_from(out.len()).unwrap_or(i64::MAX);
        let next = self.next;
        self.next = next.saturating_add(length);
        if let Some(piece) = sounds.get_mut(self.place) {
            piece.copy::<true>(next, out, who, &self.curves[0]);
        }
    }
}

impl Reel {
    pub(crate) fn new(
        keys: &[Source],
        find: &FindSound<'_>,
    ) -> Result<(Self, String), &'static str> {
        let mut sounds = Vec::with_capacity(keys.len());
        let mut room = original::LIMIT;
        let mut found = vec![];
        for edits in keys.chunk_by(|a, b| a.0 == b.0) {
            let file = find(edits[0].0);
            // A changed physical file must also retire the old reader.
            let rate = edits.iter().find_map(|(_, window)| {
                let w = (*window)?;
                w.map_rate.or_else(|| w.original.map(|range| range.rate))
            });
            let fingerprint = rate.and_then(|rate| file.as_ref()?.original(rate).map(Sound::id));
            found.push((file.is_some(), fingerprint));
            for &(_, window) in edits {
                sounds.push(Piece::prepare(file.as_ref(), window, &mut room)?);
            }
        }
        let reel = Self {
            pairs: Arc::default(),
            sounds,
            now: None,
            before: [None; FADING],
            waits: Waits::default(),
        };
        Ok((reel, format!("reel {keys:?} {found:?}")))
    }

    /// It waits for a disk for as long as `waits` says.
    pub(crate) fn waiting(self, waits: &Waits) -> Self {
        Self {
            waits: waits.clone(),
            ..self
        }
    }

    /// What each of its pieces reads, if that isn't in memory as a whole.
    pub(crate) fn grooves(&self) -> Arc<[Option<Groove>]> {
        self.sounds
            .iter()
            .map(|piece| piece.groove.clone())
            .collect()
    }

    pub(crate) fn prepare(
        table: &Table,
        find: &FindSound<'_>,
    ) -> Result<(Self, String), &'static str> {
        let (mut reel, mut made_from) = Self::new(&table.keys, find)?;
        if !table.pairs.is_empty() {
            reel.pairs = Arc::clone(&table.pairs);
            made_from = format!("{made_from} pairs {:?}", table.pairs);
        }
        Ok((reel, made_from))
    }

    fn hear(&mut self, payload: Payload) {
        let next = match payload {
            Payload::Motion { .. }
            | Payload::Grain { .. }
            | Payload::Pitch { .. }
            | Payload::Bend { .. } => {
                if let Some(voice) = &mut self.now {
                    voice.motion(payload);
                }
                return;
            }
            Payload::Continue { sound, at } => {
                self.now = usize::try_from(sound)
                    .ok()
                    .filter(|&i| i < self.sounds.len())
                    .map(|place| Voice {
                        place,
                        previous: None,
                        curves: [Curve::default(); 2],
                        next: at,
                        level: self.now.map_or(FADE, |v| v.level),
                    });
                return;
            }
            Payload::Sound { sound, at, begins } => {
                let place = usize::try_from(sound)
                    .ok()
                    .filter(|&i| i < self.sounds.len());
                place.map(|place| Voice {
                    place,
                    curves: [Curve::default(); 2],
                    previous: None,
                    next: at,
                    level: if begins { FADE } else { 0 },
                })
            }
            Payload::Crossfade { pair, at, other } => {
                self.pairs.get(pair as usize).map(|&(place, old)| Voice {
                    place,
                    curves: [Curve::default(); 2],
                    previous: Some(Previous {
                        place: old,
                        ahead: other.saturating_sub(at),
                    }),
                    next: at,
                    level: if at == 0 { FADE } else { 0 },
                })
            }
            Payload::Silence => None,
            _ => return,
        };
        if let Some(v) = next
            && !self
                .now
                .is_some_and(|before| before.place == v.place && before.next == v.next)
        {
            let piece = &mut self.sounds[v.place];
            if let Some(Samples::Original(original)) = &mut piece.samples
                && let Some(at) = piece.window.and_then(|w| w.frame_at(v.next))
            {
                original.begin(at);
            }
        }
        if let (Some(before), Some(mut after)) = (self.now, next) {
            if before.place == after.place
                && before.next == after.next
                && before.previous == after.previous
            {
                return;
            }
            // This cut already carries the preceding sound forward.
            // Adding the usual tail here would play it twice.
            if after.next == 0
                && let Some(old) = after.previous
                && before.place == old.place
                && before.next == old.ahead
            {
                after.level = before.level;
                self.now = Some(after);
                return;
            }
        }
        let Some(before) = mem::replace(&mut self.now, next) else {
            return;
        };
        if before.finished(&self.sounds) {
            return;
        }
        // The quietest makes room, if nothing is free.
        let level = |voice: &Option<Voice>| voice.map_or(0, |voice| voice.level);
        let room = self.before.iter_mut().min_by_key(|voice| level(voice));
        if let Some(room) = room {
            *room = Some(before);
        }
    }

    /// Whether the only thing to hear is one sound at its own level, or nothing.
    fn is_steady(&self) -> bool {
        let is_level = self.now.is_none_or(|voice| voice.level == FADE);
        is_level && self.before.iter().all(Option::is_none)
    }

    fn play(&mut self, mut out: &mut [Frame]) {
        let who = self.waits.get();
        if !self.is_steady() && !out.is_empty() {
            let until_level = self.now.map_or(0, |v| usize::from(FADE - v.level));
            let lengths = self
                .before
                .map(|voice| voice.map_or(0, |v| v.remaining(&self.sounds)));
            let steps = lengths
                .into_iter()
                .fold(until_level, usize::max)
                .min(out.len());
            let (ramp, rest) = out.split_at_mut(steps);
            if let Some(voice) = &mut self.now {
                voice.fade(&mut self.sounds, true, ramp, who);
            }
            for (before, count) in self.before.iter_mut().zip(lengths) {
                if let Some(voice) = before {
                    voice.fade(&mut self.sounds, false, &mut ramp[..count.min(steps)], who);
                }
                before.take_if(|voice| voice.level == 0 || voice.finished(&self.sounds));
            }
            out = rest;
        }
        if let Some(voice) = &mut self.now {
            voice.copy(&mut self.sounds, out, who);
        }
    }
}

impl Processor for Reel {
    fn process(&mut self, _: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let out = outputs.audio(0);
        let mut done = 0;
        for due in inputs.scheduled() {
            let at = due.at.get() as usize;
            self.play(&mut out[done..at]);
            done = at;
            self.hear(due.payload);
        }
        self.play(&mut out[done..]);
    }
}

#[cfg(test)]
mod tests;
