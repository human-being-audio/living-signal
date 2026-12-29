//! Units change once, when a reading starts or stops following.

use super::{AnchorDraft, AnchorPlan, Edit, HashMap, Id, MISSING, RANGE, Reading, Sound};
use crate::{Exact, anchors::Maps};

impl Reading {
    /// What a change of speed and an advance in seconds have already
    /// taken off the original, before its musical offset is counted.
    fn enter(&mut self, file: &Sound, line: &timing::BeatMap, id: Id) -> Option<()> {
        let (first, end) = self.fixed_interval(file)?;
        let beat = |place: Exact| Exact::of_beat(line.beat_at(place.beat())?);
        self.from = beat(first)?;
        self.to = match end {
            Some(place) => Some(beat(place)?),
            None => None,
        };
        self.advance = Exact::ZERO;
        self.limit = None;
        self.speed = model::Speed::NORMAL;
        self.map = Some(id);
        Some(())
    }

    fn leave(&mut self, line: &timing::BeatMap) -> Option<()> {
        let frame = |at: Exact| Exact::of_beat(line.frame_at(at.beat())?);
        self.from = frame(self.from)?;
        if let Some(end) = self.to {
            self.to = Some(frame(end)?);
        }
        self.map = None;
        self.phase = None;
        self.fade_offset = timing::Quarters::ZERO;
        Some(())
    }
}

impl AnchorDraft {
    /// Check every reading, not just the one in view. The old recording
    /// positions must be converted before the edited clock replaces them.
    ///
    /// # Errors
    /// An endpoint would leave a file or there is no change.
    pub fn edit(&self) -> Result<Edit, &'static str> {
        let mut map = self.map.clone();
        map.stretch = self.stretch()?;
        if let Some(new) = self.independent {
            map.id = new;
        }
        let id = map.id;
        let clocks = Maps::from([(id, map.clock().ok_or(RANGE)?)]);
        let files: HashMap<_, _> = self.before.files.iter().map(|f| (f.id, f)).collect();
        let mut clips = self.before.clips.clone();
        let readings = if self.independent.is_some() {
            &self.single
        } else {
            &self.shared
        };
        let linked = self.linked.iter().filter(|_| self.independent.is_none());
        for &side in readings.iter().chain(linked) {
            let old = side.read(&self.before.clips).ok_or(MISSING)?;
            let file = files.get(&old.sound).ok_or(MISSING)?;
            // A phase belongs to one attack in one direction. Linking
            // another microphone can move the leading edge of a hit.
            let lost = old
                .phase
                .is_some_and(|p| !clocks[&id].has_attack(p.frame, old.backwards));
            let current = if old.map == Some(id) && !lost {
                old
            } else {
                let r = side.write(&mut clips).ok_or(MISSING)?;
                if lost {
                    r.phase = None;
                }
                if old.map.is_none() {
                    r.enter(file, &self.initial, id).ok_or(RANGE)?;
                } else {
                    r.map = Some(id);
                }
                &*r
            };
            current.prepare(file, file.rate, &clocks).ok_or(RANGE)?;
        }
        let mut maps = self.before.maps.clone();
        if let Some(i) = self.before.maps.iter().position(|m| m.id == id) {
            if maps[i] == map && self.linked.is_empty() {
                return Err("No beat anchors to change");
            }
            maps[i] = map;
        } else {
            maps.push(map);
        }
        self.before.check_passes(&clips, &maps)?;
        let name = if self.independent.is_some() {
            "Make anchors independent"
        } else {
            "Beat anchors"
        };
        Ok(Edit::Anchors(Box::new(AnchorPlan {
            before: self.before.clone(),
            clips,
            maps,
            name,
        })))
    }

    /// Keep the current file interval and resume at original speed.
    /// Ignore uncommitted changes to the clock.
    ///
    /// # Errors
    /// The cut is already free or the interval cannot be recorded exactly.
    pub fn stop_following(&self) -> Result<Edit, &'static str> {
        let id = self
            .original
            .ok_or("This cut already plays at its own speed")?;
        let mut clips = self.before.clips.clone();
        for &side in &self.single {
            if !side.outgoing {
                let cut = &mut clips[side.clip].sounds[side.cut];
                cut.offset = cut.age_offset().ok_or(RANGE)?;
            }
            let reading = side.write(&mut clips).ok_or(MISSING)?;
            reading.leave(&self.initial).ok_or(RANGE)?;
            reading
                .resolve(self.file(), self.file().rate)
                .ok_or(RANGE)?;
        }
        let mut maps = self.before.maps.clone();
        if !self.kept && !self.can_separate() {
            let index = maps.iter().position(|m| m.id == id).ok_or(MISSING)?;
            maps.remove(index);
        }
        Ok(Edit::Anchors(Box::new(AnchorPlan {
            before: self.before.clone(),
            clips,
            maps,
            name: "Stop following the beat",
        })))
    }
}
