//! New devices and new versions of the song, while it plays.

use std::{
    mem,
    sync::{Arc, atomic::Ordering::Relaxed, mpsc::TryRecvError},
    time::{Duration, Instant},
};

use engine::{Controls, Schedule, Sound, split};
use model::{CannotFollow, Performance, Song};
use timing::{Latency, Loop, Occurrence, OutOfRange, Pulse, Quarters, RenderFrame};

use super::{
    Coming, Player,
    keeping::{Keeping, Keeps, keep},
    lanes_of, playing,
};
use crate::{
    Elsewhere, Rig, SessionError,
    devices::{Air, Meters},
    part::{Beginning, LIMITS, Mixer, Part, Ready, ready},
    stage::{FADE, Joining, Offer, Pace, Returned, Shared},
    trace::Tapped,
};

/// The longest that one call to `keep_up` spends on warming up new devices.
const SLICE: Duration = Duration::from_millis(3);

/// Frames warmed up at a time.
pub(super) const BLOCK: usize = 1_024;

pub(super) fn part(
    song: &Song,
    mut rig: Rig,
    began: &Beginning,
    start: impl FnOnce(&Ready) -> Result<(RenderFrame, Performance), OutOfRange>,
) -> Result<(Part<Controls>, Sound), SessionError> {
    if let Some(device) = rig.devices.get_mut(rig.speakers.index()) {
        // A tape would grow on the audio thread.
        *device = Box::new(Meters::new(rig.levels.clone(), rig.levels.count()));
    }
    for (id, node, late) in rig.outlets.drain(..) {
        let device = rig.devices.get_mut(node.index());
        if let Some((device, tap)) = device.zip(rig.levels.tap(id)) {
            let own = mem::replace(device, Box::new(Air));
            *device = Box::new(Tapped::new(own, Arc::clone(tap), late));
        }
    }
    let mut ready = ready(song, rig, began)?;
    let (first, performance) = start(&ready)?;
    ready.start.first = first;
    let Ready {
        plan,
        devices,
        buffers,
        start,
        speakers,
        entries,
        strips,
        levels,
        remotes,
        slowest,
        ..
    } = ready;
    let (engine, sound) = split(plan, devices, &start, buffers, speakers)?;
    Ok((
        Part {
            engine,
            performance,
            entries,
            later: crate::part::lanes::Later::new(start.first),
            mixer: Mixer::new(strips, levels),
            remotes,
            keeps: Keeps::new(),
            slowest,
            owed: vec![],
        },
        sound,
    ))
}

/// The devices of a new engine that work somewhere else, and where those are that
/// the one that plays has too. The new one counts the same moment this much later.
fn joining(coming: &Part<Controls>, now: &Part<Controls>, later: i64) -> Vec<Joining> {
    let joining = |remote: &Elsewhere| {
        let mut others = now.remotes.iter();
        let other = others.find(|other| other.turn.is_same(&remote.turn));
        let reach = coming.reach(remote);
        let shared = other.map(|other| Shared {
            reach,
            further: later + now.reach(other) - reach,
        });
        Joining::new(remote.turn.clone(), shared)
    };
    coming.remotes.iter().map(joining).collect()
}

impl Player {
    /// Change the devices without stopping. The new ones are warmed up on this
    /// side by `keep_up`, and take over at one exact frame of the song. Until
    /// then, and if they turn out not to work, the old ones play on.
    ///
    /// # Errors
    /// The rig cannot play this song, or another change is still under way.
    pub fn change(&mut self, rig: Rig) -> Result<(), SessionError> {
        if self.coming.is_some() {
            return Err(SessionError::Busy);
        }
        let now = &self.now;
        // If nothing can be heard any more, there is nothing to catch up with. A key
        // that is still down is over, and must not be struck again.
        let is_quiet = now.engine.is_quiet();
        let warm_up = self.setup.warm_up.filter(|_| !is_quiet);
        let warm_up = warm_up.or(is_quiet.then_some(0));
        // One that is silenced for good would stay so.
        let is_broken = now.engine.health().silenced.is_some();
        let others = (!is_quiet && !is_broken).then_some(now);
        let second = self.song.tempo().sample_rate();
        let mut rig = rig;
        if !self.is_at_rest {
            let heard = now.heard()?.get();
            let from = warm_up.map_or(i64::MIN, |frames| heard.saturating_sub(i64::from(frames)));
            rig.include_launches(&self.song, &now.performance, Occurrence::new(from))?;
        }
        if let Some(playing) = others {
            for (id, split) in &rig.splits {
                if let Some(old) = playing.entries.splits.get(id) {
                    split.inherit(old, playing.engine.next().get());
                }
            }
        }
        let mut keeping = keep(&mut rig, others, (warm_up.is_none(), second));
        let warm_up = match (warm_up, keeping.remembers) {
            _ if !keeping.shares_any() && !keeping.only_inputs => warm_up,
            // From the start of the song, unless nothing is new.
            (None, remembers) => remembers.filter(|&remembers| remembers == 0),
            (Some(most), remembers) => Some(remembers.map_or(most, |frames| frames.min(most))),
        };
        let mut shift = 0;
        let route = now.performance.route();
        let began = Beginning {
            tempo: route.first_tempo().clone(),
            from: now.entries.from,
            looping: route.first(),
        };
        let (mut part, sound) = part(&self.song, rig, &began, |ready| {
            let wait = ready.entries.wait;
            shift = i64::from(wait.get()) - i64::from(now.entries.wait.get());
            let target = now.engine.next().get() + shift;
            let warm = warm_up.map(|frames| target - i64::from(wait.get()) - i64::from(frames));
            let from = ready.start.first;
            let requested = warm.map_or(from, |warm| from.max(RenderFrame::new(warm)));
            let first = ready
                .entries
                .available(&now.performance, &self.song, requested)?;
            if warm.is_none() && first != requested {
                return Err(OutOfRange);
            }
            let performance = ready
                .entries
                .picked_up(&now.performance, &self.song, first)?;
            let is_over = is_quiet.then(|| performance.clone().without_hands());
            Ok((first, is_over.unwrap_or(performance)))
        })?;
        part.keeps = mem::take(&mut keeping.keeps);
        keeping.starts(part.engine.next().get());
        if self.is_at_rest {
            part.engine.stop();
        }
        for (from, looping, tempo) in self.now.performance.route().turns() {
            let pulse = Pulse {
                tempo: tempo.clone(),
                meters: self.song.meters().clone(),
            };
            part.tell_pulse(from, &pulse)?;
            part.tell_of(from, looping)?;
        }
        let remotes = joining(&part, now, shift);
        for remote in &remotes {
            remote.warm_up();
        }
        let is_listened_to = keeping.shares_any();
        self.watch.is_listened_to.store(is_listened_to, Relaxed);
        self.coming = Some(Coming {
            keeping,
            part,
            sound: Some(sound),
            shift,
            remotes,
            missed: 0,
            before: self.changed_at,
        });
        Ok(())
    }

    /// Carry on with an edited song. What has not been handed over yet is played
    /// from it, and notes that are no longer in it end. While it is stopped its tempo
    /// makes no difference.
    ///
    /// # Errors
    /// Two controls have the same id, or the tempo changed where something has
    /// been handed over already or is slower than a device has room for. The
    /// old song plays on.
    pub fn edit(&mut self, song: Song) -> Result<(), SessionError> {
        let mut song = song;
        let lanes = lanes_of(&song);
        if lanes.len() != song.control_count() {
            return Err(SessionError::WrongTracks);
        }
        if self.is_at_rest {
            // Nothing on it is heard. Its controls stay where they are, unless their
            // lanes have changed.
            let values = (0..song.control_count()).map(|control| {
                let id = song.control_id(control);
                if self.lanes.get(&id) != lanes.get(&id) {
                    return song.value_at(control, self.starts);
                }
                let was = self.song.control_called(id)?;
                self.song.value_at(was, Quarters::ZERO)
            });
            song = song.at_rest(&values.collect::<Vec<_>>(), self.song.pulse().clone());
        }
        let joins = self.free()?;
        let from = if song.pulse() == self.song.pulse() {
            None
        } else {
            let coming = self.coming.iter().map(|coming| coming.part.slowest);
            let mut slowest = coming.chain([self.now.slowest]).flatten();
            if slowest.any(|slowest| slowest > song.tempo().slowest()) {
                return Err(SessionError::CannotFollow);
            }
            Some(joins)
        };
        let follow = |performance: &Performance| {
            let mut followed = performance.clone();
            if let Some(from) = from {
                followed.change_tempo(from, song.tempo())?;
            }
            let released = followed.follow(&self.song, &song, joins)?;
            Ok::<_, CannotFollow>((followed, released))
        };
        let now = follow(&self.now.performance)?;
        let coming = self.coming.as_ref().map(|coming| &coming.part.performance);
        let coming = coming.map(follow).transpose()?;
        if let Some(from) = from {
            self.now.tell_pulse(from, song.pulse())?;
        }
        let (now, released) = now;
        self.now.performance = now;
        self.now.release(&song, &released);
        if let (Some(coming), Some((performance, released))) = (&mut self.coming, coming) {
            coming.part.performance = performance;
            coming.part.release(&song, &released);
            let told = from.map(|from| coming.part.tell_pulse(from, song.pulse()));
            if let Err(error) = told.transpose() {
                // The old devices know, and play on.
                if let Some(coming) = self.coming.take() {
                    self.is_over(coming.keeping);
                }
                self.refused = Some(error);
            }
        }
        (self.song, self.lanes) = (song, lanes);
        Ok(())
    }

    /// Up to which place in the song the tempo is settled for the next frames,
    /// whatever happens in them. If the song comes back to the start of its loop by
    /// then, that is all of the loop.
    ///
    /// # Errors
    /// It does not fit.
    pub fn settled(&self, frames: u32) -> Result<Quarters, OutOfRange> {
        let route = self.now.performance.route();
        let from = self.free()?;
        let to = Occurrence::new(from.get().checked_add(frames.into()).ok_or(OutOfRange)?);
        let [from, to] = [route.quarters_at(from)?, route.quarters_at(to)?];
        let pass = route.pass(route.pass_at(from)?)?;
        let last = pass.to.map_or(to, |end| to.min(end));
        last.minus(pass.repeated)
    }

    /// The first frame of the song that everything can still be told of.
    fn free(&self) -> Result<Occurrence, OutOfRange> {
        let ahead = self.setup.ahead;
        let from = self.now.free(ahead)?;
        let coming = self.coming.as_ref();
        let coming = coming.map(|coming| coming.part.free(ahead)).transpose()?;
        Ok(coming.map_or(from, |coming| from.max(coming)))
    }

    /// Repeat another part of the song as soon as possible, or none. If the song
    /// is behind that part by then, it plays on to its end. Returns the frame of
    /// the song from which that holds.
    ///
    /// # Errors
    /// The loop is too short, or it has changed too often. Nothing changes.
    pub fn change_loop(&mut self, looping: Option<Loop>) -> Result<Occurrence, SessionError> {
        let from = self.free()?;
        self.now.change_loop(from, looping)?;
        if let Some(coming) = &mut self.coming {
            coming.part.change_loop(from, looping)?;
        }
        Ok(from)
    }

    /// What repeats, after every change so far.
    #[must_use]
    pub fn looping(&self) -> Option<Loop> {
        self.now.performance.route().looping()
    }

    #[must_use]
    pub const fn is_changing(&self) -> bool {
        self.coming.is_some()
    }

    /// Where in the song the last change of devices was heard, counted in frames
    /// from the first beat.
    #[must_use]
    pub const fn changed_at(&self) -> Option<Occurrence> {
        self.changed_at
    }

    /// Why the last change of devices was given up, if it was.
    pub const fn refused(&mut self) -> Option<SessionError> {
        self.refused.take()
    }

    /// Hand over whatever will be needed soon. Call it often: several times in
    /// the time that `setup.ahead` gives.
    ///
    /// # Errors
    /// The engine that is playing could not take it.
    pub fn keep_up(&mut self) -> Result<(), SessionError> {
        self.listen_to_editors();
        if let Some(error) = self.stop_error.take() {
            return Err(error);
        }
        self.take_back();
        self.listened.retain(|share| !share.tidy());
        let end = self
            .now
            .engine
            .next()
            .later_by(Latency::new(self.setup.ahead))?;
        self.now.engine.collect();
        self.now.settle();
        self.now.hand_over(&self.song, end, |_, _| {})?;
        if let Some(warm_up) = self.setup.warm_up {
            // Allow for the different clocks of the retiring and
            // arriving tracks. Keep the hands in the take until Stop.
            let longest = i64::from(warm_up) + i64::from(LIMITS.latency.get()) * 2;
            let before = Occurrence::new(self.now.heard()?.get().saturating_sub(longest));
            self.now.performance.forget_written_before(before);
            if self.is_at_rest {
                self.now.performance.forget_hands_before(before);
            }
        }
        if let Err(error) = self.bring_in() {
            if let Some(coming) = self.coming.take() {
                self.is_over(coming.keeping);
            }
            self.refused = Some(error);
        }
        Ok(())
    }

    /// The new devices are not coming after all.
    pub(super) fn give_up(&mut self) {
        if let Some(coming) = self.coming.take() {
            self.changed_at = coming.before;
            self.is_over(coming.keeping);
        }
    }

    /// Only one engine is left with whatever two had.
    fn is_over(&mut self, keeping: Keeping) {
        self.watch.is_listened_to.store(false, Relaxed);
        self.listened.extend(keeping.end());
    }

    /// What the stage has sent back.
    pub(super) fn take_back(&mut self) {
        loop {
            match (self.returned.try_recv(), &mut self.coming) {
                (Ok(Returned::Late(offer)), Some(coming)) => {
                    coming.keeping.listen(false);
                    coming.sound = Some(offer.sound);
                    coming.missed += 1;
                }
                (Ok(Returned::GivenUp { .. }), Some(_)) => self.give_up(),
                (Ok(Returned::Retired(leaving)), Some(_)) => {
                    let Some(coming) = self.coming.take() else {
                        return;
                    };
                    self.changed_at = leaving.at.occurrence(self.now.entries.wait).ok();
                    let old = mem::replace(&mut self.now, coming.part);
                    self.past = self.together(old.engine.health());
                    self.is_over(coming.keeping);
                }
                (Ok(_), None) => {}
                (Err(TryRecvError::Empty | TryRecvError::Disconnected), _) => return,
            }
        }
    }

    /// Warm up new devices for a moment, and offer them once they have caught up.
    fn bring_in(&mut self) -> Result<(), SessionError> {
        let Some(coming) = &mut self.coming else {
            return Ok(());
        };
        let (began, ahead) = (Instant::now(), self.setup.ahead);
        coming.part.settle();
        let mut quiet = [[0.0; 2]; BLOCK];
        coming.part.engine.collect();
        while let Some(sound) = &mut coming.sound {
            if let Some(stopped) = coming.part.engine.health().stopped {
                return Err(stopped.into());
            }
            let (next, playing) = (sound.next().get(), playing(&self.now) + coming.shift);
            let edge = coming.remotes.iter().filter_map(Joining::edge).min();
            let end = match edge {
                // It can't get past that before it is heard, so the stage has to do
                // the last of it.
                Some(edge) => edge.min(playing),
                // The stage has to hear of it before the moment comes.
                None => playing + i64::from(ahead.max(FADE)) * i64::from(coming.missed + 1),
            };
            let left = usize::try_from(end.saturating_sub(next)).unwrap_or(0);
            if left == 0 {
                let is_ready = !coming.keeping.begin(next, &coming.remotes)
                    && (coming.keeping).is_sure(next, coming.part.entries.wait);
                if !is_ready {
                    return Ok(());
                }
                let at = RenderFrame::new(next - coming.shift);
                let at = edge.is_none().then_some(at);
                if let Some(at) = at {
                    self.changed_at = Some(at.occurrence(self.now.entries.wait)?);
                }
                let end = RenderFrame::new(next.max(playing));
                let end = end.later_by(Latency::new(ahead))?;
                coming.part.hand_over(&self.song, end, |_, _| {})?;
                if let Some(sound) = coming.sound.take() {
                    coming.keeping.listen(true);
                    // There is room, because only one change is under way.
                    let _sent = self.offers.try_send(Offer {
                        sound,
                        at,
                        shift: coming.shift,
                        remotes: coming.remotes.clone(),
                        pace: Pace::of(&coming.remotes),
                    });
                }
                return Ok(());
            }
            if began.elapsed() > SLICE {
                return Ok(());
            }
            let end = sound
                .next()
                .later_by(Latency::new(ahead.saturating_add(1_024)))?;
            coming.part.hand_over(&self.song, end, |_, _| {})?;
            sound.play(&mut quiet[..left.min(BLOCK)]);
            coming.part.engine.collect();
        }
        // It may be playing already, or be about to catch up.
        let next = coming.part.engine.next().get();
        let end = RenderFrame::new(next.max(playing(&self.now) + coming.shift));
        let end = end.later_by(Latency::new(ahead))?;
        coming.part.hand_over(&self.song, end, |_, _| {})
    }
}
