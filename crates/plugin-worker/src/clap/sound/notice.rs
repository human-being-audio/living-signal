//! State dirtiness and the last knob touched need no clock. The
//! gesture for a lane does, and cannot be inferred from either.

use clack_host::{
    events::{
        EventFlags,
        io::{OutputEventBuffer, TryPushError},
        spaces::CoreEventSpace,
    },
    prelude::*,
};
use engine::{Gesture, Movement, Origin, Told, What};
use std::sync::atomic::Ordering::Relaxed;

use super::{Host, Settings};
use crate::gesture::Hands;

struct Listen<'a> {
    hands: &'a mut Hands,
    settings: &'a Settings,
    told: &'a [Told],
    frames: Option<u32>,
}

#[derive(Default)]
pub(super) struct Notice<'a> {
    pub(super) changed: bool,
    pub(super) touched: Option<ClapId>,
    listening: Option<Listen<'a>>,
}

impl OutputEventBuffer for Notice<'_> {
    fn try_push(&mut self, event: &UnknownEvent) -> Result<(), TryPushError> {
        let (id, movement) = match event.as_core_event() {
            Some(CoreEventSpace::ParamGestureBegin(began)) => (began.param_id(), Movement::Begin),
            Some(CoreEventSpace::ParamValue(turned)) => {
                self.changed = true;
                self.touched = turned.param_id().or(self.touched);
                if !turned.pckn().matches_all() {
                    return Ok(());
                }
                (turned.param_id(), Movement::Value(turned.value()))
            }
            Some(CoreEventSpace::ParamGestureEnd(ended)) => {
                self.changed = true;
                (ended.param_id(), Movement::End)
            }
            _ => return Ok(()),
        };
        let Some((listen, id)) = self.listening.as_mut().zip(id) else {
            return Ok(());
        };
        if !event.header().flags().contains(EventFlags::DONT_RECORD) || movement == Movement::End {
            listen.receive(id.get(), movement, event.header().time());
        }
        Ok(())
    }
}

impl Listen<'_> {
    fn receive(&mut self, setting: u32, mut movement: Movement, time: u32) {
        let Some(([low, high], stepped)) = self.settings.range(setting) else {
            return;
        };
        let (origin, at) = match self.frames {
            Some(frames) if time >= frames => return self.hands.lose(),
            Some(_) => (Origin::Process, time),
            None => (Origin::Flush, 0),
        };
        if let Movement::Value(raw) = movement {
            if !self.hands.down(setting) {
                return;
            }
            if !raw.is_finite() || !(low..=high).contains(&raw) {
                return self.hands.lose();
            }
            let value = if stepped { raw.trunc() } else { raw };
            for told in self.told {
                if let What::Set {
                    setting: id,
                    value: sent,
                } = told.what
                    && id == setting
                {
                    let sent = sent.clamp(low, high);
                    let sent = if stepped { sent.trunc() } else { sent };
                    let same = sent.to_bits() == value.to_bits();
                    if same && told.at == at {
                        return;
                    }
                    if !same && told.at > at {
                        // The list already went to the plugin. We cannot
                        // tell whether that later turn undid this one.
                        return self.hands.lose();
                    }
                }
            }
            movement = Movement::Value(value);
        }
        self.hands.hear(Gesture {
            setting,
            origin,
            movement,
            at,
        });
    }
}

impl<'a> Notice<'a> {
    pub(super) fn new(
        hands: &'a mut Hands,
        settings: &'a Settings,
        told: &'a [Told],
        frames: Option<u32>,
    ) -> Self {
        Self {
            listening: Some(Listen {
                hands,
                settings,
                told,
                frames,
            }),
            ..Self::default()
        }
    }

    pub(super) fn pass_on(&self, plugin: &PluginAudioProcessor<Host>) {
        if self.changed {
            plugin.access_shared_handler(|shared| {
                shared.changed.store(true, Relaxed);
                if let Some(setting) = self.touched {
                    shared.touched.store(u64::from(setting.get()) + 1, Relaxed);
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clack_host::events::{
        event_types::{
            ParamGestureBeginEvent as Begin, ParamGestureEndEvent as End, ParamValueEvent as Value,
        },
        io::OutputEvents,
    };
    use engine::Feedback;

    fn controls() -> Settings {
        Settings::new(vec![(7, [-4.0, 4.0], true), (8, [0.0, 1.0], false)])
    }

    fn turn(at: u32, value: f64) -> Value {
        Value::new(at, ClapId::new(7), Pckn::match_all(), value)
    }

    fn lane(at: u32) -> Told {
        Told {
            at,
            what: What::Set {
                setting: 7,
                value: 2.0,
            },
        }
    }

    #[test]
    fn a_gesture_can_span_pieces_but_no_echo_note_change_or_veto_can_write_it() {
        let mut hands = Hands::default();
        let settings = controls();
        let mut feedback = Feedback::default();
        let id = ClapId::new(7);
        let sent = [lane(3)];
        let mut notice = Notice::new(&mut hands, &settings, &sent, Some(32));
        let mut out = OutputEvents::from_buffer(&mut notice);
        out.try_push(turn(0, 1.0)).unwrap();
        out.try_push(Begin::new(2, id)).unwrap();
        out.try_push(turn(3, 2.0)).unwrap();
        out.try_push(turn(4, 3.0).with_flags(EventFlags::DONT_RECORD))
            .unwrap();
        out.try_push(Value::new(
            6,
            id,
            Pckn::new(0_u16, 0_u16, 60_u16, 7_u32),
            3.0,
        ))
        .unwrap();
        out.try_push(turn(17, -2.875)).unwrap();
        assert_eq!(notice.touched, Some(id));
        hands.finish(&mut feedback);
        let played = feedback.events().unwrap();
        assert_eq!(played.len(), 2);
        assert_eq!(played[0].movement, Movement::Begin);
        assert_eq!(
            played[1],
            Gesture {
                setting: 7,
                at: 17,
                origin: Origin::Process,
                movement: Movement::Value(-2.0)
            }
        );
        let mut notice = Notice::new(&mut hands, &settings, &[], Some(32));
        let mut out = OutputEvents::from_buffer(&mut notice);
        out.try_push(turn(1, 3.0)).unwrap();
        out.try_push(End::new(5, id)).unwrap();
        out.try_push(turn(7, 0.0)).unwrap();
        hands.finish(&mut feedback);
        let played = feedback.events().unwrap();
        assert_eq!(played.len(), 2);
        assert_eq!(played[0].movement, Movement::Value(3.0));
        assert_eq!(played[1].movement, Movement::End);
        assert_eq!(played[1].at, 5);
    }

    #[test]
    fn a_flush_has_no_sample_time_and_closing_lifts_a_moving_knob() {
        let mut hands = Hands::default();
        let settings = controls();
        let mut feedback = Feedback::default();
        let mut notice = Notice::new(&mut hands, &settings, &[], None);
        let mut out = OutputEvents::from_buffer(&mut notice);
        out.try_push(Begin::new(912, ClapId::new(7))).unwrap();
        out.try_push(turn(400, 1.5)).unwrap();
        let mut told = vec![
            lane(0),
            Told {
                at: 0,
                what: What::on(60),
            },
        ];
        hands.withhold(&mut told);
        assert_eq!(
            told,
            [Told {
                at: 0,
                what: What::on(60)
            }]
        );
        hands.close();
        hands.finish(&mut feedback);
        let events = feedback.events().unwrap();
        assert_eq!(events.len(), 3);
        assert!(
            events
                .iter()
                .all(|e| e.origin == Origin::Flush && e.at == 0)
        );
        assert_eq!(events[1].movement, Movement::Value(1.0));
        assert_eq!(events[2].movement, Movement::End);
    }

    #[test]
    fn bad_or_ambiguous_input_is_reported_instead_of_leaving_a_hand_down() {
        for (at, value) in [(2, 3.0), (40, 3.0), (7, f64::NAN), (9, 7.0)] {
            let mut hands = Hands::default();
            let settings = controls();
            let mut feedback = Feedback::default();
            let sent = [lane(4)];
            let mut notice = Notice::new(&mut hands, &settings, &sent, Some(40));
            let mut out = OutputEvents::from_buffer(&mut notice);
            out.try_push(Begin::new(0, ClapId::new(7))).unwrap();
            out.try_push(turn(at, value)).unwrap();
            hands.finish(&mut feedback);
            assert_eq!(feedback.events(), None);
            assert!(!hands.down(7));
        }
    }
}
