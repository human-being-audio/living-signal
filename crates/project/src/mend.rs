//! A song that can't be played as it is, after somebody has damaged or merged it. What is
//! wrong is left out or set back, as little as possible, and said.

use std::collections::HashMap;

use timing::Quarters;
use touch::KEYS;

use crate::{
    Clip, MeterChange, Mix, Placement, Project, Region, Slot, Step, TempoPoint, Track,
    tempo::FASTEST,
};

/// What is wrong with a song, in words that fit into a list.
#[derive(Debug, Default)]
pub(crate) struct Mends {
    lost: Said,
    kept: Said,
}

impl Mends {
    /// It was left out or set back, and saving the song loses it.
    pub(crate) fn add(&mut self, what: String) {
        self.lost.add(what);
    }

    /// It does nothing, and is still in the file after saving. So this is no reason not to
    /// save the song.
    pub(crate) fn keep(&mut self, what: String) {
        self.kept.add(what);
    }

    /// What was lost, and what is kept.
    pub(crate) fn finish(self) -> (Vec<String>, Vec<String>) {
        (self.lost.finish(), self.kept.finish())
    }
}

#[derive(Debug, Default)]
struct Said {
    /// In the order in which they were found, and how often.
    said: Vec<(String, usize)>,
    places: HashMap<String, usize>,
}

impl Said {
    fn add(&mut self, what: String) {
        let place = *self.places.entry(what).or_insert_with_key(|what| {
            self.said.push((what.clone(), 0));
            self.said.len() - 1
        });
        self.said[place].1 += 1;
    }

    fn finish(self) -> Vec<String> {
        let words = |(what, count): (String, usize)| match count {
            1 => what,
            count => format!("{what} ({count} times)"),
        };
        self.said.into_iter().map(words).collect()
    }
}

fn called(name: &str, kind: &str, place: usize) -> String {
    if name.is_empty() {
        format!("{kind} {}", place + 1)
    } else {
        name.to_owned()
    }
}

/// A number that can be set, as near as possible.
fn within(value: f32, least: f32, most: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(least, most)
    }
}

impl Project {
    /// Have it be a song that can be played. Nothing is touched that is all right.
    pub(crate) fn mend(&mut self, mends: &mut Mends) {
        self.mend_tempo(mends);
        for at in 0..self.clips.len() {
            self.mend_clip(at, mends);
        }
        for at in 0..self.tracks.len() {
            self.mend_track(at, mends);
        }
        for at in 0..self.controls.len() {
            let control = &mut self.controls[at];
            let count = control.steps.len();
            let fits = |step: &Step| step.at >= Quarters::ZERO && step.value.is_finite();
            control.steps.retain(fits);
            let name = called(&control.name, "control", at);
            (control.steps.len()..count).for_each(|_| mends.add(format!("a point of {name}")));
            control.steps.sort_by_key(|step| step.at);
            for _ in 0..control.clean_lines() {
                mends.add(format!("part of a line of {name}"));
            }
        }
        self.mend_ways(mends);
        self.mend_keys(mends);
        self.mend_mixes(mends);
        self.mend_scenes(mends);
        let mut song = self.song(48_000);
        if song.is_err() {
            for track in self.tracks.iter_mut() {
                track.placements.clear();
            }
            mends.add("all of the Arrangement".into());
            song = self.song(48_000);
        }
        let plays = |looping| {
            song.as_ref()
                .is_ok_and(|song| song.tempo().repeat(looping).is_ok())
        };
        if !self.region.whole().is_some_and(plays) {
            self.region = Region::default();
            mends.add("the loop".into());
        }
    }

    fn mend_tempo(&mut self, mends: &mut Mends) {
        if self.meters().is_err() {
            self.meters.sort_by_key(|meter| meter.bar);
            self.meters.dedup_by_key(|meter| meter.bar);
            let alone = |meter: &MeterChange| Self {
                meters: vec![*meter],
                ..Self::default()
            };
            self.meters.retain(|meter| alone(meter).meters().is_ok());
            if self.meters().is_err() {
                self.meters.clear();
            }
            mends.add("the time signatures".into());
        }
        if self.speed <= Quarters::ZERO || self.speed > FASTEST {
            self.speed = Self::default().speed;
            mends.add("the tempo".into());
        }
        // At the highest rate there is, everything takes the most frames.
        if self.pulse(192_000).is_err() {
            self.tempos.sort_by_key(|point| point.at);
            let alone = |point: &TempoPoint| Self {
                speed: self.speed,
                tempos: vec![*point],
                ..Self::default()
            };
            let mut points = self.tempos.clone();
            points.retain(|point| alone(point).pulse(192_000).is_ok());
            // The first two on one beat are a jump, and any more are too many.
            let mut before = [None; 2];
            points.retain(|point| {
                let is_new = before != [Some(point.at); 2];
                before = [before[1], Some(point.at)];
                is_new
            });
            self.tempos = points;
            if self.pulse(192_000).is_err() {
                self.tempos.clear();
            }
            if self.pulse(192_000).is_err() {
                self.speed = Self::default().speed;
            }
            mends.add("the tempo".into());
        }
    }

    fn mend_clip(&mut self, at: usize, mends: &mut Mends) {
        if self.clips[at].plays() {
            return;
        }
        let mut clip = Clip::clone(&self.clips[at]);
        let name = called(&clip.name, "clip", at);
        if !model::Clip::long_enough(clip.length) {
            clip.length = Quarters::whole(4);
            mends.add(format!("the length of {name}"));
        }
        let count = clip.notes.len();
        // One note after another, with nothing on the same key at once, or on one that there
        // isn't.
        clip.notes.sort_by_key(|note| (note.key, note.at));
        let mut last: Option<(u8, Quarters)> = None;
        let length = clip.length;
        clip.notes.retain(|note| {
            let end = note.at.plus(note.length).ok();
            let end =
                end.filter(|&end| note.at >= Quarters::ZERO && note.at < end && end <= length);
            let is_free = last.is_none_or(|(key, end)| key != note.key || end <= note.at);
            let Some(end) = end.filter(|_| is_free && note.key < KEYS) else {
                return false;
            };
            last = Some((note.key, end));
            true
        });
        clip.notes.sort_by_key(|note| (note.at, note.key));
        if !clip.plays() {
            clip.notes.clear();
        }
        (clip.notes.len()..count).for_each(|_| mends.add(format!("a note in {name}")));
        self.clips[at] = clip;
    }

    fn mend_track(&mut self, at: usize, mends: &mut Mends) {
        // How fast it goes makes no difference to what fits where.
        let alone = |track: &Track| Self {
            clips: self.clips.clone(),
            tracks: [Track {
                placements: track.placements.clone(),
                nudge_microseconds: track.nudge_microseconds,
                ..Track::default()
            }]
            .into_iter()
            .collect(),
            ..Self::default()
        };
        let one = alone(&self.tracks[at]);
        let (plays, is_near) = (one.song(48_000).is_ok(), one.nudges(192_000).is_ok());
        if plays && is_near {
            return;
        }
        let mut track = Track::clone(&self.tracks[at]);
        let name = called(&track.name, "track", at);
        if !is_near {
            track.nudge_microseconds = 0;
            mends.add(format!("the timing of {name}"));
        }
        if !plays {
            let count = track.placements.len();
            let fits = |placed: &Placement| {
                let clip = self.clips.get(placed.clip as usize);
                placed.at >= Quarters::ZERO
                    && placed.length > Quarters::ZERO
                    && placed.at.plus(placed.length).is_ok()
                    && placed.offset >= Quarters::ZERO
                    && clip
                        .is_some_and(|clip| placed.offset < clip.length && self.rolls_fit(placed))
            };
            track.placements.retain(fits);
            let unfit = track.placements.len()..count;
            unfit.for_each(|_| mends.add(format!("a clip on {name} that can't be played")));
            // A later one covers the end of the one before.
            track.placements.sort_by_key(|placed| placed.at);
            let mut kept: Vec<Placement> = vec![];
            for placed in std::mem::take(&mut track.placements) {
                let covers = |last: &mut Placement| {
                    let left = placed.at.minus(last.at).unwrap_or_default();
                    let does = left < last.length;
                    last.length = last.length.min(left);
                    does
                };
                if kept.last_mut().is_some_and(covers) {
                    mends.add(format!("clips on {name} that covered each other"));
                }
                kept.pop_if(|last| last.length <= Quarters::ZERO);
                kept.push(placed);
            }
            track.placements = kept;
            if alone(&track).song(48_000).is_err() {
                track.placements.clear();
                mends.add(format!("the clips on {name}"));
            }
        }
        self.tracks[at] = track;
    }

    /// No track goes round in a circle. Those that come first keep their way.
    fn mend_ways(&mut self, mends: &mut Mends) {
        for at in 0..self.tracks.len() {
            let is_loud = |volume: f32| !(Mix::QUIETEST..=Mix::LOUDEST).contains(&volume);
            if self.tracks[at]
                .sends
                .iter()
                .any(|send| is_loud(send.volume))
            {
                let name = called(&self.tracks[at].name, "track", at);
                for send in &mut self.tracks[at].sends {
                    send.volume = within(send.volume, Mix::QUIETEST, Mix::LOUDEST);
                }
                mends.add(format!("how much {name} sends"));
            }
        }
        if self.check_ways().is_ok() {
            return;
        }
        let ways: Vec<_> = self
            .tracks
            .iter()
            .map(|on| (on.into, on.sends.clone()))
            .collect();
        for track in self.tracks.iter_mut() {
            (track.into, track.sends) = (None, vec![]);
        }
        let mut joined = Joined::new(vec![vec![]; self.tracks.len()]);
        for (at, (into, sends)) in ways.into_iter().enumerate() {
            let name = called(&self.tracks[at].name, "track", at);
            // What is in order so far stays so, if nothing leads back to here.
            if let Some(to) = into {
                if joined.try_add(at, to as usize) {
                    self.tracks[at].into = into;
                } else {
                    mends.add(format!("where {name} goes"));
                }
            }
            for send in sends {
                if joined.try_add(at, send.to as usize) {
                    self.tracks[at].sends.push(send);
                } else {
                    mends.add(format!("where {name} sends"));
                }
            }
        }
    }

    /// Main paths come first. A key only stays connected if the
    /// sound it would admit cannot reach its own source again.
    fn mend_keys(&mut self, mends: &mut Mends) {
        if self.check_keys().is_ok() {
            return;
        }
        let count = self.tracks.len();
        let mut joined = Joined::new((0..count).map(|at| self.ways(at).collect()).collect());
        let ids: Vec<_> = self.tracks.iter().map(|track| track.id).collect();
        for (at, track) in self.tracks.iter_mut().enumerate() {
            for device in &mut track.devices {
                let Some(from) = device.listens_to().map(|n| n as usize) else {
                    continue;
                };
                if !joined.try_add(from, at) {
                    device.listen_to(None);
                    let title = called(&track.name, "track", at);
                    if let Some(&id) = ids.get(from) {
                        self.beside.silence_key(device.id, id);
                        mends.keep(format!("the ducker on {title} would make a circle, so its key is kept disconnected"));
                    } else {
                        mends.add(format!("what the ducker on {title} listens to"));
                    }
                }
            }
        }
    }

    fn mend_mixes(&mut self, mends: &mut Mends) {
        let count = self.tracks.len();
        for at in 0..=count {
            let Some(strip) = self.strip(at).filter(|strip| !strip.mix.is_sensible()) else {
                continue;
            };
            let name = if at == count {
                "the mix".to_owned()
            } else {
                called(&strip.name, "track", at)
            };
            if let Some(strip) = self.strip_mut(at) {
                let Mix { volume, pan, .. } = strip.mix;
                strip.mix.volume = within(volume, Mix::QUIETEST, Mix::LOUDEST);
                strip.mix.pan = within(pan, -1.0, 1.0);
                mends.add(format!("the volume or pan of {name}"));
            }
        }
    }

    fn mend_scenes(&mut self, mends: &mut Mends) {
        let (tracks, clips) = (self.tracks.len(), self.clips.len());
        let is_there = |slot: &Slot| !matches!(slot, Slot::Clip(clip) if *clip as usize >= clips);
        for at in 0..self.scenes.len() {
            let slots = &self.scenes[at].slots;
            if slots.len() <= tracks && slots.iter().all(is_there) {
                continue;
            }
            let name = called(&self.scenes[at].name, "scene", at);
            let scene = &mut self.scenes[at];
            scene.slots.truncate(tracks);
            for slot in &mut scene.slots {
                if !is_there(slot) {
                    *slot = Slot::Empty;
                }
            }
            while scene.slots.pop_if(|slot| *slot == Slot::Empty).is_some() {}
            mends.add(format!("a slot of {name} that launches nothing"));
        }
    }
}

/// Restore edges in file order, using only those accepted so far.
/// Visit each reachable track at most once per decision. Reuse the
/// graph and storage even for a long chain of broken routes.
struct Joined {
    ways: Vec<Vec<usize>>,
    seen: Vec<bool>,
    queue: Vec<usize>,
}

impl Joined {
    fn new(ways: Vec<Vec<usize>>) -> Self {
        Self {
            seen: vec![false; ways.len()],
            queue: vec![],
            ways,
        }
    }

    fn try_add(&mut self, from: usize, to: usize) -> bool {
        if from == to || from >= self.ways.len() || to >= self.ways.len() {
            return false;
        }
        for old in self.queue.drain(..) {
            self.seen[old] = false;
        }
        self.seen[to] = true;
        self.queue.push(to);
        let mut at = 0;
        while let Some(&track) = self.queue.get(at) {
            for &next in &self.ways[track] {
                if next == from {
                    return false;
                }
                if let Some(seen) = self.seen.get_mut(next)
                    && !*seen
                {
                    self.queue.push(next);
                    *seen = true;
                }
            }
            at += 1;
        }
        self.ways[from].push(to);
        true
    }
}
