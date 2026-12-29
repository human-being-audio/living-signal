//! A sweep keeps the two starting values, not two mutable copies
//! of the device. Automated hands use the fader's own release rule.

use crate::{Window, lane::keyed};
use project::{Axis, Id, What};
use rune::{Drag, Key, KeyEvent, Phase};
use studio::{Command, Pad, PadControl, Touch};

type Pair = [Option<PadControl>; 2];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Target {
    pub(super) part: Id,
    pub(super) axis: Option<Axis>,
}

struct Entry {
    target: Target,
    what: What,
    text: String,
}

struct Sweep {
    target: Target,
    start: Pair,
    hands: [Option<Touch>; 2],
    values: [Option<f64>; 2],
    track: usize,
    playing: bool,
    opened: u64,
    step: Option<Id>,
}

#[derive(Default)]
pub(crate) struct State {
    pull: Option<Sweep>,
    entry: Option<Entry>,
}

impl State {
    pub(crate) const fn typing(&self) -> bool {
        self.entry.is_some()
    }

    pub(super) fn entry(&self, target: Target, knob: &PadControl) -> Option<&str> {
        let entry = self.entry.as_ref()?;
        (entry.target == target && entry.what == knob.what).then_some(entry.text.as_str())
    }

    pub(super) fn value(&self, part: Id, axis: Axis, knob: &PadControl) -> f64 {
        let i = axis.index();
        self.pull
            .as_ref()
            .filter(|p| {
                p.target.part == part && p.start[i].as_ref().is_some_and(|k| k.what == knob.what)
            })
            .and_then(|p| p.values[i])
            .unwrap_or(knob.value)
    }
}

/// A key or a project update can remove the element with pointer
/// capture before the framework has delivered a final release.
pub(crate) fn observe(w: &mut Window) {
    if let Some(entry) = &w.gestures.pad.entry
        && !entry
            .target
            .read(w)
            .is_some_and(|pair| pair.iter().flatten().any(|k| k.what == entry.what))
    {
        w.gestures.pad.entry = None;
    }
    if let Some(active) = w.gestures.pad.pull.take() {
        if active.current(w) {
            w.gestures.pad.pull = Some(active);
        } else {
            active.end(w, true);
        }
    }
}

impl Sweep {
    fn current(&self, w: &Window) -> bool {
        let s = &w.studio;
        s.opened() == self.opened
            && s.undo_step() == self.step
            && s.is_playing() == self.playing
            && w.chain == Some(self.track)
            && self.target.read(w).is_some_and(|pair| {
                pair.iter().zip(&self.start).all(|(a, b)| match (a, b) {
                    (Some(a), Some(b)) => a.what == b.what && a.lane == b.lane,
                    (None, None) => true,
                    _ => false,
                })
            })
    }

    fn travel(&mut self, w: &mut Window, drag: &Drag) {
        let scale = if drag.press_mods.shift { 0.1 } else { 1. };
        let turns = if self.target.axis.is_some() {
            [(drag.dx - drag.dy) / 180.; 2]
        } else {
            [drag.dx / drag.w.max(1.), -drag.dy / drag.h.max(1.)]
        };
        let mut preview = false;
        for (i, turn) in turns.into_iter().enumerate() {
            let Some(knob) = &self.start[i] else { continue };
            let by = f64::from(turn) * scale;
            let setting = &knob.setting;
            let now = if by == 0. {
                knob.value
            } else {
                knob.limited(setting.at(setting.share(knob.value) + by))
            };
            if self.values[i].unwrap_or(knob.value).to_bits() == now.to_bits() {
                continue;
            }
            self.values[i] = Some(now);
            if let Some(hand) = self.hands[i] {
                w.act(Command::Touch { hand, value: now });
            } else if knob.lane.is_none() {
                preview = true;
            }
        }
        if preview {
            self.apply(w, true);
        }
    }

    fn apply(&self, w: &mut Window, preview: bool) {
        let values = std::array::from_fn(|i| {
            let knob = self.start[i].as_ref()?;
            let value = self.values[i]?;
            if self.hands[i].is_some()
                || (preview && knob.lane.is_some())
                || (!preview && knob.value.to_bits() == value.to_bits())
            {
                return None;
            }
            Some((knob.what.clone(), value))
        });
        if values.iter().any(Option::is_some) {
            w.act(Command::Pad(Pad::Move {
                part: self.target.part,
                values,
                preview,
            }));
        }
    }

    fn end(self, w: &mut Window, cancelled: bool) {
        for hand in self.hands.into_iter().flatten() {
            w.act(if cancelled {
                Command::CancelTouch(hand)
            } else {
                Command::Lift(hand)
            });
        }
        if !cancelled {
            self.apply(w, false);
        } else if self.opened == w.studio.opened()
            && self
                .start
                .iter()
                .zip(self.values)
                .any(|(k, v)| v.is_some() && k.as_ref().is_some_and(|k| k.lane.is_none()))
        {
            w.act(Command::Pad(Pad::Move {
                part: self.target.part,
                values: [None, None],
                preview: true,
            }));
        }
    }
}

impl Target {
    fn read(self, w: &Window) -> Option<Pair> {
        let (track, at) = w.studio.project().device_at(self.part)?;
        if w.chain != Some(track)
            || w.studio.project().strip(track)?.devices.get(at)?.layer != w.layer
        {
            return None;
        }
        let mut pair = w.studio.pad_controls(track, at);
        if let Some(axis) = self.axis {
            pair[1 - axis.index()] = None;
        }
        Some(pair)
    }

    fn set(self, w: &mut Window, adjust: impl Fn(usize, &PadControl) -> Option<f64>) {
        w.gestures.pad.entry = None;
        let Some(pair) = self.read(w) else { return };
        let mut values = [None, None];
        for (i, knob) in pair.iter().enumerate() {
            let Some(knob) = knob else { continue };
            let Some(to) = adjust(i, knob).filter(|v| v.is_finite()) else {
                continue;
            };
            let value = knob.limited(to);
            if let Some(control) = knob.lane
                && w.studio.is_playing()
            {
                w.act(Command::Turn { control, value });
            } else if knob.value.to_bits() != value.to_bits() {
                values[i] = Some((knob.what.clone(), value));
            }
        }
        if values.iter().any(Option::is_some) {
            w.act(Command::Pad(Pad::Move {
                part: self.part,
                values,
                preview: false,
            }));
        }
    }

    pub(super) fn drag(self, w: &mut Window, d: &Drag) {
        let active = w.gestures.pad.pull.take();
        if d.phase == Phase::Down {
            if let Some(old) = active {
                old.end(w, true);
            }
            w.gestures.pad.entry = None;
            if d.clicks == 2 {
                self.set(w, |_, k| Some(k.setting.usual));
                return;
            }
            let (Some(start), Some(track)) = (self.read(w), w.chain) else {
                return;
            };
            let hands = start
                .each_ref()
                .map(|k| k.as_ref()?.lane.and_then(|i| w.studio.touch(i)));
            w.gestures.pad.pull = Some(Sweep {
                target: self,
                start,
                values: [None, None],
                hands,
                track,
                playing: w.studio.is_playing(),
                opened: w.studio.opened(),
                step: w.studio.undo_step(),
            });
        } else if let Some(mut active) = active {
            if active.target != self || d.cancelled() || !active.current(w) {
                active.end(w, true);
            } else if d.phase == Phase::Up {
                active.end(w, false);
            } else {
                active.travel(w, d);
                w.gestures.pad.pull = Some(active);
            }
        }
    }

    pub(super) fn step(self, w: &mut Window, by: i32, fine: bool) {
        self.set(w, |_, k| {
            let s = &k.setting;
            Some(s.at(s.share(k.value) + f64::from(by) * keyed(s, fine)))
        });
    }

    pub(super) fn limit(self, w: &mut Window, end: bool) {
        self.set(w, |_, k| {
            Some(if end { k.setting.most } else { k.setting.least })
        });
    }

    pub(super) fn number(self, w: &mut Window, value: f64) {
        self.set(w, |_, _| Some(value));
    }

    pub(super) fn blur(self, w: &mut Window) {
        w.gestures.pad.entry.take_if(|e| e.target == self);
    }

    pub(super) fn press(self, w: &mut Window, key: &KeyEvent) -> bool {
        if w.gestures.pad.pull.is_some() {
            return key.key != Key::Escape;
        }
        let turn = match key.key {
            Key::Right => Some((Axis::X, 1)),
            Key::Left => Some((Axis::X, -1)),
            Key::Up => Some((Axis::Y, 1)),
            Key::Down => Some((Axis::Y, -1)),
            _ => None,
        };
        if let Some((axis, by)) = turn {
            Self {
                axis: self.axis.or(Some(axis)),
                ..self
            }
            .step(w, by, key.mods.shift);
            return true;
        }
        let Some(i) = self.axis.map(Axis::index) else {
            return false;
        };
        let Some(pair) = self.read(w) else {
            return false;
        };
        let Some(k) = &pair[i] else { return false };
        let mut typed = w
            .gestures
            .pad
            .entry
            .take()
            .filter(|e| e.target == self && e.what == k.what)
            .map_or_else(String::new, |e| e.text);
        let mut handled = true;
        match &key.key {
            Key::Text(s)
                if !key.mods.cmd
                    && typed.len() + s.len() <= 48
                    && (!typed.is_empty()
                        || s.chars().all(|c| c.is_ascii_digit() || ".-+".contains(c))) =>
            {
                typed.push_str(s);
            }
            Key::Backspace if !typed.is_empty() => {
                typed.pop();
            }
            Key::Escape if !typed.is_empty() => return true,
            Key::Enter if !typed.is_empty() => {
                let value = match (k.knob, k.lane) {
                    (Some(knob), _) => studio::parse_parameter(knob, &typed),
                    (_, Some(lane)) => w.studio.understand(lane, &typed),
                    _ => None,
                };
                if let Some(v) = value {
                    self.number(w, v);
                    return true;
                }
            }
            _ => handled = false,
        }
        if !typed.is_empty() {
            w.gestures.pad.entry = Some(Entry {
                target: self,
                what: k.what.clone(),
                text: typed,
            });
        }
        handled
    }
}
