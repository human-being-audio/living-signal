//! The only part of Find sounds that the audio thread sees.
//! A stopped excerpt goes back whole, even on disconnection.

use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
    mpsc::TrySendError,
};

use headless::{Frame, handover};

pub(super) const FADE: u16 = 64;

#[derive(Debug, Default)]
struct Place {
    through: AtomicUsize,
    cancelled: AtomicBool,
}

#[derive(Debug)]
struct Excerpt {
    frames: Box<[Frame]>,
    place: Arc<Place>,
    at: usize,
    left: u16,
}

pub(super) struct Output {
    send: handover::Sender<Excerpt, 1>,
    returns: handover::Receiver<Excerpt, 2>,
    pending: Option<Excerpt>,
    now: Option<Arc<Place>>,
    out: usize,
}

#[derive(Debug)]
pub(crate) struct Speaker {
    ready: handover::Receiver<Excerpt, 1>,
    back: handover::Sender<Excerpt, 2>,
    current: Option<Excerpt>,
}

pub(super) fn pair() -> (Output, Speaker) {
    let (send, ready) = handover::channel();
    let (back, returns) = handover::channel();
    let output = Output {
        send,
        returns,
        pending: None,
        now: None,
        out: 0,
    };
    let speaker = Speaker {
        ready,
        back,
        current: None,
    };
    (output, speaker)
}

impl Output {
    pub(super) fn begin(&mut self, frames: Box<[Frame]>) {
        self.stop();
        let place = Arc::new(Place::default());
        self.now = Some(Arc::clone(&place));
        self.pending = Some(Excerpt {
            frames,
            place,
            at: 0,
            left: FADE,
        });
    }

    pub(super) fn stop(&mut self) {
        if let Some(place) = self.now.take() {
            place.cancelled.store(true, Relaxed);
        }
        self.pending = None;
    }

    pub(super) fn through(&self) -> Option<usize> {
        self.now.as_ref().map(|place| place.through.load(Relaxed))
    }

    pub(super) fn busy(&self) -> bool {
        self.out > 0 || self.pending.is_some()
    }

    /// Take back every finished buffer. Only the latest can end playback.
    pub(super) fn tick(&mut self) -> Result<(), &'static str> {
        while let Ok(old) = self.returns.try_recv() {
            self.out -= 1;
            if self
                .now
                .as_ref()
                .is_some_and(|now| Arc::ptr_eq(now, &old.place))
            {
                self.now = None;
            }
        }
        if let Some(ready) = self.pending.take() {
            match self.send.try_send(ready) {
                Ok(()) => self.out += 1,
                Err(TrySendError::Full(ready)) => self.pending = Some(ready),
                Err(TrySendError::Disconnected(_)) => {
                    self.stop();
                    return Err("The output closed");
                }
            }
        }
        Ok(())
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Speaker {
    pub(crate) fn mix(&mut self, mut out: &mut [Frame]) {
        // At most the end of a cancelled one and the next. Never
        // keep trying if the other side fills the channel again.
        for _ in 0..2 {
            let Some(mut item) = self.current.take().or_else(|| self.ready.try_recv().ok()) else {
                return;
            };
            let used = item.add(out);
            if item.at < item.frames.len() && item.left > 0 {
                self.current = Some(item);
                return;
            }
            if let Err(TrySendError::Full(item) | TrySendError::Disconnected(item)) =
                self.back.try_send(item)
            {
                self.current = Some(item);
                return;
            }
            out = &mut out[used..];
            if out.is_empty() {
                return;
            }
        }
    }
}

impl Excerpt {
    fn add(&mut self, out: &mut [Frame]) -> usize {
        let fading = self.left < FADE || self.place.cancelled.load(Relaxed);
        if fading && self.at == 0 {
            self.left = 0;
        }
        let mut count = out.len().min(self.frames.len() - self.at);
        if fading {
            count = count.min(usize::from(self.left));
        }
        for (frame, sample) in out[..count].iter_mut().zip(&self.frames[self.at..]) {
            let gain = if fading {
                self.left -= 1;
                f32::from(self.left) / f32::from(FADE)
            } else {
                1.0
            };
            frame[0] += sample[0] * gain;
            frame[1] += sample[1] * gain;
        }
        self.at += count;
        self.place.through.store(self.at, Relaxed);
        count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stop_lasts_64_frames_even_across_three_callbacks() {
        let (mut output, mut speaker) = pair();
        output.begin(vec![[0.25, -0.25]; 256].into_boxed_slice());
        output.tick().unwrap();
        let mut first = [[0.0; 2]; 128];
        speaker.mix(&mut first);
        assert_eq!(first, [[0.25, -0.25]; 128]);
        output.stop();
        let mut tail = [[0.5, -0.5]; 80];
        speaker.mix(&mut tail[..17]);
        speaker.mix(&mut tail[17..48]);
        speaker.mix(&mut tail[48..]);
        for (n, frame) in (0_u16..64).zip(&tail) {
            let level = 0.5 + f32::from(63 - n) / 256.0;
            assert_eq!(*frame, [level, -level]);
        }
        assert_eq!(&tail[64..], &[[0.5, -0.5]; 16]);
        output.tick().unwrap();
        assert!(!output.busy());
    }

    #[test]
    fn a_cancelled_buffer_that_never_started_cannot_make_a_sound() {
        let (mut output, mut speaker) = pair();
        output.begin(vec![[0.25; 2]; 200].into_boxed_slice());
        output.tick().unwrap();
        output.stop();
        output.begin(vec![[-0.125; 2]; 8].into_boxed_slice());
        output.tick().unwrap();
        let mut wave = [[0.5; 2]; 128];
        speaker.mix(&mut wave);
        assert_eq!(wave, [[0.5; 2]; 128]);
        output.tick().unwrap();
        speaker.mix(&mut wave);
        assert_eq!(&wave[..8], &[[0.375; 2]; 8]);
        assert_eq!(&wave[8..], &[[0.5; 2]; 120]);
        output.tick().unwrap();
        assert_eq!(output.through(), None);
    }

    #[test]
    fn a_replacement_begins_as_soon_as_the_old_one_is_silent() {
        let (mut output, mut speaker) = pair();
        output.begin(vec![[0.25; 2]; 800].into_boxed_slice());
        output.tick().unwrap();
        speaker.mix(&mut [[0.0; 2]; 1]);
        output.begin(vec![[-0.25; 2]; 64].into_boxed_slice());
        output.tick().unwrap();
        let mut wave = [[0.0; 2]; 96];
        speaker.mix(&mut wave);
        assert_eq!(wave[0], [63.0 / 256.0; 2]);
        assert_eq!(wave[63], [0.0; 2]);
        assert_eq!(&wave[64..], &[[-0.25; 2]; 32]);
        output.tick().unwrap();
        assert_eq!(output.through(), Some(32));
        drop(output);
        speaker.mix(&mut wave);
        assert!(speaker.current.is_some(), "do not free it on disconnection");
    }
}
