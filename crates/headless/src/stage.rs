//! The half of a live performance that belongs on the audio thread, where it
//! never allocates, locks or waits.

use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::TrySendError,
    },
    time::Instant,
};

use crate::{handover, metronome::Metronome, reel::Waits};
use engine::{Frame, Sound, Turn};
use sound::Patience;
use timing::RenderFrame;

/// Frames over which one set of devices gives way to another.
pub const FADE: u32 = 256;

/// The shortest stretch that is worth playing two engines side by side for.
/// Every one costs a trip to another process.
const SHORTEST: i64 = 8;

/// What a [`Player`](crate::Player) plays.
pub struct Stage {
    pub(crate) sound: Sound,
    /// The devices of the engine that plays that work somewhere else.
    remotes: Vec<Joining>,
    /// Nothing has been played yet.
    is_new: bool,
    offers: handover::Receiver<Offer, 1>,
    /// Engines on their way back. Freeing one here could make the audio thread
    /// wait.
    returns: handover::Sender<Returned, 2>,
    coming: Option<Offer>,
    leaving: Option<Leaving>,
    /// On its way back, if there was no room for it yet.
    back: Option<Returned>,
    /// How many frames the sound card asks for at once, and when it last did.
    callback: u32,
    asked: Instant,
    old: Box<[Frame]>,
    /// How many frames it has played. It plays none while it sleeps.
    played: i64,
    /// Whether it sleeps through the next buffer, if that is decided already.
    sleeps: Option<bool>,
    /// For how many frames it has slept so far.
    slept: i64,
    metronome: Metronome,
    watch: Arc<Watch>,
}

/// What a stage and its [`Player`](crate::Player) know of its sleep and its metronome.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    pub(crate) stays_awake: AtomicBool,
    /// New devices listen to those that play, which have to go on for that.
    pub(crate) is_listened_to: AtomicBool,
    pub(crate) is_asleep: AtomicBool,
    pub(crate) has_metronome: AtomicBool,
    /// How long the first engine waits for a disk.
    pub(crate) waits: Waits,
}

/// An engine that is ready to take over.
pub(crate) struct Offer {
    pub(crate) sound: Sound,
    /// When, as the engine that is playing counts. `None` if the stage has to
    /// bring it that far itself.
    pub(crate) at: Option<RenderFrame>,
    /// How much later the new engine counts the same moment.
    pub(crate) shift: i64,
    pub(crate) remotes: Vec<Joining>,
    pub(crate) pace: Pace,
}

pub(crate) enum Returned {
    /// It came too late, and has to be warmed up further.
    Late(Offer),
    /// The song has stopped since, and this one had already played on. It goes
    /// back to be freed.
    GivenUp { _offer: Offer },
    /// It has given way to another.
    Retired(Leaving),
}

/// An engine that is giving way.
pub(crate) struct Leaving {
    sound: Sound,
    /// They go back with it to be freed.
    remotes: Vec<Joining>,
    /// When it began to, by its own count.
    pub(crate) at: RenderFrame,
    faded: u32,
    pace: Pace,
}

/// A device that works somewhere else, in an engine that takes over.
#[derive(Clone, Debug)]
pub(crate) struct Joining {
    turn: Turn,
    /// `None` if the engine that plays doesn't have it.
    shared: Option<Shared>,
    /// This engine asks it already.
    is_ours: bool,
}

/// Where a device is in two engines that both have it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shared {
    /// From a frame of its track to when the new engine gets there.
    pub(crate) reach: i64,
    /// How many frames of its track the new engine is further than the old one
    /// at the same moment. It is less than nothing if that is the other way
    /// round.
    pub(crate) further: i64,
}

impl Joining {
    pub(crate) const fn new(turn: Turn, shared: Option<Shared>) -> Self {
        Self {
            turn,
            shared,
            is_ours: shared.is_none(),
        }
    }

    pub(crate) const fn shared(&self) -> Option<Shared> {
        self.shared
    }

    /// Whether it is about the same device.
    pub(crate) fn is_about(&self, turn: &Turn) -> bool {
        self.turn.is_same(turn)
    }

    /// Where a device that both have ends for the new engine, until it asks for
    /// more itself.
    pub(crate) fn edge(&self) -> Option<i64> {
        let Shared { reach, .. } = self.shared.filter(|_| !self.is_ours)?;
        Some(self.turn.said_to().saturating_add(reach))
    }

    /// One that only the new engine has catches up with it from the start.
    pub(crate) fn warm_up(&self) {
        if self.shared.is_none() {
            self.turn.begin();
            self.turn.catch_up();
        }
    }

    fn take(&mut self) {
        if !std::mem::replace(&mut self.is_ours, true) {
            self.turn.take();
        }
    }
}

/// So many devices can do twice as much for a while, on top of everything else. With more
/// of them it is spread over a longer time.
const TWICE: usize = 64;

/// How two engines that share devices play side by side. A device only works
/// for the one that is further, and the other one reads what it said. So that
/// one has to play first.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pace {
    is_old_first: bool,
    /// How much more than the other one the new engine plays while it catches up, as a
    /// share of what is asked for: one part in so many.
    gently: usize,
    /// The longest stretch in which the first to play doesn't get past what the
    /// other one has asked for, if each is further with some device.
    stretch: usize,
}

impl Pace {
    pub(crate) fn of(remotes: &[Joining]) -> Self {
        let further = || {
            let shared = remotes.iter().filter_map(|remote| remote.shared);
            shared.map(|shared| shared.further)
        };
        let is_old_first = further().all(|further| further <= 0);
        // With less than the shortest, the new engine takes such a device too.
        // While it fades out, the old one then misses those few frames of it at
        // the end of every callback.
        let behind = further().filter(|&further| further <= -SHORTEST);
        let stretch = behind.map(i64::unsigned_abs).min();
        let stretch = stretch.filter(|_| !is_old_first);
        // It only has to do anything for those that it gets further with.
        let work = further().filter(|&further| further > 0).count();
        Self {
            is_old_first,
            gently: (work / TWICE).clamp(1, 8),
            stretch: stretch.map_or(usize::MAX, |stretch| {
                usize::try_from(stretch).unwrap_or(usize::MAX)
            }),
        }
    }
}

impl Offer {
    /// Play on towards a frame of its own, unheard, while the other engine plays
    /// `frames`. It does more than that, so that it gets there.
    fn catch_up(&mut self, to: i64, frames: usize, quiet: &mut [Frame]) {
        let next = self.sound.next().get();
        let frames = i64::try_from(frames).unwrap_or(i64::MAX);
        // Past the edge of a device it has to ask for enough for both, or the
        // other one would run out.
        let runs_out = |end: i64, edge: i64| end != to && end < edge.saturating_add(frames);
        let edges = || self.remotes.iter().filter_map(Joining::edge);
        let reach = |end: i64| {
            let mut end = to.min(end);
            while let Some(edge) = edges().find(|&edge| edge < end && runs_out(end, edge)) {
                end = edge;
            }
            end
        };
        // Up to there it only listens, which is quick. After that it has the work.
        let edge = edges().min().unwrap_or(next).max(next);
        let gently = i64::try_from(self.pace.gently).unwrap_or(1);
        let twice = next.saturating_add(frames.saturating_mul(2));
        let passes = edge.saturating_add(frames + (frames / gently).max(1));
        let mut end = reach(passes.min(twice));
        if end <= edge {
            end = reach(twice);
        }
        for remote in &mut self.remotes {
            if remote.edge().is_some_and(|edge| edge < end) {
                remote.take();
            }
        }
        if let Some(quiet) = usize::try_from(end - next)
            .ok()
            .and_then(|left| quiet.get_mut(..left))
            && !quiet.is_empty()
        {
            self.sound.play(quiet);
        }
        if self.sound.next().get() == to {
            self.at = to.checked_sub(self.shift).map(RenderFrame::new);
        }
    }
}

impl fmt::Debug for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stage")
            .field("sound", &self.sound)
            .finish_non_exhaustive()
    }
}

impl Stage {
    pub(crate) fn new(
        sound: Sound,
        remotes: Vec<Joining>,
        longest: u32,
        (offers, returns): (handover::Receiver<Offer, 1>, handover::Sender<Returned, 2>),
        (metronome, watch): (Metronome, Arc<Watch>),
    ) -> Self {
        Self {
            sound,
            remotes,
            is_new: true,
            offers,
            returns,
            coming: None,
            leaving: None,
            back: None,
            asked: Instant::now(),
            callback: 0,
            old: vec![[0.0; 2]; longest as usize].into(),
            played: 0,
            sleeps: None,
            slept: 0,
            metronome,
            watch,
        }
    }

    /// Get ready for the next buffer of this many frames. Returns which frame of
    /// its own that begins with, counted from the first that it played. One that
    /// sleeps through it stands still, so for it the buffer ends where it goes on.
    pub fn arrive(&mut self, frames: usize) -> i64 {
        if self.is_asleep() {
            let frames = i64::try_from(frames).unwrap_or(i64::MAX);
            self.played.saturating_sub(frames)
        } else {
            self.played
        }
    }

    /// Whether it sleeps through the next buffer. It stays decided until then.
    pub fn is_asleep(&mut self) -> bool {
        if let Some(sleeps) = self.sleeps {
            return sleeps;
        }
        self.settle();
        let is_busy = self.coming.is_some() || self.leaving.is_some() || self.back.is_some();
        let is_needed = &self.watch.is_listened_to;
        let stays_awake = is_busy || is_needed.load(Relaxed);
        let stays_awake = stays_awake || self.watch.stays_awake.load(Relaxed);
        let sleeps = !stays_awake && self.sound.is_quiet();
        self.watch.is_asleep.store(sleeps, Relaxed);
        self.sleeps = Some(sleeps);
        sleeps
    }

    /// Fill `out` with what comes next, whatever its length.
    pub fn play(&mut self, out: &mut [Frame]) {
        self.play_in(out, out.len(), Instant::now());
    }

    /// One piece of a request. Even a plugin entering halfway
    /// through it shares the original deadline.
    pub fn play_in(&mut self, out: &mut [Frame], whole: usize, began: Instant) {
        self.asked = began;
        self.callback = u32::try_from(whole)
            .unwrap_or(u32::MAX)
            .clamp(1, u32::MAX - 1);
        let frames = i64::try_from(out.len()).unwrap_or(i64::MAX);
        let is_asleep = self.is_asleep();
        self.sleeps = None;
        if is_asleep {
            self.slept = self.slept.saturating_add(frames);
            out.fill([0.0; 2]);
            return;
        }
        let slept = std::mem::take(&mut self.slept);
        if slept > 0 {
            for remote in &self.remotes {
                remote.turn.sleep(slept);
            }
        }
        self.played = self.played.saturating_add(frames);
        self.play_on(out);
    }

    fn play_on(&mut self, mut out: &mut [Frame]) {
        let coming = self.coming.iter().flat_map(|offer| &offer.remotes);
        let leaving = self.leaving.iter().flat_map(|old| &old.remotes);
        for remote in self.remotes.iter().chain(coming).chain(leaving) {
            remote.turn.hurry(self.callback, self.asked);
        }
        if std::mem::take(&mut self.is_new) {
            self.watch.waits.set(Patience::None);
            for remote in &self.remotes {
                remote.turn.begin();
            }
        }
        while !out.is_empty() {
            self.settle();
            let mut frames = out.len().min(self.old.len());
            if let Some(leaving) = &self.leaving {
                let left = (FADE - leaving.faded) as usize;
                frames = frames.min(left).min(leaving.pace.stretch);
            } else if let Some(offer) = &self.coming {
                frames = frames.min(match offer.at {
                    Some(at) => {
                        let left = at.get() - self.sound.next().get();
                        usize::try_from(left).unwrap_or(1)
                    }
                    None => (self.old.len() / 2).min(offer.pace.stretch),
                });
            }
            let (part, rest) = out.split_at_mut(frames);
            self.play_part(part);
            out = rest;
        }
        self.settle();
    }

    fn play_part(&mut self, part: &mut [Frame]) {
        let frames = part.len();
        if let Some(leaving) = &mut self.leaving {
            let old = &mut self.old[..frames];
            if leaving.pace.is_old_first {
                leaving.sound.play(old);
                self.sound.play(part);
            } else {
                self.sound.play(part);
                leaving.sound.play(old);
            }
            leaving.fade(part, old);
        } else if let Some(offer) = self.coming.as_mut().filter(|offer| offer.at.is_none()) {
            if offer.pace.is_old_first {
                self.sound.play(part);
                let to = self.sound.next().get().saturating_add(offer.shift);
                offer.catch_up(to, frames, &mut self.old);
            } else {
                let end = i64::try_from(frames).unwrap_or(i64::MAX);
                let end = self.sound.next().get().saturating_add(end);
                offer.catch_up(end.saturating_add(offer.shift), frames, &mut self.old);
                self.sound.play(part);
            }
        } else {
            self.sound.play(part);
        }
        // While one engine gives way to another they count the same beats, and this goes
        // by the new one. A click that has begun is heard to its end, whoever comes in.
        let is_on = self.watch.has_metronome.load(Relaxed);
        let beats = self.sound.beats().filter(|_| is_on);
        self.metronome.play(part, beats);
    }

    /// Whatever has to happen between two frames.
    fn settle(&mut self) {
        let is_gone = |leaving: &mut Leaving| leaving.faded >= FADE;
        if self.back.is_none()
            && let Some(leaving) = self.leaving.take_if(is_gone)
        {
            self.back = Some(Returned::Retired(leaving));
            // Nobody else needs them any more.
            for remote in &mut self.remotes {
                remote.take();
            }
        }
        if self.back.is_none() && self.sound.has_stopped() {
            // The next change is made at rest.
            let coming = self.coming.take_if(|offer| offer.sound.rolls());
            if let Some(offer) = coming {
                for remote in &self.remotes {
                    // It may have begun to ask some of them itself.
                    remote.turn.take();
                }
                self.back = Some(Returned::GivenUp { _offer: offer });
            }
        }
        if let Some(back) = self.back.take()
            && let Err(TrySendError::Full(back) | TrySendError::Disconnected(back)) =
                self.returns.try_send(back)
        {
            self.back = Some(back);
        }
        if self.leaving.is_some() || self.back.is_some() {
            return;
        }
        if self.coming.is_none() {
            self.coming = self.offers.try_recv().ok();
            let rolls = |offer: &Offer| offer.sound.rolls();
            if self.sound.has_stopped() && self.coming.as_ref().is_some_and(rolls) {
                // It is given back the next time.
                return;
            }
            for remote in self.coming.iter().flat_map(|offer| &offer.remotes) {
                remote.turn.hurry(self.callback, self.asked);
            }
        }
        let next = self.sound.next();
        let is_due = |offer: &mut Offer| offer.at.is_some_and(|at| at <= next);
        let Some(offer) = self.coming.take_if(is_due) else {
            return;
        };
        if offer.at == Some(next) {
            self.leaving = Some(Leaving {
                sound: std::mem::replace(&mut self.sound, offer.sound),
                remotes: std::mem::replace(&mut self.remotes, offer.remotes),
                at: next,
                faded: 0,
                pace: offer.pace,
            });
        } else {
            self.back = Some(Returned::Late(offer));
        }
    }
}

impl Leaving {
    /// What is heard goes a little further from the old engine to the new one.
    fn fade(&mut self, new: &mut [Frame], old: &[Frame]) {
        for (new, old) in new.iter_mut().zip(old) {
            self.faded += 1;
            let share = f32::from(u16::try_from(self.faded).unwrap_or(u16::MAX));
            let share = share / f32::from(u16::try_from(FADE).unwrap_or(u16::MAX));
            for (new, old) in new.iter_mut().zip(old) {
                *new = *old + (*new - *old) * share;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        collections::HashMap,
        sync::{Arc, LazyLock, Mutex},
        time::Duration,
    };

    use engine::{Outside, Piece, Remote, Told};
    use project::{Clip, Device, Id, Note, Placement, Project, Track};
    use serde_json::json;
    use timing::{Latency, Quarters};

    use super::*;
    use crate::{Player, Setup, build_with};

    /// Says what it hears.
    #[derive(Debug, Default)]
    struct Same(Mutex<HashMap<u32, Vec<Frame>>>);

    impl Remote for Same {
        fn latency(&self) -> Latency {
            Latency::ZERO
        }

        fn ask(&self, piece: &Piece, heard: &[Frame], _: &[Told]) -> Option<u32> {
            let ticket = u32::try_from(piece.steady).ok()?;
            self.0.lock().unwrap().insert(ticket, heard.to_vec());
            Some(ticket)
        }

        fn answer(&self, ticket: u32, out: &mut [Frame], _: Duration) -> bool {
            let said = self.0.lock().unwrap().remove(&ticket);
            out.copy_from_slice(&said.expect("it was asked for"));
            true
        }
    }

    /// The same track in every version of the song.
    static TRACK: LazyLock<Id> = LazyLock::new(Id::new);

    /// A bass that plays all the time, through a device and then some latency.
    fn project(then: u32) -> Project {
        let device = |kind: &str, settings: serde_json::Value| {
            Device::new(kind, settings.as_object().cloned().unwrap_or_default())
        };
        let beats = |beats| Quarters::new(beats, 1).unwrap();
        let note = Note {
            at: Quarters::ZERO,
            length: beats(64),
            key: 40,
            ..Note::default()
        };
        let placement = Placement {
            clip: 0,
            at: Quarters::ZERO,
            length: beats(64),
            offset: Quarters::ZERO,
            ..Placement::default()
        };
        Project {
            clips: vec![Clip {
                length: beats(64),
                notes: vec![note],
                ..Clip::default()
            }]
            .into(),
            tracks: vec![Track {
                id: *TRACK,
                placements: vec![placement],
                devices: vec![
                    device("bass", json!({})),
                    device("plugin", json!({})),
                    device("lookahead", json!({ "frames": then })),
                ],
                ..Track::default()
            }]
            .into(),
            ..Project::default()
        }
    }

    /// The sound card doesn't wait while an engine is on its way over.
    #[test]
    fn an_engine_that_is_offered_catches_up_with_what_was_played_meanwhile() {
        let play = |changes: bool, held_up: usize| {
            let outside = Arc::new(Outside::new(Arc::<Same>::default(), 1 << 17));
            let rig = |then| {
                let find = |_: usize, _: usize| Some(Arc::clone(&outside));
                build_with(&project(then), 48_000, &find).unwrap().rig
            };
            let song = project(0).song(48_000).unwrap();
            let setup = Setup {
                ahead: 12_000,
                ..Setup::default()
            };
            let (mut player, mut stage) = Player::live(song, rig(0), setup).unwrap();
            let mut heard = vec![[0.0; 2]; 60_000];
            // Not every sound card always asks for equally much.
            let mut left = &mut heard[..];
            let sizes = [200, 130, 90].into_iter().cycle();
            let (mut held, mut most) = (None, 0);
            for (n, size) in sizes.enumerate().take(420) {
                let (block, rest) = left.split_at_mut(size);
                left = rest;
                if changes && n == 50 {
                    player.change(rig(1_700)).unwrap();
                }
                player.keep_up().unwrap();
                if held.is_none() {
                    held = stage.offers.try_recv().ok().map(|offer| (n, offer));
                }
                if let Some((_, offer)) = held.take_if(|(since, _)| n >= *since + held_up) {
                    stage.coming = Some(offer);
                }
                let before = stage.coming.as_ref().map(|offer| offer.sound.next().get());
                stage.play(block);
                let after = stage.coming.as_ref().map(|offer| offer.sound.next().get());
                most = most.max(
                    before
                        .zip(after)
                        .map_or(0, |(before, after)| after - before),
                );
            }
            player.keep_up().unwrap();
            assert_eq!(player.changed_at().is_some(), changes);
            assert!(!player.is_changing());
            assert_eq!(left.len(), 1_200);
            (heard, most)
        };
        let (expected, _) = play(false, 0);
        for held_up in 0..8 {
            let (heard, most) = play(true, held_up);
            let wrong = heard.iter().zip(&expected).position(|(heard, expected)| {
                heard.map(f32::to_bits) != expected.map(f32::to_bits)
            });
            assert_eq!(wrong, None, "held up for {held_up} callbacks");
            assert!((1..=400).contains(&most), "{most} at once is too many");
        }
    }
}
