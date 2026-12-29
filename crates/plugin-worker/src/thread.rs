//! The thread on which a plugin makes sound.

use std::{
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{Receiver, Sender, TryRecvError},
    },
    time::{Duration, Instant},
};

use engine::Piece;
use plugins::{Block, Job, LONGEST, Work};

use crate::plugin::{Sound, silence};

/// How long to wait for something to do before looking for anything else.
const PAUSE: Duration = Duration::from_millis(5);

/// How long nobody has asked for anything when nobody hears it any more. No sound
/// card asks this seldom.
const STOPPED: Duration = Duration::from_millis(300);

/// How long both threads wait at a time once that is so and nobody looks either.
/// Whoever wants something wakes them at once.
pub(crate) const DOZE: Duration = Duration::from_millis(50);

/// What the two threads know of each other.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    /// There is a window.
    pub(crate) is_shown: AtomicBool,
    pub(crate) closed: AtomicBool,
    /// Nobody has asked for sound for a while.
    pub(crate) dozes: AtomicBool,
}

/// Keeps a plugin going on silence that nobody hears, while the song is stopped
/// and somebody looks at its window. Meters fall then, and some plugins would
/// complain.
struct Vigil {
    rate: f64,
    /// Up to when it has been kept going.
    until: Instant,
    /// The frame that comes next, as the plugin counts.
    steady: u64,
}

impl Vigil {
    /// It has been asked for this, so nobody has to keep it going for a while.
    fn put_off(&mut self, job: Job) {
        self.until = Instant::now() + STOPPED;
        self.steady = job.piece.steady.saturating_add(job.frames as u64);
    }

    fn keep<S: Sound>(&mut self, playing: &mut S, block: &mut Block) {
        let missing = Instant::now().saturating_duration_since(self.until);
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "it is never less than none, and too much is cut off"
        )]
        let frames = ((missing.as_secs_f64() * self.rate) as usize).min(LONGEST);
        if frames == 0 {
            return;
        }
        self.until = Instant::now();
        block.told.clear();
        block.edits.clear();
        for side in block
            .heard
            .iter_mut()
            .chain(block.keys.iter_mut().flatten())
        {
            side[..frames].fill(0.0);
        }
        let piece = Piece {
            steady: self.steady,
            speed: 120.0,
            ..Piece::default()
        };
        self.steady = self.steady.saturating_add(frames as u64);
        playing.play(Job { frames, piece }, block);
    }
}

/// What the main thread wants of this one.
pub(crate) enum Turn<S> {
    /// Let this one play.
    Take(Box<S>),
    /// Hand it back between blocks, with its voices still sounding.
    Pause,
    /// Stop processing and hand it back for deactivation.
    Stop,
    /// The paused processor can no longer be used. Stop it here too.
    Retire(Box<S>),
}

/// Do whatever there is to do, until nobody wants it any more. Without a plugin
/// it is silence, so that nobody waits for it. An export does wait while a plugin is
/// started again, because that silence would be in the file.
pub(crate) fn run<S: Sound>(
    mut work: Work,
    mut block: Block,
    (rate, offline, watch): (u32, bool, &Watch),
    turns: &Receiver<Turn<S>>,
    back: &Sender<Option<Box<S>>>,
) {
    // Without this it can still be in time, only less surely.
    let _in_a_hurry = plugins::hurry(Duration::from_millis(5));
    let mut playing: Option<Box<S>> = None;
    let mut vigil = Vigil {
        rate: rate.into(),
        until: Instant::now(),
        steady: 0,
    };
    let mut asked = Instant::now();
    loop {
        let dozes = asked.elapsed() > STOPPED && !watch.is_shown.load(Relaxed);
        watch.dozes.store(dozes, Relaxed);
        let job = work.next(&mut block, if dozes { DOZE } else { PAUSE });
        // Whatever was said before it was asked for has to be in place by now.
        loop {
            let turn = if offline && job.is_some() && playing.is_none() {
                turns.recv().map_err(|_| TryRecvError::Disconnected)
            } else {
                turns.try_recv()
            };
            match turn {
                Ok(Turn::Take(mut next)) => {
                    next.arrive();
                    playing = Some(next);
                }
                Ok(Turn::Retire(mut old)) => {
                    old.rest();
                    if back.send(Some(old)).is_err() {
                        return;
                    }
                }
                Ok(ask @ (Turn::Pause | Turn::Stop)) => {
                    if matches!(ask, Turn::Stop)
                        && let Some(playing) = &mut playing
                    {
                        playing.rest();
                    }
                    if back.send(playing.take()).is_err() {
                        return;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return,
            }
        }
        let Some(job) = job else {
            match &mut playing {
                Some(playing) if watch.is_shown.load(Relaxed) => {
                    vigil.keep(&mut **playing, &mut block);
                }
                Some(playing) => playing.idle(),
                None => {}
            }
            continue;
        };
        asked = Instant::now();
        vigil.put_off(job);
        match &mut playing {
            Some(playing) => {
                if watch.closed.swap(false, Relaxed) {
                    playing.close_editor();
                }
                playing.play(job, &mut block);
            }
            None => silence(job.frames, &mut block),
        }
        work.done(job, &block);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Notes what it is asked for.
    #[derive(Default)]
    struct Diary(Vec<(usize, u64, bool)>);

    impl Sound for Diary {
        fn play(&mut self, job: Job, block: &mut Block) {
            let is_silent = block.told.is_empty() && block.heard[0].iter().all(|&side| side == 0.0);
            let Job { frames, piece } = job;
            assert!(!piece.starts_over && piece.place.is_none());
            self.0.push((frames, piece.steady, is_silent));
        }

        fn idle(&mut self) {}

        fn rest(&mut self) {}
    }

    #[test]
    fn a_plugin_is_kept_going_only_once_nobody_asks_for_sound() {
        let (mut diary, mut block) = (Diary::default(), Block::default());
        block.heard[0].fill(1.0);
        let mut vigil = Vigil {
            rate: 48_000.0,
            until: Instant::now(),
            steady: 0,
        };
        let piece = Piece {
            steady: 1_000,
            ..Piece::default()
        };
        vigil.put_off(Job { frames: 500, piece });
        vigil.keep(&mut diary, &mut block);
        assert_eq!(diary.0, [], "the song may only be between two blocks");

        // As if that had been a good while ago, and then ten milliseconds.
        let ago = |time| Instant::now().checked_sub(time).expect("not that long ago");
        vigil.until = ago(Duration::from_secs(5));
        vigil.keep(&mut diary, &mut block);
        assert_eq!(diary.0, [(LONGEST, 1_500, true)], "never more at once");
        vigil.until = ago(Duration::from_millis(10));
        vigil.keep(&mut diary, &mut block);
        let (frames, steady, _) = diary.0[1];
        assert!((480..LONGEST).contains(&frames), "{frames}");
        assert_eq!(steady, 1_500 + LONGEST as u64);
    }
}
