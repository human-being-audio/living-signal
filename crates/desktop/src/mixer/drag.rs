//! Follow one pull from the press to the lift, including a change of
//! order while the player is still holding it.

use rune::{Drag, Phase};
use studio::Command;

use super::{Knob, Turning, Which, Window};

impl Turning {
    /// Use the exact starting value when the pointer comes back to it.
    /// The position drawn on a fader has less precision than a setting.
    fn on_scale(&self, window: &Window, value: f32) -> Option<f64> {
        if self.from.to_bits() == value.to_bits() {
            self.before
        } else {
            Some(window.on_scale(self.knob, value))
        }
    }
}

impl Window {
    pub(crate) fn follow_fader(
        &mut self,
        track: impl Fn(usize) -> Option<usize>,
        lane: impl Fn(usize) -> Option<usize>,
    ) {
        self.turning = self.turning.take().and_then(|mut pull| {
            pull.hand?;
            if let Some(at) = pull.which {
                pull.which = Some(track(at)?);
            }
            pull.knob = match pull.knob {
                Knob::Control(at) => Knob::Control(lane(at)?),
                Knob::Send(at) => Knob::Send(track(at)?),
                other => other,
            };
            self.on_fader(pull.which, pull.knob)?;
            Some(pull)
        });
    }

    pub(super) fn on_scale(&self, knob: Knob, value: f32) -> f64 {
        match knob {
            Knob::Pan => f64::from(value) / 100.0,
            Knob::Control(control) => self.knob(control).at(value.into()),
            _ => f64::from(value),
        }
    }

    pub(crate) fn turn(&mut self, which: Which, knob: Knob, drag: &Drag, by: f32, width: f32) {
        match drag.phase {
            Phase::Down if drag.clicks == 2 => {
                self.turning = None;
                if let Knob::Control(control) = knob {
                    let usual = self.knob(control).usual;
                    return self.turn_control(control, usual, false);
                }
                self.put(which, knob, knob.usual(), false);
            }
            Phase::Down => {
                let value = self.set_to(which, knob);
                let hand = self
                    .on_fader(which, knob)
                    .and_then(|i| self.studio.touch(i));
                self.turning = Some(Turning {
                    which,
                    knob,
                    from: value,
                    value,
                    hand,
                    before: self.before(which, knob),
                    typed: String::new(),
                });
            }
            Phase::Move => self.move_fader(by, width, drag.press_mods.shift),
            Phase::Up => self.lift_fader(drag.cancelled()),
        }
    }

    fn move_fader(&mut self, by: f32, width: f32, fine: bool) {
        let Some(pull) = self.turning.as_mut().filter(|p| p.typed.is_empty()) else {
            return;
        };
        let (which, knob, old) = (pull.which, pull.knob, pull.value);
        let (low, high) = knob.range();
        let by = by * knob.per_point(width) * if fine { 0.1 } else { 1.0 };
        let value = knob.settled(pull.from + by, fine).clamp(low, high);
        let value = if by == 0.0 { pull.from } else { value };
        if old.to_bits() == value.to_bits() {
            return;
        }
        pull.value = value;
        if let Some(hand) = pull.hand {
            let Some(pull) = &self.turning else { return };
            if let Some(value) = pull.on_scale(self, value)
                && pull.on_scale(self, old).map(f64::to_bits) != Some(value.to_bits())
            {
                self.act(Command::Touch { hand, value });
            }
        } else if self.on_fader(which, knob).is_none() {
            self.put(which, knob, value, true);
        }
    }

    fn lift_fader(&mut self, cancelled: bool) {
        let Some(pull) = self.turning.take_if(|p| p.typed.is_empty()) else {
            return;
        };
        if let Some(hand) = pull.hand {
            self.act(if cancelled {
                Command::CancelTouch(hand)
            } else {
                Command::Lift(hand)
            });
            return;
        }
        let (which, knob) = (pull.which, pull.knob);
        let kept = if cancelled { pull.from } else { pull.value };
        if self.on_fader(which, knob).is_some() {
            if !self.studio.is_playing() && kept.to_bits() != pull.from.to_bits() {
                self.put(which, knob, kept, false);
            }
            return;
        }
        // Back where it was is no edit, and still has to be heard.
        self.put(which, knob, kept, true);
        self.put(which, knob, kept, false);
    }
}
