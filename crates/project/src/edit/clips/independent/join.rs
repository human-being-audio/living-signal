//! Keep both placement ids. The new source plays one phrase with a
//! shared boundary. No change to the original files or their other uses.

use super::{super::transfer::Destination, Copies, Independent, STALE};
use crate::{
    Clip, Crossfade, Cut, Edit, Exact, Id, List, Placement, Project, Reading, Row, Sound,
    TempoPoint, edit::ranges,
};
use std::sync::Arc;
use timing::{Quarters, TempoMap};

const FULL: &str = "These clips contain too much data to crossfade";
const TWO: &str = "Select two adjacent clips on one track";
const AUDIO: &str = "Both sounds must reach the join";
const SHORT: &str = "Leave at least two frames on each side of the crossfade";
const OVERLAP: &str = "The crossfade would overlap another fade";
const LENGTH: &str = "Keep the crossfade within the available sound";
const RANGE: &str = "Try a shorter selection";

type Placed = (usize, Placement);

/// The decision to reuse a private clip depends on the Launcher.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Context {
    scenes: List<Row>,
    files: List<Sound>,
    speed: Quarters,
    tempos: Vec<TempoPoint>,
}

impl Context {
    pub(super) fn current(&self, song: &Project) -> bool {
        song.scenes == self.scenes
            && song.sounds == self.files
            && song.speed == self.speed
            && song.tempos == self.tempos
    }
}

/// A prepared join at the sample rate used by the editor.
#[derive(Clone, Debug)]
pub struct CrossfadePlan {
    plan: Independent,
    clip: usize,
    cut: usize,
    pair: Pair,
    rate: u32,
}

#[derive(Clone, Debug)]
struct Pair {
    limit: u64,
    length: Option<u64>,
    edges: [Edge; 2],
}

#[derive(Clone, Debug)]
struct Edge {
    id: Id,
    gain: model::ClipGain,
    at: i64,
    reverse: bool,
    original: Option<model::OriginalFrames>,
    follow: Option<(Arc<model::Follow>, Quarters)>,
}

impl Edge {
    fn of(
        id: Id,
        w: model::SoundWindow,
        skip: i64,
        follow: Option<Arc<model::Follow>>,
        base: Quarters,
    ) -> Self {
        let at = if w.reverse && w.original.is_none() && follow.is_none() {
            w.end - skip
        } else {
            w.first + skip
        };
        Self {
            id,
            gain: w.gain,
            at,
            reverse: w.reverse,
            original: w.original,
            follow: follow.map(|f| (f, base)),
        }
    }

    fn piece(&self, n: i64, fade_in: i64, fade_out: i64) -> (Id, model::SoundWindow) {
        // A changed speed counts output frames in listening order.
        let (first, end) = if self.reverse && self.original.is_none() && self.follow.is_none() {
            (self.at - n, self.at)
        } else {
            (self.at, self.at + n)
        };
        (
            self.id,
            model::SoundWindow {
                map_rate: None,
                gain: self.gain,
                first,
                end,
                reverse: self.reverse,
                original: self.original,
                fade_in,
                fade_out,
            },
        )
    }
}

impl CrossfadePlan {
    /// Number of frames before a file edge, another fade or the next sound.
    #[must_use]
    pub const fn limit(&self) -> u64 {
        self.pair.limit
    }

    /// The existing length in frames, if present.
    #[must_use]
    pub const fn length(&self) -> Option<u64> {
        self.pair.length
    }

    /// The outgoing and incoming file intervals of the draft. Each
    /// window covers exactly the shared frames, in listening order.
    #[must_use]
    pub fn preview(&self, frames: u64) -> Option<[(Id, model::SoundWindow); 2]> {
        if !(2..=self.limit()).contains(&frames) {
            return None;
        }
        let n = i64::try_from(frames).ok()?;
        let [a, b] = &self.pair.edges;
        Some([a.piece(n, 0, n), b.piece(n, n, 0)])
    }

    /// The clock and original musical origin of a mapped preview side.
    #[must_use]
    pub fn following(&self, outgoing: bool) -> Option<(&model::Follow, Quarters)> {
        let (clock, base) = self.pair.edges[usize::from(!outgoing)].follow.as_ref()?;
        Some((clock, *base))
    }

    /// Zero removes the crossfade. Keep the file edges and direction.
    ///
    /// # Errors
    /// Nothing would change or the two readings would not fit.
    pub fn edit(&self, frames: u64) -> Result<Edit, &'static str> {
        if frames == self.length().unwrap_or(0) {
            return Err("The crossfade already has this length");
        }
        if frames == 1 || frames > self.limit() {
            return Err(LENGTH);
        }
        let mut plan = self.plan.clone();
        let incoming = &mut plan.clips[self.clip].sounds[self.cut];
        incoming.reading.fade_in = Exact::of_frames(frames, self.rate, 1).ok_or(LENGTH)?;
        if frames == 0 {
            incoming.crossfade = None;
            plan.name = "Remove crossfade";
        }
        Ok(Edit::Independent(plan))
    }
}

impl Project {
    /// Select the two clips at a cut. Prepare both readings before the
    /// musician chooses a duration. Neither recording is changed.
    ///
    /// # Errors
    /// The selection is stale or ambiguous, a held note would restart,
    /// or one of the files has too little sound for the transition.
    pub fn crossfade(&self, selected: &[Placed], rate: u32) -> Result<CrossfadePlan, &'static str> {
        let &[(track, mut a), (other, mut b)] = selected else {
            return Err(TWO);
        };
        if track != other || a.id == b.id {
            return Err(TWO);
        }
        if !self.still_selected(selected) {
            return Err(STALE);
        }
        if a.at > b.at {
            std::mem::swap(&mut a, &mut b);
        }
        if self.through(track, a).map_err(|_| TWO)? != b.at {
            return Err(TWO);
        }
        let end = self.through(track, b).map_err(|_| TWO)?;
        let length = end.minus(a.at).map_err(|_| RANGE)?;
        if !model::Clip::long_enough(length) || a.length.plus(b.length) != Ok(length) {
            return Err(RANGE);
        }
        let tempo = self.pulse(rate).map_err(|_| RANGE)?.tempo;
        let placed = &self.tracks[track].placements;
        let order = Placement::in_time(placed);
        for (run, _) in self.runs(&order) {
            let n = run.iter().filter(|p| p.id == a.id || p.id == b.id).count();
            if n != 0 && n != run.len() {
                return Err("Select all the parts of each split clip");
            }
        }
        let mut clips = self.clips.clone();
        let mut copies = Copies::default();
        let index = self.for_join(a, b, length, &mut clips, &mut copies)?;
        let phrase = &mut clips[index as usize];
        // The editor lists audible intervals last first. A song may list
        // its cuts in any order or leave their ends implicit.
        let pieces = ranges::pieces(phrase).map_err(|_| RANGE)?;
        let mut intervals = pieces.into_iter();
        let (at, end) = intervals
            .find(|(i, _)| phrase.sounds[*i].at == a.length)
            .ok_or(AUDIO)?;
        let (old, _) = intervals
            .next()
            .filter(|(_, end)| *end == a.length)
            .ok_or(AUDIO)?;
        let [left, right] = phrase
            .sounds
            .get_disjoint_mut([old, at])
            .map_err(|_| AUDIO)?;
        if right.crossfade.is_none() {
            // Count the outgoing range a second time before cloning it.
            copies.budget.spend(1).map_err(|_| FULL)?;
            let cost = left.reading.charge(&mut copies.budget);
            cost.map_err(|_| FULL)?;
        }
        let pair = self.pair(&tempo, a.at, left, right, end)?;
        let mut changes = vec![];
        let joined = match self.arrangement(&[a, b]).as_slice() {
            [run] => crate::Rolls::kept(run.rolls),
            _ => None,
        };
        for (i, p) in placed.iter().enumerate() {
            if p.id == a.id || p.id == b.id {
                let offset = if p.id == a.id {
                    Quarters::ZERO
                } else {
                    a.length
                };
                changes.push((
                    track,
                    i,
                    Placement {
                        clip: index,
                        offset,
                        rolls: joined.or(p.rolls),
                        ..*p
                    },
                ));
            }
        }
        let plan = Independent {
            name: "Crossfade",
            selected: selected.to_vec(),
            tracks: self.tracks.clone(),
            before: self.clips.clone(),
            clocks: self.maps.clone(),
            maps: self.maps.clone(),
            clips,
            changes,
            join: Some(Box::new(Context {
                scenes: self.scenes.clone(),
                files: self.sounds.clone(),
                speed: self.speed,
                tempos: self.tempos.clone(),
            })),
        };
        Ok(CrossfadePlan {
            plan,
            clip: index as usize,
            cut: at,
            pair,
            rate,
        })
    }

    fn for_join(
        &self,
        a: Placement,
        b: Placement,
        length: Quarters,
        clips: &mut List<Clip>,
        copies: &mut Copies,
    ) -> Result<u32, &'static str> {
        let old = &self.clips[a.clip as usize];
        if a.clip == b.clip
            && a.offset == Quarters::ZERO
            && b.offset == a.length
            && old.length == length
            && old
                .sounds
                .iter()
                .any(|cut| cut.at == a.length && cut.crossfade.is_some())
            && self.clip_uses()[a.clip as usize] == 2
        {
            copies.budget.clip(old).map_err(|_| FULL)?;
            return Ok(a.clip);
        }
        let line = self.arrangement(&[a, b]);
        if let [turn] = line.as_slice() {
            let index = u32::try_from(clips.len()).map_err(|_| RANGE)?;
            clips.push(copies.cropped(old, turn)?);
            return Ok(index);
        }
        let index = copies.clip(self, &line, a.at, length, clips, Destination::Crossfade)?;
        let names = [&old.name, &self.clips[b.clip as usize].name];
        let [first, second] = names.map(|name| crate::edit::one_line(name));
        let caption = if first.is_empty() {
            second
        } else if first == second || second.is_empty() {
            first
        } else {
            crate::edit::one_line(&format!("{first} + {second}"))
        };
        if !caption.is_empty() {
            clips[index as usize].name = caption;
        }
        Ok(index)
    }
}

fn distance(tempo: &TempoMap, first: Quarters, last: Quarters) -> Result<i64, &'static str> {
    let at = |q| {
        tempo
            .frame_at(q)
            .map(timing::ProjectFrame::get)
            .map_err(|_| RANGE)
    };
    at(last)?.checked_sub(at(first)?).ok_or(RANGE)
}

/// Have a reading begin where the join comes, without its fade in. Return the number of
/// usable frames too, in the direction being played.
/// A cropped reverse interval loses frames at the high file address.
fn incoming(
    right: &Cut,
    file: &Sound,
    tempo: &TempoMap,
    origin: Quarters,
    end: Quarters,
    maps: &crate::anchors::Maps,
) -> Result<(Reading, i64), &'static str> {
    let rate = tempo.sample_rate();
    let mut reading = ranges::bounded(right, file, origin, end, tempo)
        .map_err(|_| RANGE)?
        .ok_or(AUDIO)?;
    // An open one begins at the join by now.
    let skipped = if right.reading.is_open() {
        Quarters::ZERO
    } else {
        right.offset
    };
    let join = origin.plus(right.at).map_err(|_| RANGE)?;
    let base = join
        .minus(skipped)
        .and_then(|b| b.minus(reading.fade_offset))
        .map_err(|_| RANGE)?;
    let (w, follow) = ranges::view(&reading, file, base, tempo, maps)?;
    let age = distance(tempo, base, join)?;
    if right.crossfade.is_none() && age < w.fade_in {
        return Err(OVERLAP);
    }
    if right.crossfade.is_some() && age != 0 {
        return Err("Select the start of the crossfade");
    }
    let room = w.end - w.first - w.fade_out;
    if age < 0 || age >= room {
        return Err(SHORT);
    }
    let gone = |each_second| Exact::of_frames(age.unsigned_abs(), rate, each_second);
    let moved = if skipped == Quarters::ZERO {
        Some(())
    } else if let Some(follow) = follow {
        if w.reverse {
            let to = follow.to.minus(skipped).map_err(|_| RANGE)?;
            Exact::of_beat(to).map(|end| reading.to = Some(end))
        } else {
            let from = follow.from.plus(skipped).map_err(|_| RANGE)?;
            Exact::of_beat(from).map(|start| reading.from = start)
        }
    } else if age == 0 {
        Some(())
    } else if w.original.is_some() || reading.advance != Exact::ZERO || reading.limit.is_some() {
        // Keep the physical edges. A new origin would also move the
        // far edge of a slice, or discard a filter's fractional phase.
        let advance = gone(1).and_then(|gone| reading.advance.plus(gone));
        advance.map(|advance| reading.advance = advance)
    } else if w.reverse {
        let inside = reading.to.filter(|to| *to < Exact::whole(file.frames));
        let to = inside.or_else(|| Exact::of_frames(w.end.unsigned_abs(), rate, file.rate));
        let to = to.and_then(|to| to.minus(gone(file.rate)?));
        to.map(|to| reading.to = Some(to))
    } else {
        let from = gone(file.rate).and_then(|gone| reading.from.plus(gone));
        from.map(|from| reading.from = from)
    };
    moved.ok_or(RANGE)?;
    reading.fade_in = Exact::ZERO;
    reading.fade_offset = Quarters::ZERO;
    reading.unknown.clone_from(&right.reading.unknown);
    Ok((reading, room - age))
}

impl Project {
    /// Build a transition in a source shared by take lanes. Use
    /// exactly the same phase and bounds as an Arrangement join.
    pub(in crate::edit) fn join_limit(
        &self,
        tempo: &TempoMap,
        origin: Quarters,
        left: &Cut,
        right: &mut Cut,
        end: Quarters,
    ) -> Result<u64, &'static str> {
        self.pair(tempo, origin, left, right, end)
            .map(|pair| pair.limit)
    }

    fn pair(
        &self,
        tempo: &TempoMap,
        origin: Quarters,
        left: &Cut,
        right: &mut Cut,
        end: Quarters,
    ) -> Result<Pair, &'static str> {
        let rate = tempo.sample_rate();
        let old = self.cut(left, rate).ok_or(AUDIO)?;
        let join = origin.plus(right.at).map_err(|_| RANGE)?;
        let base = origin
            .plus(left.at)
            .and_then(|q| q.minus(old.offset))
            .map_err(|_| RANGE)?;
        let before = join.minus(base).map_err(|_| RANGE)?;
        let age = distance(tempo, base, join)?
            .checked_add(old.from)
            .ok_or(RANGE)?;
        let window = match (&old.follow, old.window()) {
            (Some(f), Some(w)) => {
                Some(w.timed(f.playing(tempo, base, w.reverse).map_err(|_| RANGE)?.length))
            }
            (_, w) => w,
        };
        let available = if let Some(w) = window {
            if age < w.fade_in {
                return Err(OVERLAP);
            }
            w.end - w.first - w.fade_out
        } else {
            self.sound(left.reading.sound)
                .and_then(|file| file.end_at(rate))
                .ok_or(AUDIO)?
        };
        if age < 0 || available <= age {
            return Err(SHORT);
        }
        let file = self.sound(right.reading.sound).ok_or(AUDIO)?;
        let gate = distance(tempo, join, origin.plus(end).map_err(|_| RANGE)?)?;
        let maps = crate::anchors::index(&self.maps);
        let (reading, room) = incoming(right, file, tempo, origin, end, &maps)?;
        let limit = (available - age).min(gate).min(room);
        if limit < 2 {
            return Err(SHORT);
        }
        let mut length = None;
        if let Some(other) = &right.crossfade {
            if !other.reading.same_audio(&left.reading) || other.before != before {
                return Err("The crossfade starts with a different sound");
            }
            length = Some(
                self.cut(right, rate)
                    .and_then(|cut| cut.window())
                    .ok_or(AUDIO)?
                    .fade_in
                    .unsigned_abs(),
            );
        } else {
            right.crossfade = Some(Box::new(Crossfade {
                reading: left.reading.clone(),
                before,
                unknown: crate::document::Unknown::new(),
            }));
        }
        let (new, follow) = ranges::view(&reading, file, join, tempo, &maps)?;
        let a = window.map_or(
            Edge {
                id: left.reading.sound,
                gain: left.reading.gain,
                at: age,
                reverse: false,
                original: None,
                follow: None,
            },
            |w| Edge::of(left.reading.sound, w, age, old.follow, base),
        );
        let b = Edge::of(right.reading.sound, new, 0, follow, join);
        right.reading = reading;
        right.offset = Quarters::ZERO;
        Ok(Pair {
            limit: limit.unsigned_abs(),
            length,
            edges: [a, b],
        })
    }
}
