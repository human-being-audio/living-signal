//! Edit any number of linked clips in one step. Resolve boundaries once
//! at the first selected occurrence of each source.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use model::SoundWindow;
use std::sync::Arc;
use timing::{OutOfRange, Quarters, TempoMap};

use crate::{Clip, Cut, Edit, Exact, List, Placement, Project, Reading, Sound, TempoPoint, Track};

const RANGE: &str = "This part of the sound is outside the song";
const EMPTY: &str = "Choose a clip with a sound";
const STALE: &str = "Select the clips again";
const FADE: &str = "Keep fades within the sound, with at least two frames and no overlap";
type Placed = (usize, Placement);

/// Fade lengths are in frames at the rate of the current edit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SoundChange {
    Reverse,
    FadeIn(u64),
    FadeOut(u64),
    ClearFades,
    /// Set several values atomically. Unspecified values keep their old setting.
    Set(SoundSettings),
}

/// Only the controls that changed. Times are frames at the playback rate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SoundSettings {
    pub gain: Option<model::ClipGain>,
    pub speed: Option<model::Speed>,
    pub reverse: Option<bool>,
    pub fade_in: Option<u64>,
    pub fade_out: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SoundPlan {
    name: &'static str,
    before: Before,
    after: List<Clip>,
}

#[derive(Clone, Debug, PartialEq)]
struct Before {
    clips: List<Clip>,
    files: List<Sound>,
    maps: List<crate::BeatMap>,
    tracks: List<Track>,
    selected: Vec<Placed>,
    speed: Quarters,
    tempos: Vec<TempoPoint>,
}
impl SoundPlan {
    pub(super) const fn name(&self) -> &'static str {
        self.name
    }
}

impl SoundChange {
    const fn name(self) -> &'static str {
        match self {
            SoundChange::Reverse => "Reverse sound",
            SoundChange::FadeIn(_) => "Fade in",
            SoundChange::FadeOut(_) => "Fade out",
            SoundChange::ClearFades => "Remove fades",
            SoundChange::Set(_) => "Edit sound",
        }
    }
}

impl Project {
    /// Change every selected source once, in the time of its first
    /// selected placement. Ignore clips that have only notes.
    ///
    /// # Errors
    /// No sound is selected or the whole change cannot be made.
    pub fn edit_sounds(
        &self,
        selected: &[Placed],
        rate: u32,
        change: SoundChange,
    ) -> Result<Edit, &'static str> {
        self.selected_sounds(selected, rate)?.edit(None, change)
    }

    /// Prepare the distinct sounds in an Arrangement selection for preview.
    ///
    /// # Errors
    /// Nothing can play or the selection changed.
    pub fn selected_sounds(
        &self,
        selected: &[Placed],
        rate: u32,
    ) -> Result<SoundSelection, &'static str> {
        if !self.still_selected(selected) {
            return Err(STALE);
        }
        let mut first = BTreeMap::new();
        for &(_, p) in selected {
            let earlier = |other: &mut Placement| {
                if p.at < other.at {
                    *other = p;
                }
            };
            first
                .entry(p.clip as usize)
                .and_modify(earlier)
                .or_insert(p);
        }
        let places = first.into_iter().map(|(i, p)| {
            let start = p.at.minus(p.offset).map_err(|_| RANGE)?;
            Ok((i, start))
        });
        self.resolve_sounds(places, selected, rate)
    }

    /// Edit one piece of a clip or all of them in clip time.
    ///
    /// # Errors
    /// No sound is selected or the whole change cannot be made.
    pub fn edit_sound(
        &self,
        clip: usize,
        cut: Option<usize>,
        rate: u32,
        change: SoundChange,
    ) -> Result<Edit, &'static str> {
        let selection = self.clip_sounds(clip, rate)?;
        let one = cut
            .map(|i| {
                selection
                    .pieces
                    .iter()
                    .position(|p| p.cut == i)
                    .ok_or(EMPTY)
            })
            .transpose()?;
        selection.edit(one, change)
    }

    /// Prepare the sounds of a clip, in clip time, for a settings preview.
    ///
    /// # Errors
    /// The clip has no playable interval.
    pub fn clip_sounds(&self, clip: usize, rate: u32) -> Result<SoundSelection, &'static str> {
        self.resolve_sounds(std::iter::once(Ok((clip, Quarters::ZERO))), &[], rate)
    }

    fn resolve_sounds(
        &self,
        places: impl Iterator<Item = Result<(usize, Quarters), &'static str>>,
        selected: &[Placed],
        rate: u32,
    ) -> Result<SoundSelection, &'static str> {
        let tempo = self.pulse(rate).map_err(|_| RANGE)?.tempo;
        let files: HashMap<_, _> = self
            .sounds
            .iter()
            .enumerate()
            .map(|(i, f)| (f.id, i))
            .collect();
        let maps = crate::anchors::index(&self.maps);
        let mut selected_pieces = Vec::new();
        for place in places {
            let (index, start) = place?;
            let clip = self.clips.get(index).ok_or(STALE)?;
            if clip.sounds.iter().any(|cut| cut.crossfade.is_some()) {
                return Err("Remove the crossfade before editing these sounds");
            }
            for (i, end) in pieces(clip).map_err(|_| RANGE)?.into_iter().rev() {
                let cut = &clip.sounds[i];
                let &file = files.get(&cut.reading.sound).ok_or(STALE)?;
                let sound = &self.sounds[file];
                let Some(source) = bounded(cut, sound, start, end, &tempo).map_err(|_| RANGE)?
                else {
                    continue;
                };
                let offset = cut.age_offset().ok_or(RANGE)?;
                let base = start
                    .plus(cut.at)
                    .and_then(|t| t.minus(offset))
                    .map_err(|_| RANGE)?;
                let (window, follow) = view(&source, sound, base, &tempo, &maps)?;
                selected_pieces.push(SoundPiece {
                    clip: index,
                    cut: i,
                    sound: cut.reading.sound,
                    window,
                    follow,
                    base,
                    file,
                    source,
                });
            }
        }
        if selected_pieces.is_empty() {
            return Err(EMPTY);
        }
        let before = self.before_sounds(selected);
        Ok(SoundSelection {
            before,
            rate,
            pieces: selected_pieces,
        })
    }

    fn before_sounds(&self, selected: &[Placed]) -> Before {
        Before {
            clips: self.clips.clone(),
            files: self.sounds.clone(),
            maps: self.maps.clone(),
            tracks: self.tracks.clone(),
            selected: selected.to_vec(),
            speed: self.speed,
            tempos: self.tempos.clone(),
        }
    }

    /// Remove every crossfade in the selected source clips. This also
    /// works after Crop leaves only the incoming cut.
    ///
    /// # Errors
    /// The selection changed or none of the clips has a crossfade.
    pub fn remove_crossfades(&self, selected: &[Placed]) -> Result<Edit, &'static str> {
        if !self.still_selected(selected) {
            return Err(STALE);
        }
        let indices: BTreeSet<_> = selected.iter().map(|(_, p)| p.clip as usize).collect();
        self.remove_pairs(indices, selected)
    }

    /// Remove the crossfades of a single source, including its Launcher uses.
    ///
    /// # Errors
    /// The clip is gone or it has no crossfade.
    pub fn remove_clip_crossfades(&self, clip: usize) -> Result<Edit, &'static str> {
        self.remove_pairs([clip], &[])
    }

    fn remove_pairs(
        &self,
        clips: impl IntoIterator<Item = usize>,
        selected: &[Placed],
    ) -> Result<Edit, &'static str> {
        let mut after = self.clips.clone();
        let mut count = 0;
        for index in clips {
            let source = self.clips.get(index).ok_or(STALE)?;
            if !source.sounds.iter().any(|cut| cut.crossfade.is_some()) {
                continue;
            }
            for cut in &mut after[index].sounds {
                if cut.crossfade.take().is_some() {
                    cut.reading.fade_in = Exact::ZERO;
                    count += 1;
                }
            }
        }
        let name = match count {
            0 => return Err("There are no crossfades to remove"),
            1 => "Remove crossfade",
            _ => "Remove crossfades",
        };
        Ok(Edit::Windows(Box::new(SoundPlan {
            name,
            before: self.before_sounds(selected),
            after,
        })))
    }

    pub(super) fn apply_sounds(&mut self, plan: &SoundPlan) {
        if self.still_hears(&plan.before) {
            self.clips.clone_from(&plan.after);
        }
    }

    fn still_hears(&self, before: &Before) -> bool {
        self.clips.are_still(&before.clips)
            && self.sounds == before.files
            && self.maps == before.maps
            && self.tracks == before.tracks
            && self.speed == before.speed
            && self.tempos == before.tempos
            && self.still_selected(&before.selected)
    }
}

mod keys;

/// One piece in a sound selection. Its indices refer to that snapshot.
#[derive(Debug)]
pub struct SoundPiece {
    pub clip: usize,
    pub cut: usize,
    pub sound: crate::Id,
    pub window: SoundWindow,
    /// A mapped window counts playback ages. Resolve its place in
    /// the file with this clock, at this envelope origin.
    pub follow: Option<Arc<model::Follow>>,
    pub base: Quarters,
    file: usize,
    /// Its reading with both ends, without the fields that we don't recognize.
    source: Reading,
}

/// Resolve the musical time of each source only once when opening the editor.
#[derive(Debug)]
pub struct SoundSelection {
    before: Before,
    rate: u32,
    pieces: Vec<SoundPiece>,
}

impl SoundSelection {
    /// Pieces in source order and then time order, including their initial settings.
    #[must_use]
    pub fn pieces(&self) -> &[SoundPiece] {
        &self.pieces
    }

    /// The actual playback interval at the current rate. No edit is made.
    ///
    /// # Errors
    /// The index changed or the fades would no longer fit.
    pub fn preview(
        &self,
        index: usize,
        settings: SoundSettings,
    ) -> Result<SoundWindow, &'static str> {
        let p = self.pieces.get(index).ok_or(STALE)?;
        self.changed(p, SoundChange::Set(settings)).map(|(_, w)| w)
    }

    /// Use the same rate, source and admission checks for the draft
    /// and every cut in a group. Build the filter on the preparation side.
    fn changed(
        &self,
        p: &SoundPiece,
        change: SoundChange,
    ) -> Result<(Reading, SoundWindow), &'static str> {
        let mut changed = p.source.clone();
        changed.change(change, self.rate)?;
        if p.follow.is_some() && changed.speed != model::Speed::NORMAL {
            return Err("Stop following the beat before setting a fixed speed");
        }
        let file = &self.before.files[p.file];
        if p.source.limit.is_some()
            && (changed.backwards != p.source.backwards || changed.speed != p.source.speed)
        {
            (changed.from, changed.to) = p.source.fixed_interval(file).ok_or(RANGE)?;
            changed.advance = Exact::ZERO;
            changed.limit = None;
        }
        if changed.speed != model::Speed::NORMAL && changed.speed != p.source.speed {
            sound::varispeed::Plan::new(file.rate, self.rate, changed.speed.ratio())
                .map_err(|_| "This sound cannot play at that speed and sample rate")?;
        }
        let window = if let Some(clock) = &p.follow {
            let time = |t: Exact| t.frame(self.rate, 1).unwrap_or(i64::MAX);
            SoundWindow {
                gain: changed.gain,
                reverse: changed.backwards,
                map_rate: Some(clock.map.rate()),
                fade_in: time(changed.fade_in),
                fade_out: time(changed.fade_out),
                ..p.window
            }
            .timed(p.window.end)
        } else {
            changed.window(file, self.rate).ok_or(RANGE)?
        };
        let shape = |reading: &Reading| (reading.speed, reading.fade_in, reading.fade_out);
        if shape(&changed) != shape(&p.source) && !changed.has_whole_fades(window, self.rate) {
            return Err(FADE);
        }
        Ok((changed, window))
    }

    /// Apply settings to one piece by its position in the selection or to all of them.
    ///
    /// # Errors
    /// Nothing changes or the controls would give an invalid region.
    pub fn edit(&self, one: Option<usize>, change: SoundChange) -> Result<Edit, &'static str> {
        let mut after = self.before.clips.clone();
        for (index, p) in self.pieces.iter().enumerate() {
            if one.is_some_and(|i| i != index) {
                continue;
            }
            let (mut changed, _) = self.changed(p, change)?;
            let cut = &mut after[p.clip].sounds[p.cut];
            // Keep a saved interval intact, or an open cut open,
            // if the musician changed only its level.
            cut.reading.gain = changed.gain;
            changed.gain = p.source.gain;
            if changed == p.source {
                continue;
            }
            if cut.reading.is_open() {
                // Where it begins says from now on what is missing.
                cut.offset = Quarters::ZERO;
            }
            if changed.is_as_recorded() && p.source.limit.is_none() {
                changed.to = None;
            }
            cut.reading = Reading {
                gain: cut.reading.gain,
                unknown: std::mem::take(&mut cut.reading.unknown),
                ..changed
            };
        }
        if after == self.before.clips {
            return Err("No sound edits to apply");
        }
        Ok(Edit::Windows(Box::new(SoundPlan {
            name: change.name(),
            before: self.before.clone(),
            after,
        })))
    }
}

/// Resolve an unrolled clip at the first selected occurrence.
pub(super) fn view(
    reading: &Reading,
    sound: &Sound,
    base: Quarters,
    tempo: &TempoMap,
    maps: &crate::anchors::Maps,
) -> Result<(SoundWindow, Option<Arc<model::Follow>>), &'static str> {
    let rate = tempo.sample_rate();
    if reading.map.is_none() {
        return Ok((reading.window(sound, rate).ok_or(RANGE)?, None));
    }
    let (_, window, follow) = reading.prepare(sound, rate, maps).ok_or(RANGE)?;
    let clock = follow.as_ref().ok_or(RANGE)?;
    let interval = clock
        .playing(tempo, base, reading.backwards)
        .map_err(|_| RANGE)?;
    Ok((window.ok_or(RANGE)?.timed(interval.length), follow))
}

/// Keep file order intact. Where two start together the last one wins.
pub(super) fn pieces(clip: &Clip) -> Result<Vec<(usize, Quarters)>, OutOfRange> {
    let cuts = &clip.sounds;
    let mut order: Vec<_> = (0..cuts.len()).collect();
    order.sort_by_key(|&i| cuts[i].at);
    let mut next = clip.length;
    let mut pieces = Vec::new();
    for i in order.into_iter().rev() {
        let cut = &cuts[i];
        let end = if let Some(length) = cut.length {
            next.min(cut.at.plus(length)?)
        } else {
            next
        };
        if end > cut.at {
            pieces.push((i, end));
        }
        next = next.min(cut.at);
    }
    Ok(pieces)
}

/// The reading of a cut with both ends where they are heard at this place. An open one can
/// start late, and end at the gate. `None` if none of the file is left there.
///
/// Absolute frame differences include fractional starts and tempo changes.
pub(super) fn bounded(
    cut: &Cut,
    file: &Sound,
    origin: Quarters,
    end: Quarters,
    tempo: &TempoMap,
) -> Result<Option<Reading>, OutOfRange> {
    // Extra fields stay in the original clip until Apply.
    let mut reading = Reading {
        unknown: crate::document::Unknown::new(),
        ..cut.reading.clone()
    };
    if !reading.is_open() {
        return Ok(Some(reading));
    }
    let rate = tempo.sample_rate();
    let at = origin.plus(cut.at)?;
    let first = tempo.frame_at(at)?.get();
    let began = tempo.frame_at(at.minus(cut.offset)?)?.get();
    let end = tempo.frame_at(origin.plus(end)?)?.get();
    let skip = first.checked_sub(began).ok_or(OutOfRange)?;
    let gate = end.checked_sub(first).ok_or(OutOfRange)?;
    let last = file.end_at(rate).ok_or(OutOfRange)?;
    let start = reading.from.frame(rate, file.rate).ok_or(OutOfRange)?;
    let left = last
        .checked_sub(start)
        .and_then(|left| left.checked_sub(skip))
        .ok_or(OutOfRange)?;
    let further = |from: Exact, frames: i64| {
        let frames = u64::try_from(frames).map_err(|_| OutOfRange)?;
        let frames = Exact::of_frames(frames, rate, file.rate);
        frames
            .and_then(|frames| from.plus(frames))
            .ok_or(OutOfRange)
    };
    reading.from = further(reading.from, skip)?;
    if left <= 0 || gate <= 0 || reading.from >= Exact::whole(file.frames) {
        return Ok(None);
    }
    if gate < left {
        reading.to = Some(further(reading.from, gate)?);
    }
    Ok(Some(reading))
}

impl Reading {
    fn change(&mut self, change: SoundChange, rate: u32) -> Result<(), &'static str> {
        let time = |frames: u64| match frames {
            1 => Err(FADE),
            _ => Exact::of_frames(frames, rate, 1).ok_or(FADE),
        };
        let backwards = self.backwards;
        match change {
            SoundChange::Set(settings) => {
                self.gain = settings.gain.unwrap_or(self.gain);
                self.speed = settings.speed.unwrap_or(self.speed);
                self.backwards = settings.reverse.unwrap_or(self.backwards);
                if let Some(frames) = settings.fade_in {
                    self.fade_in = time(frames)?;
                }
                if let Some(frames) = settings.fade_out {
                    self.fade_out = time(frames)?;
                }
            }
            SoundChange::Reverse => self.backwards = !self.backwards,
            SoundChange::FadeIn(frames) => self.fade_in = time(frames)?,
            SoundChange::FadeOut(frames) => self.fade_out = time(frames)?,
            SoundChange::ClearFades => (self.fade_in, self.fade_out) = (Exact::ZERO, Exact::ZERO),
        }
        if backwards != self.backwards {
            self.phase = None;
        }
        Ok(())
    }

    /// Whether both fades are as long in its window as they say.
    fn has_whole_fades(&self, window: SoundWindow, rate: u32) -> bool {
        self.fade_in.frame(rate, 1) == Some(window.fade_in)
            && self.fade_out.frame(rate, 1) == Some(window.fade_out)
    }
}
