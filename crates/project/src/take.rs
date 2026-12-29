mod family;
mod pass;
mod pending;
mod sources;

use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

use model::{ClipId, Song};

pub use pass::{LanePlan, Pass};

use crate::{Clip, Id, Placement, Project, Sound, edit::expansion::Expansion, fields};

/// What clips that were played by hand are called, before their number.
const TAKE: &str = "Take ";

/// A file that was made of something that was recorded for a take.
#[derive(Clone, Debug, PartialEq)]
pub struct Recorded {
    pub sound: Sound,
    /// Which frame of the recording is the first in the file.
    pub first: i64,
}

impl Recorded {
    /// One that there is no file for yet. It stands in for that in a song that is only
    /// kept in case the program stops.
    #[must_use]
    pub fn tape(number: u64, rate: u32) -> Self {
        // Nobody knows how long it is, but any frame of it can be the first.
        let about = (rate, 1 << 40, 2);
        let sound = Sound {
            id: Id::numbered(number),
            ..Sound::new(Path::new("Recording"), String::new(), about)
        };
        Self { sound, first: 0 }
    }
}

/// One checked take for a private recovery record.
#[derive(Debug)]
pub struct PendingTake {
    /// The song with the take in it.
    pub project: Project,
    /// The other version when an edit overlaps the take.
    pub before: Option<Project>,
    /// At least three quarters of an allowance for turns, notes, cuts or
    /// their extra fields has been used.
    pub near_limit: bool,
}

impl Project {
    /// The sample rate of the output that a take was heard on, if it has one of these tapes.
    /// The moments of a tape count the frames of that output, whatever the song is played on
    /// later. So the take has to be played at this rate for as long as it needs the tape.
    #[must_use]
    pub fn heard_at(&self, is_tape: impl Fn(Id) -> bool) -> Option<u32> {
        let mut sounds = self.sounds.iter();
        sounds.find(|sound| is_tape(sound.id)).map(|its| its.rate)
    }

    /// The project with a captured performance as its Arrangement. Clips that
    /// were played by hand are added to it. A single take follows the
    /// current tempo. A whole looping performance brings its own clock.
    /// On failure the project stays as it was. See [`Self::try_with_recorded`].
    #[must_use]
    pub fn with_take(&self, take: &Song) -> Self {
        self.with_recorded(take, &HashMap::new())
    }

    /// The same with sounds that were recorded for it, by the numbers that the take has
    /// for them. On failure the project stays as it was.
    #[must_use]
    pub fn with_recorded(&self, take: &Song, recorded: &HashMap<u64, Recorded>) -> Self {
        self.try_with_recorded(take, recorded)
            .unwrap_or_else(|_| self.clone())
    }

    fn for_take(&self, take: &Song) -> Result<Self, &'static str> {
        let mut project = self.clone();
        if let Some(original) = take.unrolled_from() {
            let current = self
                .pulse(take.tempo().sample_rate())
                .map_err(|_| "The project's tempo or bars cannot be played.")?;
            if &current != original && &current != take.pulse() {
                return Err("The tempo or bars have changed since this performance.");
            }
            project.write_performance_clock(&current, take.pulse())?;
            project.beside.captured_clock(
                &self.tempos,
                &project.tempos,
                &self.meters,
                &project.meters,
            );
            // All the repeats have become ordinary placements.
            project.region.on = false;
        }
        Ok(project)
    }

    /// Whether every track and control in the other song still exists.
    #[must_use]
    pub fn keeps_destinations(&self, other: &Self) -> bool {
        let track = |t: &crate::Track| t.id;
        let lane = |c: &crate::Control| c.id;
        covers(
            || self.tracks.iter().map(track),
            || other.tracks.iter().map(track),
        ) && covers(
            || self.controls.iter().map(lane),
            || other.controls.iter().map(lane),
        )
    }

    /// Keep an alternative for Undo when tracks and controls disappear
    /// during a run. A track added later can also receive part of the take.
    /// All numbers crossing between the two versions are resolved by id.
    pub fn include_destinations(&mut self, current: &Self) {
        let old_master = self.tracks.len();
        let mut tracks: HashMap<_, _> = self
            .tracks
            .iter()
            .zip(0_u32..)
            .map(|(t, i)| (t.id, i))
            .collect();
        let mut added = vec![];
        for t in &current.tracks {
            if let std::collections::hash_map::Entry::Vacant(entry) = tracks.entry(t.id) {
                let Ok(i) = u32::try_from(old_master + added.len()) else {
                    return;
                };
                entry.insert(i);
                added.push(t);
            }
        }
        if u32::try_from(tracks.len()).is_err() {
            return;
        }
        let moved = |i: u32| {
            current
                .tracks
                .get(i as usize)
                .and_then(|t| tracks.get(&t.id).copied())
        };
        let remap = |device: &mut crate::Device| {
            if let Some(by) = device.listens_to() {
                device.listen_to(moved(by));
            }
        };
        for t in added {
            let mut t = t.clone();
            t.into = t.into.and_then(moved);
            t.sends.retain_mut(|send| {
                let Some(to) = moved(send.to) else {
                    return false;
                };
                send.to = to;
                true
            });
            t.devices.iter_mut().for_each(remap);
            self.tracks.push(t);
        }
        self.include_lanes(current, moved);
        // An edit can append clips and Undo can remove the same suffix.
        // Follow both changes so the next clip can reuse a number without
        // inheriting the identity of the one that went away.
        if self
            .clips
            .iter()
            .zip(&current.clips)
            .all(|(a, b)| a.id == b.id)
        {
            // A launch follows the edited source. A shorter cycle must
            // also wrap offsets on the tracks waiting for Undo.
            for (index, clip) in current.clips.iter().take(self.clips.len()).enumerate() {
                if clip.length < self.clips[index].length {
                    self.set_length(index, clip.length);
                }
            }
            self.clips = current.clips.clone();
            self.comps = current.comps.clone();
            self.follow_sources(current);
        } else {
            self.include_sources(current);
        }
    }

    fn include_lanes(&mut self, current: &Self, moved: impl Fn(u32) -> Option<u32>) {
        use crate::Within;

        let mut controls: HashSet<_> = self.controls.iter().map(|c| c.id).collect();
        let mut taken: HashSet<_> = self.controls.iter().map(|c| c.turns.clone()).collect();
        let mut here: HashSet<_> = self.parts_at().into_keys().collect();
        let there = current.parts_at();
        for control in &current.controls {
            let part = control.turns.part;
            let Some(&(track, within)) = there.get(&part) else {
                continue;
            };
            // A setting that has a lane here keeps that one.
            if !controls.insert(control.id) || !taken.insert(control.turns.clone()) {
                continue;
            }
            if !here.contains(&part) {
                let at = u32::try_from(track)
                    .ok()
                    .and_then(&moved)
                    .map_or(self.tracks.len(), |i| i as usize);
                let Some(source) = current.strip(track) else {
                    continue;
                };
                match within {
                    Within::Device(slot) | Within::Macro(slot, _)
                        if source.devices[slot].is_rack()
                            || source.devices[slot].layer.is_some()
                            || source.devices[slot].is_instrument() =>
                    {
                        if !self.include_family(at, source, slot, &moved, &mut here) {
                            continue;
                        }
                    }
                    Within::Device(slot) => {
                        let Some(target) = self.strip_mut(at) else {
                            continue;
                        };
                        let mut copy = source.devices[slot].clone();
                        if let Some(by) = copy.listens_to() {
                            copy.listen_to(moved(by));
                        }
                        target.devices.push(copy);
                    }
                    Within::Send(slot) => {
                        let mut copy = source.sends[slot];
                        let Some(to) = moved(copy.to) else { continue };
                        if self.reaches(to as usize, at) {
                            continue;
                        }
                        let Some(target) = self.tracks.get_mut(at) else {
                            continue;
                        };
                        copy.to = to;
                        target.sends.push(copy);
                    }
                    Within::Itself | Within::Macro(..) => continue,
                }
                here.insert(part);
            }
            self.controls.push(control.clone());
        }
    }

    /// A missing destination matters only if the take changed it. A new
    /// track, even with the same name and position, cannot take its place.
    ///
    /// # Errors
    /// A performed track or control has been removed.
    pub fn check_take_destinations(&self, take: &Song) -> Result<(), &'static str> {
        let tracks: HashSet<_> = self.tracks.iter().map(|t| t.id.get()).collect();
        let controls: HashSet<_> = self.controls.iter().map(|c| c.id.get()).collect();
        let lost_track = take.changed_tracks().any(|id| !tracks.contains(&id));
        let lost_control = take.changed_controls().any(|id| !controls.contains(&id));
        if lost_track || lost_control {
            return Err(
                "A track or control in the take was removed. Undo the removal and try Capture again.",
            );
        }
        Ok(())
    }

    /// Capture without partially replacing a song on failure.
    ///
    /// # Errors
    /// The take is too large, its start is too precise or the source clock
    /// of a whole looping performance has since changed.
    pub fn try_with_recorded(
        &self,
        take: &Song,
        recorded: &HashMap<u64, Recorded>,
    ) -> Result<Self, &'static str> {
        let (written, undo) = self.pending_take(take, recorded)?;
        if undo.is_some() {
            return Err(pending::CONFLICT);
        }
        Ok(written)
    }

    /// For the private recovery record only. Keep the take, and where a
    /// later edit overlaps it, the alternative for Undo. The current
    /// project must be kept alongside both. Never publish the take alone.
    ///
    /// # Errors
    /// The take cannot be represented in the current song.
    pub fn pending_take(
        &self,
        take: &Song,
        recorded: &HashMap<u64, Recorded>,
    ) -> Result<(Self, Option<Self>), &'static str> {
        let written = self.take_checkpoint(take, recorded)?;
        Ok((written.project, written.before))
    }

    /// As [`Self::pending_take`], also reporting the space used by this
    /// performance and the fields that reached the captured project.
    ///
    /// # Errors
    /// The take cannot be represented in the current song.
    pub fn take_checkpoint(
        &self,
        take: &Song,
        recorded: &HashMap<u64, Recorded>,
    ) -> Result<PendingTake, &'static str> {
        self.check_take_destinations(take)?;
        let mut undo = None;
        let mut budget = Expansion::default();
        let mut project = self.for_take(take)?;
        // A take can wait through edits or a restart before it is captured.
        // The same clip may have moved, and another can have its old place.
        let places = self
            .clips
            .iter()
            .zip(0_u32..)
            .map(|(clip, at)| (clip.id.get(), at));
        let places: HashMap<_, _> = places.collect();
        let known = |clip: &model::Clip| places.get(&clip.origin()?).copied();
        let mut clips: Vec<_> = take.clips().iter().map(known).collect();
        let takes = |clip: &&Clip| clip.name.starts_with(TAKE);
        let mut number = self.clips.iter().filter(takes).count();
        let restore = self.capture_files(take.tempo().sample_rate(), recorded);
        let mut here = |id: ClipId| -> Result<u32, &'static str> {
            let index = id.get() as usize;
            if let Some(at) = clips[index] {
                return Ok(at);
            }
            // Bring back just what was used, once even if it repeats.
            let at = u32::try_from(project.clips.len())
                .map_err(|_| "There are too many clips to capture this take.")?;
            clips[index] = Some(at);
            let clip = &take.clips()[index];
            let cuts = restore(clip, &mut project.sounds, &mut budget)?;
            number += 1;
            let written = Clip {
                name: format!("{TAKE}{number}"),
                length: clip.length(),
                notes: fields::notes(clip, &mut budget)?,
                sounds: cuts,
                ..Clip::default()
            };
            project.clips.push(written.numbered());
            Ok(at)
        };
        for index in 0..project.tracks.len() {
            // Some can have come after the take, and nothing was played on them then.
            let Some(there) = take.track_called(project.tracks[index].id.get()) else {
                continue;
            };
            let before = &self.tracks[index].placements;
            let old = take.previous_track(there);
            if old.is_some_and(|was| was == take.track(there)) {
                // A shortened source still has to represent each old
                // start exactly, even if the occurrence has since gone.
                for &p in take.track(there) {
                    if let Some(clip) = take.clip(p.clip).and_then(known)
                        && p.offset >= self.clips[clip as usize].length
                    {
                        pending::prepare(self, p, clip)?;
                    }
                }
                continue;
            }
            let placement = |p: &model::Placement| pending::prepare(self, *p, here(p.clip)?);
            let placements = take
                .track(there)
                .iter()
                .map(placement)
                .collect::<Result<_, _>>()?;
            let versions = pending::track(self, old, before, placements, take, &places)?;
            if let Some(prior) = versions.undo
                && let Some(changed) = self.keep_pieces(before, prior)
            {
                let prior = undo.get_or_insert_with(|| self.clone());
                prior.tracks[index].placements = changed;
            }
            if let Some(changed) = self.keep_pieces(before, versions.written) {
                project.tracks[index].placements = changed;
            }
        }
        for (place, control) in project.controls.iter_mut().enumerate() {
            // It can have come after the take, and nothing was played on it then.
            let Some(index) = take.control_called(control.id.get()) else {
                continue;
            };
            if let Some(steps) = pending::lane(take, index, control) {
                let prior = undo.get_or_insert_with(|| self.clone());
                prior.controls[place].steps = steps;
                prior.controls[place].clean_lines();
            }
        }
        if let Some(prior) = &mut undo {
            prior.beside.captured(&self.controls, &prior.controls);
        }
        project.beside.captured(&self.controls, &project.controls);
        Ok(PendingTake {
            project,
            before: undo,
            near_limit: take.near_take_limit() || budget.near_limit(),
        })
    }

    /// The performance writes a held turn once. Keep its editable boundaries
    /// independently of anything else that happened on the same track.
    fn keep_pieces(&self, before: &[Placement], take: Vec<Placement>) -> Option<Vec<Placement>> {
        let order = Placement::in_time(before);
        let mut old = order.as_ref();
        let mut previous = None;
        let mut result = Vec::with_capacity(take.len());
        for placed in take {
            while old.first().is_some_and(|piece| piece.at < placed.at) {
                old = &old[1..];
            }
            let start = result.len();
            if self
                .restore_turn(old, placed, previous, &mut result)
                .is_none()
            {
                // A different clip, a changed start, or a new, longer turn.
                result.truncate(start);
                result.push(Placement {
                    id: Id::new(),
                    ..placed
                });
            }
            previous = Some(self.play_piece(&placed));
        }
        // An unchanged song keeps even its original order in the file.
        (result != order.as_ref()).then_some(result)
    }

    fn restore_turn(
        &self,
        old: &[Placement],
        placed: Placement,
        previous: Option<model::Placement>,
        out: &mut Vec<Placement>,
    ) -> Option<()> {
        let (&first, others) = old.split_first()?;
        if (first.at, first.clip, first.offset) != (placed.at, placed.clip, placed.offset) {
            return None;
        }
        let cycle = self.clips.get(first.clip as usize)?.length;
        let mut head = first;
        head.length = head.length.min(placed.length);
        // A boundary in the take is an attack. The left half that made
        // this a continuation can now be something newly captured.
        if head.continues && previous.is_some_and(|left| head.joined_length(&left, cycle).is_some())
        {
            head.continues = false;
        }
        out.push(head);
        let mut turn = self.play_piece(&head);
        for mut piece in others.iter().copied() {
            if turn.length == placed.length {
                break;
            }
            if !piece.continues {
                return None;
            }
            let whole = piece.joined_length(&turn, cycle)?;
            if whole > placed.length {
                piece.length = placed.length.minus(turn.length).ok()?;
                turn.length = piece.joined_length(&turn, cycle)?;
            } else {
                turn.length = whole;
            }
            out.push(piece);
        }
        (turn == self.play_piece(&placed)).then_some(())
    }
}

fn covers<I: Iterator<Item = Id>, J: Iterator<Item = Id>>(
    here: impl Fn() -> I,
    there: impl Fn() -> J,
) -> bool {
    let mut prefix = here();
    if there().all(|id| prefix.next() == Some(id)) {
        return true;
    }
    let ids: HashSet<_> = here().collect();
    there().all(|id| ids.contains(&id))
}
