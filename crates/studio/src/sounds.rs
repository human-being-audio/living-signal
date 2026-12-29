//! The end that makes sound. It goes on for as long as a project is open,
//! whatever is played through it.

use std::{
    sync::{
        Arc,
        atomic::{AtomicU8, AtomicU32, Ordering},
        mpsc::TrySendError,
    },
    time::Instant,
};

use headless::{Callback, FADE, Frame, Stage, handover};

use crate::clock::Clock;

/// A stage on its way to the audio thread or back, with the clock that it tells
/// which of its frames is heard.
#[derive(Debug)]
pub(crate) struct Act {
    pub(crate) stage: Stage,
    pub(crate) clock: Arc<Clock>,
}

/// Whether the sound is being let go.
#[derive(Debug, Default)]
pub(crate) struct Tap {
    state: AtomicU8,
    /// How often the sound card has asked for more.
    asked: AtomicU32,
}

impl Tap {
    const OPEN: u8 = 0;
    const CLOSING: u8 = 1;
    const CLOSED: u8 = 2;

    pub(crate) fn close(&self) {
        self.state.store(Self::CLOSING, Ordering::Relaxed);
    }

    pub(crate) fn is_closed(&self) -> bool {
        self.state.load(Ordering::Relaxed) == Self::CLOSED
    }

    pub(crate) fn asked(&self) -> u32 {
        self.asked.load(Ordering::Relaxed)
    }
}

/// Something that is let go, and is silent after that.
#[derive(Debug, Default)]
struct Fade(u32);

impl Fade {
    const fn left(&self) -> u32 {
        FADE - self.0
    }

    fn apply(&mut self, out: &mut [Frame]) {
        let whole = f32::from(u16::try_from(FADE).unwrap_or(u16::MAX));
        for frame in out {
            let left = u16::try_from(self.left()).unwrap_or(0);
            let share = f32::from(left) / whole;
            *frame = frame.map(|side| side * share);
            self.0 = (self.0 + 1).min(FADE);
        }
    }
}

/// The end of a show that makes sound. It belongs on the audio thread, where it
/// never allocates, locks or waits.
#[derive(Debug)]
pub struct Sounds {
    on: Option<Act>,
    /// What comes after it. The two never play side by side, because a plugin has
    /// only one state.
    next: Option<Act>,
    giving_way: Fade,
    acts: handover::Receiver<Act, 1>,
    /// Those that are over. Freeing one here could make the audio thread wait.
    returns: handover::Sender<Act, 2>,
    /// On its way back, if there was no room for it yet.
    back: Option<Act>,
    tap: Arc<Tap>,
    ending: Fade,
    monitor: Option<(u32, Arc<Callback>)>,
    pub(crate) audition: Option<crate::studio::Speaker>,
}

impl Sounds {
    pub(crate) fn new(
        acts: handover::Receiver<Act, 1>,
        returns: handover::Sender<Act, 2>,
        tap: Arc<Tap>,
    ) -> Self {
        Self {
            on: None,
            next: None,
            giving_way: Fade::default(),
            acts,
            returns,
            back: None,
            tap,
            ending: Fade::default(),
            monitor: None,
            audition: None,
        }
    }

    pub(crate) fn monitor(&mut self, rate: u32, callback: Arc<Callback>) {
        self.monitor = Some((rate, callback));
    }

    /// Fill `out` with what comes next, whatever its length. The first of it is heard at
    /// `heard`, in nanoseconds of the clock that inputs go by, or 0 if that isn't known.
    pub fn fill(&mut self, out: &mut [Frame], heard: u64) {
        self.fill_part(out, heard, Instant::now(), out.len(), 0);
    }

    /// The host can split a request for more than one block. All
    /// its pieces refer to the first frame and time of that request.
    pub fn fill_part(
        &mut self,
        out: &mut [Frame],
        heard: u64,
        now: Instant,
        whole: usize,
        offset: usize,
    ) {
        if offset == 0 {
            self.tap.asked.fetch_add(1, Ordering::Relaxed);
        }
        self.take_in();
        let old = self.gives_way().min(out.len());
        let (before, after) = out.split_at_mut(old);
        play(
            &mut self.on,
            before,
            (offset, whole),
            (now, heard),
            self.monitor.as_ref(),
        );
        self.giving_way.apply(before);
        if self.next.is_some() && self.gives_way() == 0 {
            self.back = self.on.take();
            self.on = self.next.take();
            self.giving_way = Fade::default();
        }
        play(
            &mut self.on,
            after,
            (offset.saturating_add(old), whole),
            (now, heard),
            self.monitor.as_ref(),
        );
        if let Some(audition) = &mut self.audition {
            audition.mix(out);
        }
        if self.tap.state.load(Ordering::Relaxed) == Tap::OPEN {
            return;
        }
        self.ending.apply(out);
        if self.ending.left() == 0 {
            self.tap.state.store(Tap::CLOSED, Ordering::Relaxed);
        }
    }

    /// Get the next one, once there is room for the one before it to go back.
    fn take_in(&mut self) {
        if let Some(back) = self.back.take()
            && let Err(TrySendError::Full(back) | TrySendError::Disconnected(back)) =
                self.returns.try_send(back)
        {
            self.back = Some(back);
        }
        if self.next.is_none() && self.back.is_none() {
            self.next = self.acts.try_recv().ok();
        }
    }

    /// For how many frames what plays now is still heard, if something else is to
    /// come. A stage that sleeps has nothing to let go.
    fn gives_way(&mut self) -> usize {
        let on = self.on.as_mut().filter(|_| self.next.is_some());
        let sounds = on.is_some_and(|on| !on.stage.is_asleep());
        if sounds {
            self.giving_way.left() as usize
        } else {
            0
        }
    }
}

/// Play a part of a buffer. It begins some frames into the whole.
fn play(
    act: &mut Option<Act>,
    out: &mut [Frame],
    (into, whole): (usize, usize),
    (now, heard): (Instant, u64),
    monitor: Option<&(u32, Arc<Callback>)>,
) {
    if out.is_empty() {
        return;
    }
    let Some(act) = act else {
        out.fill([0.0; 2]);
        return;
    };
    if let Some((rate, callback)) = monitor {
        // The stage taking over can start part way through this request.
        // Zero means the sound card has no timestamp.
        callback.tell(at_frame(heard, into, *rate), out.len());
    }
    let into = i64::try_from(into).unwrap_or(i64::MAX);
    let first = act.stage.arrive(out.len()).saturating_sub(into);
    let count = u32::try_from(whole).unwrap_or(u32::MAX);
    act.clock.tell(first, count, now, heard);
    act.stage.play_in(out, whole, now);
}

fn at_frame(heard: u64, into: usize, rate: u32) -> u64 {
    if heard == 0 {
        return 0;
    }
    let offset = (into as u64).saturating_mul(1_000_000_000) / u64::from(rate.max(1));
    heard.saturating_add(offset)
}

#[cfg(test)]
mod tests {

    use headless::{Player, Setup, build};
    use project::{Device, Project, Settings, Track};
    use timing::Quarters;

    use super::*;

    const RATE: u32 = 48_000;

    fn act() -> (Player, Act) {
        let device = Device::new("kick", Settings::new());
        let project = Project {
            speed: Quarters::whole(120),
            tracks: vec![Track {
                devices: vec![device],
                ..Track::default()
            }]
            .into(),
            ..Project::default()
        };
        let rig = build(&project, RATE).expect("it can be built").rig;
        let song = project.song(RATE).expect("a valid song");
        let live = Player::live(song, rig, Setup::default());
        let (player, stage) = live.expect("it fits");
        let clock = Arc::new(Clock::new());
        (player, Act { stage, clock })
    }

    /// Whoever presses a key in that buffer has to know when it began.
    #[test]
    fn a_clock_knows_that_its_stage_began_in_the_middle_of_a_buffer() {
        let ((mut acts, coming), (returns, mut returned)) =
            (handover::channel::<_, 1>(), handover::channel::<_, 2>());
        let mut sounds = Sounds::new(coming, returns, Arc::default());
        let (_one, first) = act();
        acts.try_send(first).expect("there is room");
        sounds.fill(&mut [[0.0; 2]; 480], 0);
        let (_other, second) = act();
        let clock = Arc::clone(&second.clock);
        acts.try_send(second).expect("there is room");
        assert_eq!(clock.at(Instant::now(), RATE), None, "it isn't on yet");
        let before = Instant::now();
        sounds.fill(&mut [[0.0; 2]; 480], 0);
        let after = Instant::now();
        // The first gives way over 256 frames of that.
        let at = |when| clock.at(when, RATE).expect("it is on").sound;
        assert!(at(before) <= -256 && at(after) >= -256);
        assert_eq!(std::iter::from_fn(|| returned.try_recv().ok()).count(), 0);
        let next = Instant::now();
        sounds.fill(&mut [[0.0; 2]; 480], 0);
        assert!(at(next) <= 224, "that is what was left");
        assert_eq!(
            std::iter::from_fn(|| returned.try_recv().ok()).count(),
            1,
            "the first one is over"
        );
    }

    #[test]
    fn a_new_stage_inside_the_second_piece_keeps_the_whole_request() {
        let ((mut acts, coming), (returns, _returned)) =
            (handover::channel::<_, 1>(), handover::channel::<_, 2>());
        let mut sounds = Sounds::new(coming, returns, Arc::default());
        let (_one, first) = act();
        let (_other, second) = act();
        let clock = Arc::clone(&second.clock);
        let began = Instant::now();
        acts.try_send(first).unwrap();
        sounds.fill_part(&mut [[0.0; 2]; 1024], 77, began, 2400, 0);
        acts.try_send(second).unwrap();
        for (at, size) in [(1024, 1024), (2048, 352)] {
            sounds.fill_part(&mut vec![[0.0; 2]; size], 77, began, 2400, at);
            // It comes in 256 frames after the first piece.
            assert_eq!(clock.heard(), Some((-1_280, 77)));
            let press = began + std::time::Duration::from_millis(40);
            let when = clock.at(press, RATE).unwrap();
            assert_eq!((when.sound, when.margin), (640, 2_496));
        }
        assert_eq!(sounds.tap.asked(), 1);
        assert_eq!(at_frame(0, 2_048, RATE), 0);
        assert_eq!(at_frame(77, 3_072, RATE), 64_000_077);
    }

    #[test]
    fn a_full_or_disconnected_return_keeps_every_stage_alive() {
        let (mut acts, coming) = handover::channel();
        let (returns, mut returned) = handover::channel();
        let mut sounds = Sounds::new(coming, returns, Arc::default());
        let mut players = Vec::new();
        let mut clocks = Vec::new();
        for _ in 0..5 {
            let (player, next) = act();
            players.push(player);
            clocks.push(Arc::downgrade(&next.clock));
            acts.try_send(next).unwrap();
            sounds.fill(&mut [[0.0; 2]; 480], 0);
        }
        // Two are waiting for the owner. The third is still in the callback.
        // The fourth keeps playing until the fifth has somewhere to go.
        let still = |act: &Option<Act>, n: usize| {
            Arc::downgrade(&act.as_ref().unwrap().clock).ptr_eq(&clocks[n])
        };
        assert!(still(&sounds.on, 3));
        assert!(still(&sounds.back, 2));
        assert!(clocks.iter().all(|c| c.upgrade().is_some()));
        let retired = returned.try_recv().unwrap();
        assert!(Arc::downgrade(&retired.clock).ptr_eq(&clocks[0]));
        drop(retired);
        assert!(clocks[0].upgrade().is_none());
        sounds.fill(&mut [[0.0; 2]; 480], 0);
        assert!(still(&sounds.on, 4));
        assert!(still(&sounds.back, 3));
        drop(returned);
        drop(acts);
        for _ in 0..4 {
            sounds.fill(&mut [[0.0; 2]; 480], 0);
            assert!(still(&sounds.back, 3));
            assert!(clocks[1..].iter().all(|c| c.upgrade().is_some()));
        }
        drop(sounds);
        assert!(clocks.iter().all(|c| c.upgrade().is_none()));
    }
}
