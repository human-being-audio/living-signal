//! What is done to a song while it plays, and what is left of that.

use engine::{Controls, Frame, Schedule, ScheduleError};
use model::{NoteEvent, Scene, Song, SongError, Take, TurnError};
use project::Strip;
use timing::{Launch, Occurrence, OutOfRange, Quarters, RenderFrame};

use super::Player;
use crate::{
    LaunchError, Quantize, SessionError, Traces,
    part::{self, as_heard},
};

#[cfg(test)]
mod tests;

/// When a key was pressed, by the sound that was being played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    /// The frame, counted from the first that the stage played.
    pub sound: i64,
    /// How many frames later it goes into its instrument. If that is long enough
    /// for the news to get there, it always takes equally long.
    pub margin: u32,
}

impl Player {
    /// Launch a scene now, meaning at what is being heard now. It lands on the
    /// first allowed moment that every track in it can still reach.
    ///
    /// # Errors
    /// The scene cannot be played whole.
    pub fn launch(&mut self, scene: &Scene, quantize: Quantize) -> Result<Launch, LaunchError> {
        let heard = self.now.now()?;
        let coming = self
            .coming
            .as_mut()
            .map(|coming| &mut coming.part.performance);
        let mut parts: Vec<_> = [&mut self.now.performance]
            .into_iter()
            .chain(coming)
            .collect();
        let launch = part::launch(&self.song, heard, &mut parts, scene, quantize)?;
        Ok(as_heard(launch, self.first()?)?)
    }

    /// Play once, on the earliest frame all the tracks can reach.
    /// A later hit can supersede the stop this one leaves behind.
    ///
    /// # Errors
    /// The group cannot start and stop together, so nothing changes.
    pub fn hit(&mut self, scene: &Scene, length: Quarters) -> Result<Launch, LaunchError> {
        let heard = self.now.now()?;
        let coming = self
            .coming
            .as_mut()
            .map(|coming| &mut coming.part.performance);
        let mut parts: Vec<_> = [&mut self.now.performance]
            .into_iter()
            .chain(coming)
            .collect();
        let launch = part::hit(&self.song, heard, &mut parts, scene, length)?;
        Ok(as_heard(launch, self.first()?)?)
    }

    /// The first editable occurrence on both sides of a device change.
    /// Together with now, this is what limits the next bar for a slot.
    pub(crate) fn open_for_launch(&self, track: usize) -> Occurrence {
        let open = self.now.performance.played_to(track);
        self.coming.as_ref().map_or(open, |next| {
            open.max(next.part.performance.played_to(track))
        })
    }

    /// The largest device delay on the path which held up a
    /// launch. An incoming engine can be ahead of the current one.
    #[must_use]
    pub fn launch_delay(&self, track: usize) -> Option<(std::sync::Arc<str>, timing::Latency)> {
        if track >= self.song.track_count() {
            return None;
        }
        let id = self.song.track_id(track);
        let part = self.coming.as_ref().map_or(&self.now, |next| {
            if next.part.performance.played_to(track) > self.now.performance.played_to(track) {
                &next.part
            } else {
                &self.now
            }
        });
        part.entries.delays.get(&id).cloned()
    }

    /// Where a scene would land if it were launched now.
    ///
    /// # Errors
    /// No moment it could land on fits.
    pub fn would_land(&self, scene: &Scene, quantize: Quantize) -> Result<Launch, OutOfRange> {
        let coming = self.coming.as_ref().map(|coming| &coming.part.performance);
        let parts: Vec<_> = [&self.now.performance].into_iter().chain(coming).collect();
        let heard = self.now.now()?;
        let launch = part::would_land(&self.song, heard, &parts, scene, quantize)?;
        as_heard(launch, self.first()?)
    }

    /// The frame of the song that the listener's first frame would be.
    pub(super) fn first(&self) -> Result<Occurrence, OutOfRange> {
        RenderFrame::new(self.from().get()).occurrence(self.wait)
    }

    /// A key goes down or up by hand. Its instrument hears it as soon as it can,
    /// and a take has it where the song was when it was pressed. Without a
    /// moment that is now.
    ///
    /// # Errors
    /// There is no such track, or the devices that play now, or the next ones, can take
    /// no more. The key was not pressed. One that comes up is never refused for that.
    pub fn press(
        &mut self,
        track: usize,
        event: NoteEvent,
        moment: Option<Moment>,
    ) -> Result<(), SessionError> {
        let next = self.now.heard()?;
        let (mut frame, mut heard) = (next, next);
        if let Some(Moment { sound, margin }) = moment {
            let first = self.first()?.get();
            let sound = first.checked_add(sound).ok_or(OutOfRange)?;
            let late = sound.checked_add(margin.into()).ok_or(OutOfRange)?;
            frame = next.max(Occurrence::new(late));
            heard = next.min(Occurrence::new(sound));
        }
        if track >= self.song.track_count() {
            return Err(SessionError::WrongTracks);
        }
        let id = self.song.track_id(track);
        let enters = self.now.enters(id, frame)?;
        // Another one isn't heard yet, and this one is. An instrument that they share is
        // only told by one of them, so it has to be on the same frame for both.
        let coming = self.coming.as_mut().map(|coming| &mut coming.part);
        let own = coming.as_ref().map(|coming| {
            let is_shared = coming.shares(id, &self.now);
            if is_shared {
                Ok(enters)
            } else {
                coming.enters(id, frame)
            }
        });
        let own = own.transpose()?;
        let mut coming = coming.zip(own);
        // Both play a key or neither does, or it would be in a take without having been
        // heard, or never come up. To let go there is always a way.
        if matches!(event, NoteEvent::On { .. })
            && (!self.now.has_room(track, id, enters)
                || coming
                    .as_mut()
                    .is_some_and(|(other, own)| !other.has_room(track, id, *own)))
        {
            return Err(ScheduleError::Full.into());
        }
        self.now.press((track, id), event, enters, heard)?;
        if let Some((coming, own)) = coming {
            coming.press((track, id), event, own, heard)?;
        }
        Ok(())
    }

    /// Set the knobs that have no lane. Coalesce until the next
    /// handover to the sound thread, on both engines during a change.
    pub fn set_bases(&mut self, bases: &crate::Bases) {
        let turn = |part: &mut part::Part<Controls>| {
            part.entries
                .free
                .turn(bases, part.engine.next(), &mut part.owed);
        };
        turn(&mut self.now);
        if let Some(coming) = &mut self.coming {
            turn(&mut coming.part);
        }
    }

    /// Turn everything in the mix up or down as soon as possible. Every step is
    /// smoothed over 5 ms. What isn't in there falls silent.
    pub fn mix(&mut self, gains: &[(Strip, Frame)]) {
        self.now.mix(gains);
        if let Some(coming) = &mut self.coming {
            coming.part.mix(gains);
        }
    }

    /// How loud each track, and then the whole mix, has been since the last time.
    #[must_use]
    pub fn levels(&self) -> Vec<Frame> {
        self.now.levels(&self.song)
    }

    /// What everything that is heard looks like. Others take its place when the devices
    /// change.
    #[must_use]
    pub fn traces(&self) -> Traces {
        self.now.traces()
    }

    /// Turn a control now, landing the way a launch does.
    ///
    /// # Errors
    /// The control cannot follow. It stays as it was.
    pub fn turn(
        &mut self,
        control: usize,
        value: f64,
        quantize: Quantize,
    ) -> Result<Launch, TurnError> {
        self.change_control(control, Some(value), quantize)
    }

    /// Give a control back to its lane on the first possible frame
    /// at the requested quantization, just like a turn.
    ///
    /// # Errors
    /// The control is missing or the beat cannot be played.
    pub fn release(&mut self, control: usize, quantize: Quantize) -> Result<Launch, TurnError> {
        self.change_control(control, None, quantize)
    }

    /// The most recent request still held by hand, even if it has
    /// not sounded yet.
    #[must_use]
    pub fn held_control(&self, control: usize) -> Option<f64> {
        self.now.performance.held_control(control)
    }

    pub(super) fn change_control(
        &mut self,
        control: usize,
        value: Option<f64>,
        quantize: Quantize,
    ) -> Result<Launch, TurnError> {
        let out_of_range = |OutOfRange| TurnError::OutOfRange;
        let heard = self.now.now().map_err(out_of_range)?;
        let coming = self
            .coming
            .as_mut()
            .map(|coming| &mut coming.part.performance);
        let mut parts: Vec<_> = [&mut self.now.performance]
            .into_iter()
            .chain(coming)
            .collect();
        let turned = (control, value);
        let launch = part::turn(&self.song, heard, &mut parts, turned, quantize)?;
        self.editors.yield_to(self.song.control_id(control));
        let first = self.first().map_err(out_of_range)?;
        as_heard(launch, first).map_err(out_of_range)
    }

    /// Where a new gesture starts, even before the last turn has sounded.
    #[must_use]
    pub fn knob(&self, control: usize) -> Option<f64> {
        if control >= self.song.control_count() {
            return None;
        }
        self.held_control(control).or_else(|| {
            // Before the first block the only value sent may be the
            // resting base. Use where this run begins, even if Start
            // has since been moved for the next one.
            if self.now.performance.control_played_to(control) <= self.from() {
                self.song.value_at(control, self.setup.from)
            } else {
                self.control(control)
            }
        })
    }

    /// Where a control was last sent, even if that is not heard yet. `None`
    /// when there is no such control.
    #[must_use]
    pub fn control(&self, control: usize) -> Option<f64> {
        self.now.performance.sent(control)
    }

    /// The song with everything performed up to `until` in its Arrangement.
    ///
    /// # Errors
    /// The take does not fit the song.
    pub fn capture(&self, until: Quarters) -> Result<Song, SongError> {
        self.now.performance.capture(&self.song, until)
    }

    /// What someone who asks to keep this gets: all of it, or the last whole
    /// pass of the loop that differs from the song.
    ///
    /// # Errors
    /// The take does not fit the song.
    pub fn take(&self, until: Quarters) -> Result<Song, SongError> {
        self.now.performance.take(&self.song, until)
    }

    /// Each pass of the loop up to `until`, as its own version of the song.
    ///
    /// # Errors
    /// The takes do not fit the song.
    pub fn takes(&self, until: Quarters) -> Result<Vec<Take>, SongError> {
        self.now.performance.takes(&self.song, until)
    }
}
