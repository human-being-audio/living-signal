//! What is open for as long as a project is, whatever is on.

use std::{
    collections::VecDeque,
    fmt,
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, TrySendError},
    },
    time::{Duration, Instant},
};

use headless::{Player, handover};

use crate::{
    Sounds,
    clock::Clock,
    controller::Waker,
    keeper::Keep,
    show::{Ask, Begin, End, Reply, Run, Told},
    sounds::{Act, Tap},
};

/// How many steps the sound gets to fade once it has been asked to. A sound card
/// that has gone away never does.
const PATIENCE: u32 = 50;

/// How long a sound card can ask for nothing at rest before it is given up, and
/// how long it may take to start.
const STALLED: Duration = Duration::from_secs(2);
const STARTING: Duration = Duration::from_secs(20);

/// How long it waits for something to do while everything sleeps, and after how
/// many steps of that.
const DOZE: Duration = Duration::from_millis(100);
const SETTLES: u32 = 50;

/// A project that can be heard, on a thread of its own so that nothing on screen
/// can hold it up. What is on in it is a song that is played, or the devices of
/// one that is stopped.
pub struct Show {
    on: Option<Run>,
    /// The stage of that, while the one before it is still on its way out.
    ready: Option<Act>,
    acts: handover::Sender<Act, 1>,
    /// Players whose stages the audio thread may still have, oldest first.
    leaving: VecDeque<Player>,
    returned: handover::Receiver<Act, 2>,
    asks: Receiver<Ask>,
    /// One that came while there was nothing to do.
    first: Option<Ask>,
    replies: Sender<Reply>,
    told: Arc<Mutex<Told>>,
    tap: Arc<Tap>,
    keeper: Option<Sender<Keep>>,
    waker: Waker,
    stays_awake: bool,
    is_asleep: bool,
    /// Steps since it was asked to end.
    ending: Option<u32>,
    /// Steps since there was anything to do.
    idle: u32,
    /// How often the sound card had asked for more, and since when it hasn't.
    asked: (u32, Instant),
}

impl fmt::Debug for Show {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Show")
            .field("on", &self.on)
            .finish_non_exhaustive()
    }
}

impl Show {
    pub(crate) fn new(
        (asks, replies): (Receiver<Ask>, Sender<Reply>),
        told: Arc<Mutex<Told>>,
        keeper: Option<Sender<Keep>>,
        waker: Waker,
    ) -> (Self, Sounds) {
        let tap = Arc::<Tap>::default();
        // One is on its way at a time, and one is on its way back.
        let ((acts, coming), (returns, returned)) =
            (handover::channel::<_, 1>(), handover::channel::<_, 2>());
        let sounds = Sounds::new(coming, returns, Arc::clone(&tap));
        let show = Self {
            on: None,
            ready: None,
            acts,
            leaving: VecDeque::new(),
            returned,
            asks,
            first: None,
            replies,
            told,
            tap,
            keeper,
            waker,
            stays_awake: false,
            is_asleep: true,
            ending: None,
            idle: 0,
            asked: (0, Instant::now()),
        };
        (show, sounds)
    }

    /// Wait for something to do, but no longer than this, or longer if nothing can
    /// be heard and nobody does anything.
    pub fn rest(&mut self, time: Duration) {
        let time = if self.idle > SETTLES {
            time.max(DOZE)
        } else {
            time
        };
        self.first = match self.asks.recv_timeout(time) {
            Ok(ask) => Some(ask),
            Err(RecvTimeoutError::Timeout) => None,
            // Nobody will ask for anything again, so there is nothing to wait for
            // and it has to end.
            Err(RecvTimeoutError::Disconnected) => Some(Ask::End),
        };
    }

    /// Do whatever is due. Call it every few milliseconds until it returns
    /// `false`, and then let go of the sound card.
    #[must_use]
    pub fn step(&mut self) -> bool {
        self.idle = self.idle.saturating_add(1);
        let mut is_asked = false;
        while let Some(ask) = self.next_ask() {
            is_asked = true;
            self.answer(ask);
        }
        while self.returned.try_recv().is_ok() {
            // Both halves are freed here, where it may take a while.
            self.leaving.pop_front();
        }
        if let Some(steps) = &mut self.ending {
            *steps += 1;
            if *steps > PATIENCE || self.tap.is_closed() {
                self.over(None);
                return false;
            }
        }
        if let Some(Err(why)) = self.on.as_mut().map(Run::keep_up) {
            self.reply(Reply::Refused(why));
            self.over(None);
            return false;
        }
        // By now the first notes are there, before anyone asks for them.
        self.hand_over();
        let is_asleep = self.on.as_ref().is_none_or(Run::is_asleep);
        if is_asked || !is_asleep {
            self.idle = 0;
        }
        let rolls = self.on.as_ref().is_some_and(Run::rolls);
        if std::mem::replace(&mut self.is_asleep, is_asleep) && !is_asleep && !rolls {
            // There is something to draw, and nobody has asked for it to be drawn.
            self.waker.wake();
        }
        if !is_asked && self.is_given_up() {
            self.over(None);
            return false;
        }
        true
    }

    fn next_ask(&mut self) -> Option<Ask> {
        let first = self.first.take();
        first.or_else(|| match self.asks.try_recv() {
            Ok(ask) => Some(ask),
            Err(TryRecvError::Disconnected) if self.ending.is_none() => Some(Ask::End),
            Err(TryRecvError::Empty | TryRecvError::Disconnected) => None,
        })
    }

    /// End at once, because the sound card can't go on.
    pub fn fail(&mut self, why: String) {
        self.over(Some(why));
    }

    fn over(&mut self, why: Option<String>) {
        let run = self.on.as_mut().filter(|on| on.rolls());
        let (number, left) = run.map_or((0, None), |on| (on.number, on.stop()));
        self.reply(Reply::Ended(End {
            run: number,
            left,
            why,
            was_heard: self.tap.asked() > 0,
        }));
    }

    /// Whether the sound card is gone without a word. Nobody misses it at rest,
    /// and the next one who wants to be heard opens another.
    fn is_given_up(&mut self) -> bool {
        let (asked, rolls) = (self.tap.asked(), self.on.as_ref().is_some_and(Run::rolls));
        if self.asked.0 != asked || rolls {
            self.asked = (asked, Instant::now());
        }
        let longest = if asked == 0 { STARTING } else { STALLED };
        let is_gone = Arc::strong_count(&self.tap) == 1;
        let is_closing = rolls || self.ending.is_some();
        !is_closing && (is_gone || self.asked.1.elapsed() > longest)
    }

    fn answer(&mut self, ask: Ask) {
        match ask {
            Ask::Play(begin) | Ask::Rest(begin) => {
                self.stop();
                self.begin(*begin);
            }
            Ask::Stop => self.stop(),
            Ask::StayAwake(stays_awake) => {
                self.stays_awake = stays_awake;
                if let Some(on) = &self.on {
                    on.stay_awake(stays_awake);
                }
            }
            Ask::End if self.ending.is_none() => {
                self.stop();
                self.ending = Some(0);
                self.tap.close();
            }
            Ask::End => {}
            ask => {
                // Remember it for the next run as well as the current one.
                if let Ask::KeepIn(line) = &ask {
                    self.keeper = Some(line.clone());
                }
                if let Some(on) = &mut self.on {
                    on.answer(ask);
                }
            }
        }
    }

    fn stop(&mut self) {
        if let Some(on) = self.on.as_mut().filter(|on| on.rolls()) {
            let (run, left) = (on.number, on.stop());
            self.reply(Reply::Stopped(run, left));
        }
    }

    /// Put something else on. It is set up here, and the audio thread takes it once
    /// it has let go of what is on.
    fn begin(&mut self, begin: Begin) {
        let Begin {
            song,
            rig,
            setup,
            scenes,
            pads,
            pages,
            looping,
            knobs,
            write,
            touch,
            first,
            run,
            metronome,
        } = begin;
        let made = if run == 0 {
            Player::at_rest(&song, rig, setup)
        } else {
            Player::live(song, rig, setup)
        };
        let (player, stage) = match made {
            Ok(made) => made,
            Err(error) => {
                self.reply(Reply::Refused(error.to_string()));
                if run != 0 {
                    self.reply(Reply::Stopped(run, None));
                }
                return;
            }
        };
        player.stay_awake(self.stays_awake);
        player.metronome(metronome);
        let clock = Arc::new(Clock::new());
        let both = (self.replies.clone(), Arc::clone(&self.told));
        let act = Act {
            stage,
            clock: Arc::clone(&clock),
        };
        let what = (run, player, clock);
        let mut new = Run::new(
            what,
            (scenes, pads, knobs, looping),
            pages,
            both,
            self.keeper.clone(),
        );
        new.set_editors(touch);
        for (control, value) in write {
            new.answer(Ask::Do(crate::Gesture::Turn { control, value }));
        }
        if let Some(first) = first {
            new.answer(Ask::Do(first));
        }
        let before = self.on.replace(new);
        // One that never got to the audio thread is freed at once.
        if self.ready.replace(act).is_none() {
            self.leaving.extend(before.map(Run::retire));
        }
    }

    /// Give what is on to the audio thread, if there is room.
    fn hand_over(&mut self) {
        if let Some(act) = self.ready.take()
            && let Err(TrySendError::Full(act) | TrySendError::Disconnected(act)) =
                self.acts.try_send(act)
        {
            self.ready = Some(act);
        }
    }

    fn reply(&self, reply: Reply) {
        // If nobody is listening any more, nobody needs to know.
        let _nobody_listening = self.replies.send(reply);
    }
}
