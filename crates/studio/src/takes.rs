//! Takes that are finished. Nothing about them changes any more, so each is written down
//! once, and only read again when somebody captures it.

use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use model::{Clip, Song};
use project::{Id, KeptTake, Label, Memory, Project, Recorded, Taken};
use timing::Quarters;

use crate::{
    keeper::refused,
    passes::{Cut, Passes},
};

/// One that somebody could still capture.
#[derive(Clone, Debug)]
pub(crate) struct Finished {
    pub(crate) label: Label,
    pub(crate) held: Held,
    /// Those of a loop, unless they are in its file.
    pub(crate) passes: Arc<Passes>,
}

#[derive(Clone, Debug)]
pub(crate) enum Held {
    Here(Arc<Played>),
    /// It was played before the program was started.
    File(PathBuf),
}

/// What was played, and a version of the song that it fits.
#[derive(Debug)]
pub(crate) struct Played {
    pub(crate) song: Song,
    /// Its plugins have numbers. The song goes on changing, but this doesn't.
    pub(crate) base: Project,
    pub(crate) memories: HashMap<u64, Memory>,
}

/// Those that somebody could still want, for whoever writes them down.
#[derive(Clone, Debug, Default)]
pub(crate) struct Waiting {
    /// The newest first. Undo can bring some of them back.
    pub(crate) all: Vec<Arc<Finished>>,
    /// These takes stay in the list only for Undo until the song closes.
    pub(crate) discarded: usize,
    /// The one that `Capture` means, or would mean after an Undo.
    pub(crate) newest: Option<Id>,
    /// Why the last run has none, although something was played in it.
    pub(crate) failed: Option<String>,
}

impl Waiting {
    pub(crate) fn newest(&self) -> Option<&Arc<Finished>> {
        let newest = self.newest?;
        self.all.iter().find(|take| take.label.id == newest)
    }
}

pub(crate) fn now() -> u64 {
    since_1970(SystemTime::now())
}

/// In milliseconds.
pub(crate) fn since_1970(time: SystemTime) -> u64 {
    let since = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

/// Describe a known refusal without ever substituting its earlier checkpoint.
pub(crate) fn refusal(label: &Label, hint: project::Refusal) -> String {
    use project::VerifiedTake;

    if let Some(VerifiedTake::Whole(copy)) = hint.checkpoint
        && copy.id == label.id
        && copy.played == label.played
        && copy.ran == label.ran
    {
        let why = match hint.reason {
            project::RefusalReason::TooLarge => "It was too large to save beside this song.",
            project::RefusalReason::Unverified => "Its own file could not be verified.",
        };
        return format!("The whole take was verified in a separate recovery copy. {why}");
    }
    let why = match hint.reason {
        project::RefusalReason::TooLarge => "The full take was too large to save.",
        project::RefusalReason::Unverified => "The full take could not be verified.",
    };
    let part = match hint.checkpoint {
        Some(VerifiedTake::Earlier(part)) if part.id != label.id => part,
        _ => return format!("{why} No earlier part was verified."),
    };
    let Some(ran) = part.ran.filter(|ran| *ran > 0) else {
        return format!("{why} An earlier part was verified in a separate recovery copy.");
    };
    let time = format!("{}.{:03}", ran / 1_000, ran % 1_000);
    format!("{why} The first {time} s were verified in a separate recovery copy.")
}

/// One that is still being played, after so many milliseconds. It gets another id once it
/// is finished.
pub(crate) fn under_way(ran: u64) -> Taken {
    Taken {
        id: Id::new(),
        played: now().saturating_sub(ran),
        ran: Some(ran),
    }
}

impl Finished {
    pub(crate) fn new(taken: Taken, played: Played, is_tape: impl Fn(u64) -> bool) -> Self {
        let About {
            length,
            milliseconds,
            tracks,
        } = about(&played.song, &played.base);
        let label = Label {
            id: taken.id,
            played: taken.played,
            ran: taken.ran,
            length,
            milliseconds,
            tracks,
            tapes: tapes(&played.song, is_tape).collect(),
            borrowed: [].into(),
            lost: None,
            refused: None,
            captured: None,
            passes: vec![],
        };
        Self {
            label,
            held: Held::Here(Arc::new(played)),
            passes: Arc::default(),
        }
    }

    /// The same with every pass of its loop.
    pub(crate) fn with(&self, cut: &Cut) -> Self {
        let mut label = self.label.clone();
        label.passes.clone_from(&cut.labels);
        label.tapes.extend(&cut.tapes);
        let (held, passes) = (self.held.clone(), Arc::clone(&cut.passes));
        Self {
            label,
            held,
            passes,
        }
    }

    /// All of it, or one pass. It is read again if it is in a file, and its plugins get the
    /// next numbers then. What was recorded for it keeps the rate that it was heard at. If
    /// there is nothing, any rate will do.
    pub(crate) fn played(
        &self,
        pass: Option<u64>,
        rate: u32,
        next: &mut u64,
    ) -> Result<Arc<Played>, String> {
        let (mut base, take, memories) = match (&self.held, pass) {
            (Held::Here(played), None) => return Ok(Arc::clone(played)),
            (Held::Here(_), Some(number)) => {
                let Passes { on, memories, all } = &*self.passes;
                let pass = all.iter().find(|pass| pass.number == number);
                let pass = pass.ok_or_else(|| refused("this pass isn't there"))?;
                let (before, after) = pass.on(on).map_err(refused)?;
                (before, after, Some(memories.clone()))
            }
            (Held::File(path), pass) => {
                let (label, path) = (self.label.clone(), path.clone());
                let kept = KeptTake { label, path };
                let read = pass.map_or_else(|| kept.read(), |number| kept.read_pass(number));
                let read = read.map_err(|error| {
                    if let Some(hint) = self.label.refused
                        && matches!(kept.path.try_exists(), Ok(false))
                    {
                        return refusal(&self.label, hint);
                    }
                    format!("This take can't be read: {error}")
                });
                let (before, after) = read?;
                (before, after, None)
            }
        };
        let is_tape = |sound| self.label.tapes.contains(&sound);
        let rate = take.heard_at(is_tape).unwrap_or(rate);
        let original = base.song(rate).map_err(refused)?;
        let song = take.song(rate).map_err(refused)?;
        let song = song.recovered_against(&original).map_err(refused)?;
        let memories = memories.unwrap_or_else(|| base.plug_in(next).into_iter().collect());
        Ok(Arc::new(Played {
            song,
            base,
            memories,
        }))
    }
}

impl Played {
    /// The song that it was played on, and that song with the take in it. They have
    /// everything that is needed to get this back from them.
    pub(crate) fn written(&self, tapes: &BTreeSet<Id>) -> Result<(Project, Project), String> {
        let rate = self.song.tempo().sample_rate();
        let tapes = tapes.iter().map(|tape| tape.get());
        let tapes = tapes.map(|tape| (tape, Recorded::tape(tape, rate)));
        let base = self.base.with_memories(&self.memories);
        let (take, undo) = base.pending_take(&self.song, &tapes.collect())?;
        let before = undo.unwrap_or(base);
        for song in [&before, &take] {
            song.song(48_000).map_err(refused)?;
        }
        Ok((before, take))
    }
}

/// How long a take is and which tracks it has.
pub(crate) struct About {
    pub(crate) length: Quarters,
    pub(crate) milliseconds: u64,
    pub(crate) tracks: Vec<(Id, String)>,
}

pub(crate) fn about(take: &Song, base: &Project) -> About {
    let (from, to) = reach(take).unwrap_or_default();
    let frame = |beat| {
        take.tempo()
            .frame_at(beat)
            .map_or(0, timing::ProjectFrame::get)
    };
    let frames = u64::try_from(frame(to).saturating_sub(frame(from))).unwrap_or(0);
    About {
        length: to.minus(from).unwrap_or(Quarters::ZERO),
        milliseconds: frames.saturating_mul(1000) / u64::from(take.tempo().sample_rate()),
        tracks: tracks(take, base),
    }
}

/// Files needed by placements, including a join that borrows an old
/// recording only while it fades. An unused clip left by a live
/// Capture has no claim on the WAV made for it.
pub(crate) fn used(song: &Song) -> impl Iterator<Item = Id> {
    let mut seen = std::collections::HashSet::new();
    let placed = (0..song.track_count()).flat_map(|track| song.track(track));
    let clips = placed
        .filter(move |p| seen.insert(p.clip))
        .filter_map(|p| song.clip(p.clip));
    clips.flat_map(Clip::cuts).flat_map(|cut| {
        let other = cut.crossfade.as_ref().map(|old| old.sound);
        std::iter::once(cut.sound).chain(other).map(Id::numbered)
    })
}

/// The recordings that are in it.
pub(crate) fn tapes(take: &Song, is_tape: impl Fn(u64) -> bool) -> impl Iterator<Item = Id> {
    let cuts = take.clips().iter().flat_map(Clip::cuts);
    let tapes = cuts
        .map(|cut| cut.sound)
        .filter(move |&sound| is_tape(sound));
    tapes.map(Id::numbered)
}

/// From the first clip or step that a take changes to the end of the last.
fn reach(take: &Song) -> Option<(Quarters, Quarters)> {
    let tracks = (0..take.track_count()).flat_map(|track| {
        let now = take.track(track);
        changed(take.previous_track(track).unwrap_or(now), now)
            .filter_map(|placed| Some((placed.at, placed.end()?)))
    });
    let controls = (0..take.control_count()).flat_map(|control| {
        let now = take.control(control);
        changed(take.previous_control(control).unwrap_or(now), now).map(|step| (step.at, step.at))
    });
    tracks
        .chain(controls)
        .reduce(|(from, to), (at, end)| (from.min(at), to.max(end)))
}

/// Everything between what two lines begin with and what they end with.
fn changed<'a, T: PartialEq>(old: &'a [T], new: &'a [T]) -> impl Iterator<Item = &'a T> {
    let head = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let (old, new) = (&old[head..], &new[head..]);
    let tail = old.iter().rev().zip(new.iter().rev());
    let tail = tail.take_while(|(a, b)| a == b).count();
    let (old, new) = (&old[..old.len() - tail], &new[..new.len() - tail]);
    old.iter().chain(new)
}

/// Those on which something was played, and what they are called. The master is one if a
/// control of it was turned.
fn tracks(take: &Song, base: &Project) -> Vec<(Id, String)> {
    let mut played: BTreeSet<_> = take.changed_tracks().map(Id::numbered).collect();
    let turned: BTreeSet<_> = take.changed_controls().map(Id::numbered).collect();
    let controls = base.controls.iter();
    let controls = controls.filter(|control| turned.contains(&control.id));
    let places = controls.filter_map(|control| base.part_at(control.turns.part));
    let strips = places.filter_map(|(track, _)| base.strip(track));
    played.extend(strips.map(|strip| strip.id));
    let strips = base.tracks.iter().chain([&base.master]);
    let strips = strips.filter(|strip| played.contains(&strip.id));
    strips.map(|strip| (strip.id, strip.name.clone())).collect()
}
