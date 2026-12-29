//! Only a gesture around a change can write a lane. This lives
//! with the processor across pieces and untimed flushes.

use engine::{Feedback, Gesture, Movement, Origin, SETTINGS, Told, What};

pub(crate) struct Hands {
    down: Vec<(u32, Origin)>,
    pending: Feedback,
}

impl Default for Hands {
    fn default() -> Self {
        Self {
            down: Vec::with_capacity(SETTINGS),
            pending: Feedback::default(),
        }
    }
}

impl Hands {
    pub(crate) fn down(&self, setting: u32) -> bool {
        self.down.iter().any(|&(id, _)| id == setting)
    }

    pub(crate) fn hear(&mut self, event: Gesture) {
        let Gesture {
            setting,
            origin,
            movement,
            ..
        } = event;
        match movement {
            Movement::Begin => {
                if self.down.len() == SETTINGS || self.down(setting) {
                    return self.lose();
                }
                self.down.push((setting, origin));
            }
            Movement::Value(_) if !self.down(setting) => return,
            Movement::Value(_) => {}
            Movement::End => {
                let Some(place) = self.down.iter().position(|&(id, _)| id == setting) else {
                    return;
                };
                self.down.remove(place);
            }
        }
        self.pending.push(event);
    }

    pub(crate) fn lose(&mut self) {
        self.pending.lose();
        self.down.clear();
    }

    /// Closing a window is a lift, even for a plugin that never
    /// sends an end. Do not invent an earlier value.
    pub(crate) fn close(&mut self) {
        for (setting, origin) in self.down.drain(..) {
            self.pending.push(Gesture {
                setting,
                origin,
                at: 0,
                movement: Movement::End,
            });
        }
    }

    /// A controller value on entry or a completed flush has priority
    /// over a lane already on its way. A mere press never has.
    pub(crate) fn withhold(&self, told: &mut Vec<Told>) {
        let Some(events) = self.pending.events().filter(|events| !events.is_empty()) else {
            return;
        };
        told.retain(|event| match event.what {
            What::Set { setting, .. } => !events
                .iter()
                .any(|e| e.setting == setting && matches!(e.movement, Movement::Value(_))),
            _ => true,
        });
    }

    pub(crate) fn finish(&mut self, reply: &mut Feedback) {
        if self.pending.events().is_none() {
            self.down.clear();
        }
        std::mem::swap(&mut self.pending, reply);
        self.pending.clear();
    }
}
