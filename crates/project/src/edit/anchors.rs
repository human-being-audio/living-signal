//! A draft keeps the original line as well as the edited one. Convert
//! frames to beats on the original, even if the first edit moves a hit.

mod passes;
mod pitch;
mod readings;

use std::collections::{HashMap, HashSet};

use timing::Quarters;

use crate::{Anchor, BeatMap, Clip, Edit, Id, List, Project, Reading, Sound};

const MISSING: &str = "Choose a cut with a sound";
const RANGE: &str = "Keep each cut within its recording";
const ORDER: &str = "Each beat and frame must come after the previous one";
const CLOCK: &str = "Choose recordings of the same length and sample rate from one clock";

/// A position in a snapshot, never used to address another version of a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Side {
    clip: usize,
    cut: usize,
    outgoing: bool,
}

impl Side {
    fn read(self, clips: &List<Clip>) -> Option<&Reading> {
        let cut = clips.get(self.clip)?.sounds.get(self.cut)?;
        if self.outgoing {
            Some(&cut.crossfade.as_ref()?.reading)
        } else {
            Some(&cut.reading)
        }
    }

    fn write(self, clips: &mut List<Clip>) -> Option<&mut Reading> {
        let cut = clips.get_mut(self.clip)?.sounds.get_mut(self.cut)?;
        if self.outgoing {
            Some(&mut cut.crossfade.as_mut()?.reading)
        } else {
            Some(&mut cut.reading)
        }
    }

    // A join keeps its own copy of the preceding sound. Move that copy
    // with the cut it continues, unless it came from somewhere else.
    fn neighbour(self, clips: &List<Clip>) -> Result<Option<Self>, &'static str> {
        let clip = &clips[self.clip];
        if !clip.sounds.iter().any(|s| s.crossfade.is_some()) {
            return Ok(None);
        }
        // Playback pieces are in reverse time order. File order and
        // equal origins cannot distinguish a later return to the sound.
        let pieces = super::ranges::pieces(clip).map_err(|_| RANGE)?;
        for pair in pieces.windows(2) {
            let (right, _) = pair[0];
            let (left, end) = pair[1];
            let (here, other) = if self.outgoing {
                (right, left)
            } else {
                (left, right)
            };
            if self.cut != here {
                continue;
            }
            let a = &clip.sounds[left];
            let b = &clip.sounds[right];
            let Some(join) = &b.crossfade else {
                return Ok(None);
            };
            let (Some(one), Some(two)) = (a.age_offset(), b.age_offset()) else {
                return Ok(None);
            };
            let start = b.at.minus(two).and_then(|t| t.minus(join.before));
            if end == b.at
                && start.is_ok_and(|t| a.at.minus(one) == Ok(t))
                && a.reading.same_audio(&join.reading)
            {
                return Ok(Some(Self {
                    cut: other,
                    outgoing: !self.outgoing,
                    ..self
                }));
            }
        }
        Ok(None)
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    comps: List<crate::Comp>,
    clips: List<Clip>,
    files: List<Sound>,
    maps: List<BeatMap>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnchorPlan {
    pub(super) name: &'static str,
    before: Snapshot,
    clips: List<Clip>,
    maps: List<BeatMap>,
}

impl AnchorPlan {
    pub(super) fn apply(&self, project: &mut Project) {
        if project.clips.are_still(&self.before.clips)
            && project.comps == self.before.comps
            && project.maps == self.before.maps
            && project.sounds == self.before.files
        {
            project.maps.clone_from(&self.maps);
            project.clips.clone_from(&self.clips);
        }
    }
}

/// A private copy for the editor. Cancel by dropping it.
#[derive(Debug)]
pub struct AnchorDraft {
    before: Snapshot,
    file: usize,
    original: Option<Id>,
    kept: bool,
    initial: timing::BeatMap,
    map: BeatMap,
    shared: Vec<Side>,
    single: Vec<Side>,
    linked: Vec<Side>,
    pitch: pitch::Pitch,
    independent: Option<Id>,
}

fn sides(clips: &List<Clip>) -> impl Iterator<Item = Side> + '_ {
    clips.iter().enumerate().flat_map(|(clip, c)| {
        c.sounds.iter().enumerate().flat_map(move |(cut, sound)| {
            let first = Side {
                clip,
                cut,
                outgoing: false,
            };
            std::iter::once(first).chain(sound.crossfade.iter().map(move |_| Side {
                outgoing: true,
                ..first
            }))
        })
    })
}

impl Project {
    /// Edit the incoming sound of a cut.
    ///
    /// # Errors
    /// The cut, its clock or its original recording cannot be resolved.
    pub fn beat_anchors(&self, clip: usize, cut: usize) -> Result<AnchorDraft, &'static str> {
        self.anchors_for(clip, cut, false)
    }

    /// A crossfade can survive a crop without its earlier cut.
    ///
    /// # Errors
    /// The side, its clock or its original recording cannot be resolved.
    pub fn anchors_for(
        &self,
        clip: usize,
        cut: usize,
        outgoing: bool,
    ) -> Result<AnchorDraft, &'static str> {
        let target = Side {
            clip,
            cut,
            outgoing,
        };
        let reading = target.read(&self.clips).ok_or(MISSING)?;
        let file = self
            .sounds
            .iter()
            .position(|f| f.id == reading.sound)
            .ok_or(MISSING)?;
        let (shared, single) = self.shared_sides(target, reading)?;
        let map = if let Some(id) = reading.map {
            self.beat_map(id).ok_or(MISSING)?.clone()
        } else {
            let frames = self.common_frames(clip, self.sounds[file].frames, &shared)?;
            let mut map = self.first_map(clip, &self.sounds[file], frames)?;
            self.pin_passes(target, &mut map)?;
            map
        };
        if map
            .points
            .last()
            .is_none_or(|point| point.frame > self.sounds[file].frames)
        {
            return Err(RANGE);
        }
        let initial = map.clock().ok_or(RANGE)?;
        Ok(AnchorDraft {
            before: Snapshot {
                comps: self.comps.clone(),
                clips: self.clips.clone(),
                files: self.sounds.clone(),
                maps: self.maps.clone(),
            },
            file,
            original: reading.map,
            kept: reading.map.is_some() && self.beside.kept_map_use(reading.map),
            pitch: pitch::Pitch::new(&map),
            initial,
            map,
            shared,
            single,
            independent: None,
            linked: Vec::new(),
        })
    }

    fn first_map(&self, clip: usize, sound: &Sound, frames: u64) -> Result<BeatMap, &'static str> {
        let source = &self.clips[clip];
        let whole = source.sounds.len() == 1
            && source.sounds.first().is_some_and(|cut| {
                cut.at == Quarters::ZERO
                    && cut.offset == Quarters::ZERO
                    && cut.length.is_none()
                    && cut.reading.sound == sound.id
                    && cut.reading.from == crate::Exact::ZERO
                    && cut
                        .reading
                        .to
                        .is_none_or(|to| to == crate::Exact::whole(frames))
            });
        let last = if whole {
            source.length
        } else {
            let (n, d) = self.speed.ratio();
            let top = n.checked_mul(frames.into()).ok_or(RANGE)?;
            let bottom = d.checked_mul(60 * i128::from(sound.rate)).ok_or(RANGE)?;
            Quarters::from_ratio(top, bottom).ok_or(RANGE)?
        };
        // A suggestion only. Never round a beat the player entered.
        let last = if last.ratio().1 > 65_536 {
            let (n, d) = last.ratio();
            let nearest = n
                .checked_mul(65_536)
                .and_then(|n| n.checked_add(d / 2))
                .ok_or(RANGE)?
                / d;
            Quarters::from_ratio(nearest.max(1), 65_536).ok_or(RANGE)?
        } else {
            last
        };
        Ok(BeatMap {
            rate: sound.rate,
            points: vec![Anchor::new(Quarters::ZERO, 0), Anchor::new(last, frames)],
            ..BeatMap::default()
        })
    }

    /// Clips that have a clock in common with another source.
    #[must_use]
    pub fn clips_sharing_maps(&self) -> HashSet<usize> {
        let mut first = HashMap::new();
        let mut linked = HashSet::new();
        for (i, clip) in self.clips.iter().enumerate() {
            for id in clip
                .sounds
                .iter()
                .flat_map(crate::Cut::readings)
                .filter_map(|r| r.map)
            {
                if let Some(other) = first.insert(id, i)
                    && other != i
                {
                    linked.extend([other, i]);
                }
            }
        }
        linked
    }
}

impl AnchorDraft {
    /// The original, even when the editor is set to play backwards.
    #[must_use]
    pub fn file(&self) -> &Sound {
        &self.before.files[self.file]
    }

    #[must_use]
    pub fn points(&self) -> &[Anchor] {
        &self.map.points
    }

    #[must_use]
    pub const fn follows(&self) -> bool {
        self.original.is_some()
    }

    /// Has the player edited the suggested or saved clock?
    #[must_use]
    pub fn edited(&self) -> bool {
        self.independent.is_some()
            || !self.linked.is_empty()
            || self.tuning() != self.initial.pitch().map(|(cents, _)| cents)
            || self.map.points.len() != self.initial.points().len()
            || self
                .map
                .points
                .iter()
                .zip(self.initial.points())
                .any(|(a, b)| a.beat != b.beat || a.frame != b.frame)
    }

    /// The originals required for the new clocks in this draft.
    #[must_use]
    pub fn originals(&self) -> std::collections::BTreeSet<Id> {
        self.group()
    }

    /// Count both sides of a join, including one kept after cropping.
    #[must_use]
    pub fn readings(&self) -> usize {
        if self.independent.is_some() {
            self.single.len()
        } else {
            self.shared.len() + self.linked.len()
        }
    }

    #[must_use]
    pub fn can_separate(&self) -> bool {
        self.shared.len() > self.single.len()
    }

    pub fn make_independent(&mut self, independent: bool) {
        self.independent = (independent && self.can_separate()).then(Id::new);
    }

    /// Include extra recordings explicitly identified as sharing a clock.
    /// Never silently replace another beat map.
    ///
    /// # Errors
    /// A selected file has different units, length, start or an existing different clock.
    pub fn link(&mut self, clips: &[usize]) -> Result<(), &'static str> {
        let chosen: HashSet<_> = clips.iter().copied().collect();
        let files: HashMap<_, _> = self.before.files.iter().map(|f| (f.id, f)).collect();
        let shared: HashSet<_> = self.shared.iter().copied().collect();
        let mut linked = Vec::new();
        for side in sides(&self.before.clips)
            .filter(|side| chosen.contains(&side.clip) && !shared.contains(side))
        {
            let r = side.read(&self.before.clips).ok_or(MISSING)?;
            let file = files.get(&r.sound).ok_or(MISSING)?;
            if r.map.is_some() || (file.rate, file.frames) != (self.file().rate, self.file().frames)
            {
                return Err(CLOCK);
            }
            linked.push(side);
        }
        if !linked.is_empty() {
            // A tape has a lead-in. Two equal lengths can still begin
            // on different frames. Never compare unrelated Captures.
            let mut starts = HashMap::new();
            for side in self.shared.iter().chain(&linked) {
                let id = side.read(&self.before.clips).ok_or(MISSING)?.sound;
                if let Some((capture, start)) = files.get(&id).ok_or(MISSING)?.recorded
                    && let Some(other) = starts.insert(capture, start)
                    && other != start
                {
                    return Err("These recordings started on different frames");
                }
            }
        }
        self.linked = linked;
        Ok(())
    }

    fn check(
        &self,
        at: usize,
        beat: Quarters,
        frame: u64,
        skip: usize,
    ) -> Result<(), &'static str> {
        let points = self.points();
        if at > points.len().saturating_sub(skip)
            || frame > self.file().frames
            || !(Quarters::ZERO..=timing::BeatMap::LAST_BEAT).contains(&beat)
            || beat.ratio().1 > 65_536
        {
            return Err("Choose a frame in the recording and a beat with at most 65,536 parts");
        }
        if at
            .checked_sub(1)
            .and_then(|i| points.get(i))
            .is_some_and(|p| p.beat >= beat || p.frame >= frame)
            || points
                .get(at + skip)
                .is_some_and(|p| p.beat <= beat || p.frame <= frame)
        {
            return Err(ORDER);
        }
        Ok(())
    }

    /// Move one anchor without changing its extra fields.
    ///
    /// # Errors
    /// Neither coordinate may pass a neighbour.
    pub fn set(&mut self, at: usize, beat: Quarters, frame: u64) -> Result<(), &'static str> {
        self.check(at, beat, frame, 1)?;
        let point = self.map.points.get_mut(at).ok_or(MISSING)?;
        point.beat = beat;
        point.frame = frame;
        Ok(())
    }

    /// Add an anchor, returning its place in recording order.
    ///
    /// # Errors
    /// Both coordinates must fit and the clock must have room.
    pub fn insert(&mut self, beat: Quarters, frame: u64) -> Result<usize, &'static str> {
        if self.points().len() >= timing::BeatMap::MOST {
            return Err("This recording has 65,536 anchors");
        }
        let at = self.points().partition_point(|a| a.beat < beat);
        self.check(at, beat, frame, 0)?;
        self.map.points.insert(at, Anchor::new(beat, frame));
        Ok(at)
    }

    /// # Errors
    /// At least two points must remain.
    pub fn remove(&mut self, at: usize) -> Result<(), &'static str> {
        if at >= self.points().len() {
            return Err(MISSING);
        }
        if self.points().len() <= 2 {
            return Err("Keep at least two anchors");
        }
        self.map.points.remove(at);
        Ok(())
    }
}
