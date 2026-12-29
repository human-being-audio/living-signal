//! Keep the order of the small messages on a single frame.
//! Each half of a crossfade advances from its own original age.

use engine::{Frame, Payload};
use model::{Cue, SoundWindow};
use sound::{Patience, varispeed::Follower};
use timing::{Grain, Motion};

use super::{Piece, ReelInfo, Voice};

impl ReelInfo {
    pub(crate) fn send(&self, cue: Cue, mut send: impl FnMut(Payload)) {
        let Cue::Motion {
            source: (sound, window),
            outgoing,
            duration,
            elapsed,
            motion,
            grain,
        } = cue
        else {
            send(self.payload(cue));
            return;
        };
        let Ok(place) = self.table.keys.binary_search(&(sound, Some(window))) else {
            return;
        };
        if let Some(motion) = motion
            && let Some(Some(groove)) = self.grooves.get(place)
        {
            if let Some(heads) = grain.and_then(|g| g.at(motion, elapsed.into())) {
                groove.curve(heads.left, window.reverse, &self.waits);
                if heads.mix > 0.0 {
                    groove.curve(heads.right, window.reverse, &self.waits);
                }
            } else {
                groove.curve(motion.at(elapsed.into()).0, window.reverse, &self.waits);
            }
        }
        let silent = motion.is_none();
        let Motion { place, step, bend } = motion.unwrap_or_default();
        send(Payload::Motion {
            outgoing,
            place,
            step,
        });
        if let Some(Grain {
            first,
            last,
            lag,
            guard,
            step,
            age,
        }) = grain
        {
            send(Payload::Grain {
                outgoing,
                first,
                last,
                lag,
                guard,
            });
            send(Payload::Pitch {
                outgoing,
                step,
                age,
            });
        }
        send(Payload::Bend {
            outgoing,
            silent,
            elapsed,
            bend,
            duration,
        });
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct Curve {
    motion: Motion,
    grain: Option<Grain>,
    /// Age of this side at the beginning of the quadratic.
    first: i64,
    pub(super) duration: i64,
    silent: bool,
}

impl Curve {
    pub(super) fn render(&self, reader: &Follower, age: i64, out: &mut [Frame], who: Patience) {
        if self.silent {
            out.fill([0.0; 2]);
            return;
        }
        let k = u32::try_from(age.saturating_sub(self.first)).unwrap_or_default();
        if let Some(grain) = self.grain {
            reader.overlap(out, who, |j| {
                let position = grain.at(
                    self.motion,
                    k.saturating_add(u32::try_from(j).unwrap_or_default()),
                )?;
                Some((position.left, position.right, position.step, position.mix))
            });
            return;
        }
        reader.render(out, who, |j| {
            self.motion
                .at(k.saturating_add(u32::try_from(j).unwrap_or_default()))
        });
    }
}

impl Voice {
    pub(super) fn window(self, sounds: &[Piece]) -> Option<SoundWindow> {
        Some(sounds[self.place].window?.timed(self.curves[0].duration))
    }

    pub(super) fn motion(&mut self, payload: Payload) {
        match payload {
            Payload::Motion {
                outgoing,
                place,
                step,
            } => {
                let curve = &mut self.curves[usize::from(outgoing)];
                curve.motion = Motion {
                    place,
                    step,
                    bend: 0,
                };
                curve.grain = None;
                curve.silent = true;
            }
            Payload::Grain {
                outgoing,
                first,
                last,
                lag,
                guard,
            } => {
                let curve = &mut self.curves[usize::from(outgoing)];
                curve.grain = Some(Grain {
                    first,
                    last,
                    lag,
                    guard,
                    ..Grain::default()
                });
            }
            Payload::Pitch {
                outgoing,
                step,
                age,
            } => {
                if let Some(grain) = &mut self.curves[usize::from(outgoing)].grain {
                    grain.step = step;
                    grain.age = age;
                }
            }
            Payload::Bend {
                outgoing,
                silent,
                elapsed,
                bend,
                duration,
            } => {
                let other = self.previous.map_or(0, |old| old.ahead);
                let age = if outgoing {
                    self.next.saturating_add(other)
                } else {
                    self.next
                };
                let curve = &mut self.curves[usize::from(outgoing)];
                curve.motion.bend = bend;
                curve.first = age.saturating_sub(elapsed.into());
                curve.duration = duration;
                curve.silent = silent;
            }
            _ => {}
        }
    }
}
