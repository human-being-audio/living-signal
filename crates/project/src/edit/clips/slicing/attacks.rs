//! A pad must still begin with this hit after a tempo or sample rate
//! change. Convert elapsed beats once, before the pad can be launched.

use std::collections::HashMap;

use timing::{OutOfRange, Quarters, TempoMap};

use crate::{
    Clip, Cut, Exact, Id, Project, Reading, Sound,
    anchors::{self, Maps},
};

pub(super) struct Attacks<'a> {
    rate: u32,
    tempo: TempoMap,
    files: HashMap<Id, &'a Sound>,
    maps: Maps,
}

impl<'a> Attacks<'a> {
    pub(super) fn new(song: &'a Project, rate: u32) -> Result<Self, &'static str> {
        Ok(Self {
            rate,
            tempo: song.pulse(rate).map_err(|_| super::RANGE)?.tempo,
            files: song.sounds.iter().map(|file| (file.id, file)).collect(),
            maps: anchors::index(&song.maps),
        })
    }

    pub(super) fn trim(&self, clip: &mut Clip, first: Quarters) -> Result<(), OutOfRange> {
        let mut sounds = Vec::new();
        for mut cut in std::mem::take(&mut clip.sounds) {
            let file = self.files.get(&cut.reading.sound).ok_or(OutOfRange)?;
            if self.attack(&mut cut, first, file)? {
                sounds.push(cut);
            }
        }
        clip.sounds = sounds;
        Ok(())
    }

    fn attack(&self, cut: &mut Cut, first: Quarters, file: &Sound) -> Result<bool, OutOfRange> {
        if !self.interval(cut, first, file)? {
            return Ok(false);
        }
        let r = &mut cut.reading;
        if cut.offset != Quarters::ZERO || cut.crossfade.is_some() {
            r.fade_in = Exact::ZERO;
        }
        if r.fade_out == Exact::ZERO {
            r.fade_out = Exact::new(1, 750).ok_or(OutOfRange)?;
        }
        r.fade_offset = Quarters::ZERO;
        r.phase = None;
        cut.number = 0;
        cut.offset = Quarters::ZERO;
        cut.crossfade = None;
        r.prepare(file, self.rate, &self.maps).ok_or(OutOfRange)?;
        Ok(true)
    }

    fn interval(&self, cut: &mut Cut, first: Quarters, file: &Sound) -> Result<bool, OutOfRange> {
        let length = cut.length.ok_or(OutOfRange)?;
        let offset = cut.offset;
        let r = &mut cut.reading;
        if let Some(id) = r.map {
            let line = self.maps.get(&id).ok_or(OutOfRange)?;
            if !mapped(r, line, file, offset, length)? {
                return Ok(false);
            }
        } else {
            let at = first.plus(cut.at)?;
            let start = self.elapsed(at.minus(offset)?, at)?;
            let time = self.elapsed(at, at.plus(length)?)?;
            let old = r.limit;
            r.advance = r.advance.plus(start).ok_or(OutOfRange)?;
            let until = r.advance.plus(time).ok_or(OutOfRange)?;
            r.limit = Some(old.map_or(until, |end| end.min(until)));
            if r.window(file, self.rate).is_none_or(|w| w.first >= w.end) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn elapsed(&self, from: Quarters, to: Quarters) -> Result<Exact, OutOfRange> {
        let end = self.tempo.frame_at(to)?.get();
        let start = self.tempo.frame_at(from)?.get();
        let frames = end
            .checked_sub(start)
            .and_then(|n| n.try_into().ok())
            .ok_or(OutOfRange)?;
        Exact::of_frames(frames, self.rate, 1).ok_or(OutOfRange)
    }
}

fn mapped(
    r: &mut Reading,
    line: &timing::BeatMap,
    file: &Sound,
    x: Quarters,
    length: Quarters,
) -> Result<bool, OutOfRange> {
    let from = r.from.beat();
    let end = match r.to {
        Some(to) => to.beat(),
        None => line
            .beat_at(Exact::whole(file.frames).beat())
            .ok_or(OutOfRange)?,
    };
    let y = x.plus(length)?.min(end.minus(from)?);
    if x >= y {
        return Ok(false);
    }
    let (left, right) = if r.backwards {
        (end.minus(y)?, end.minus(x)?)
    } else {
        (from.plus(x)?, from.plus(y)?)
    };
    r.from = Exact::of_beat(left).ok_or(OutOfRange)?;
    r.to = Some(Exact::of_beat(right).ok_or(OutOfRange)?);
    Ok(true)
}

impl Project {
    /// Use the same cut as a pad, stopping before changing its fades.
    pub(in crate::edit) fn key_interval(
        &self,
        mut cut: Cut,
        at: Quarters,
        rate: u32,
    ) -> Result<crate::Sample, &'static str> {
        let attacks = Attacks::new(self, rate)?;
        attacks
            .sample(&mut cut, at)
            .ok_or("Choose a piece with at least one frame of sound")
    }
}

impl Attacks<'_> {
    fn sample(&self, cut: &mut Cut, at: Quarters) -> Option<crate::Sample> {
        let file = *self.files.get(&cut.reading.sound)?;
        if !self.interval(cut, at, file).ok()? {
            return None;
        }
        let r = &cut.reading;
        let (first, last) = if let Some(id) = r.map {
            let line = self.maps.get(&id)?;
            let frame = |beat: Exact| Exact::of_beat(line.frame_at(beat.beat())?);
            (frame(r.from)?, Some(frame(r.to?)?))
        } else {
            r.fixed_interval(file)?
        };
        let nearest = |v: Exact| u64::try_from(v.frame(1, 1)?).ok();
        let from = nearest(first)?;
        let end = nearest(last.unwrap_or_else(|| Exact::whole(file.frames)))?;
        (from < end && end <= file.frames).then_some(crate::Sample {
            sound: file.id,
            from,
            end,
            backwards: r.backwards,
            gain: r.gain,
            speed: if r.map.is_some() {
                model::Speed::NORMAL
            } else {
                r.speed
            },
        })
    }
}
