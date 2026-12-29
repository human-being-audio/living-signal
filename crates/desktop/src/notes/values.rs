//! The pins and the fader change the same property. Keep offsets in the
//! units of the song. Convert to cents or percent only for the controls.

use project::{Chord, Hit, Note};
use rune::{Drag, Key, KeyEvent, Phase};
use touch::{Tuning, Velocity};

use super::{Held, Open, Window};

/// The strip below the keys in the piano roll.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteLane {
    Velocity,
    Release,
    Tuning,
    Chance,
}

impl NoteLane {
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Velocity => "Velocity",
            Self::Release => "Release",
            Self::Tuning => "Tuning",
            Self::Chance => "Chance",
        }
    }

    pub(super) const fn help(self) -> &'static str {
        match self {
            Self::Velocity => "How hard the note starts. Type a percent. Double-click for 80%.",
            Self::Release => "How fast the key is let go. Type a percent. Double-click for zero.",
            Self::Chance => "How often the note plays. Type a percent. Double-click for 100%.",
            Self::Tuning => "Pitch in cents. 100 cents is one semitone. Double-click for zero.",
        }
    }

    pub(super) const fn read(self, note: &Note) -> i32 {
        match self {
            Self::Velocity => note.velocity.get() as i32,
            Self::Release => note.release.get() as i32,
            Self::Chance => note.chance as i32,
            Self::Tuning => note.tuning.get(),
        }
    }

    fn store(self, note: &mut Note, raw: i32) -> Chord {
        match self {
            Self::Velocity => {
                note.velocity = speed(raw);
                Chord::Velocity(note.velocity)
            }
            Self::Release => {
                note.release = speed(raw);
                Chord::Release(note.release)
            }
            Self::Chance => {
                note.chance = u16::try_from(raw.clamp(0, 1000)).unwrap_or_default();
                Chord::Chance(note.chance)
            }
            Self::Tuning => {
                note.tuning = Tuning::new(raw);
                Chord::Tuning(note.tuning)
            }
        }
    }

    pub(super) fn shifted(self, by: i64) -> Chord {
        match self {
            Self::Velocity => Chord::Harder(narrow(by)),
            Self::Release => Chord::ReleaseBy(narrow(by)),
            Self::Tuning => Chord::TuneBy(by),
            Self::Chance => Chord::ChanceBy(narrow(by)),
        }
    }

    pub(super) fn words(self, raw: i32) -> String {
        match self {
            Self::Velocity | Self::Release => studio::velocity(speed(raw)),
            Self::Chance => format!("{}%", self.amount(raw)),
            Self::Tuning => studio::tuning(Tuning::new(raw)),
        }
    }

    pub(super) fn amount(self, raw: i32) -> f64 {
        match self {
            Self::Velocity | Self::Release => speed(raw).share() * 100.0,
            Self::Chance => f64::from(raw) / 10.0,
            Self::Tuning => Tuning::new(raw).cents(),
        }
    }

    pub(super) const fn bounds(self) -> (i32, i32) {
        match self {
            Self::Velocity => (Velocity::SOFTEST.get() as i32, u16::MAX as i32),
            Self::Release => (0, u16::MAX as i32),
            Self::Chance => (0, 1000),
            Self::Tuning => (i32::MIN, i32::MAX),
        }
    }

    // Keep the direction of a relative move even for an imported velocity
    // below the fader minimum. The selection or the next note limits it.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "rounded to a whole count and saturated at the signed limits"
    )]
    fn units(self, amount: f64) -> i32 {
        let per = match self {
            Self::Velocity | Self::Release => i32::from(u16::MAX),
            Self::Chance => 1000,
            Self::Tuning => Tuning::SEMITONE.get(),
        };
        (amount * f64::from(per) / 100.0).round() as i32
    }

    /// Full travel is 100 percent, or a semitone either way. A drag
    /// can continue outside the strip.
    pub(super) const fn travel(self) -> f64 {
        match self {
            Self::Velocity | Self::Release | Self::Chance => 100.0,
            Self::Tuning => 200.0,
        }
    }
}

fn narrow(value: i64) -> i32 {
    i32::try_from(value).unwrap_or(if value < 0 { i32::MIN } else { i32::MAX })
}

fn speed(raw: i32) -> Velocity {
    Velocity::new(u16::try_from(raw.clamp(0, i32::from(u16::MAX))).unwrap_or_default())
}

impl Open {
    /// The last note touched leads a group. With no selection the
    /// fader sets the starting value for drawing.
    pub(super) fn last_value(&self) -> i32 {
        let note = self.selected.last().map_or(&self.next, |hit| &hit.note);
        self.lane.read(note)
    }

    fn towards(&self, amount: f64) -> i64 {
        i64::from(self.lane.units(amount)) - i64::from(self.last_value())
    }

    pub(super) fn next_value(&self) -> i32 {
        let raw = self.lane.read(&self.next);
        let Some(Held::Pin { by, .. }) = self.held else {
            return raw;
        };
        let (min, max) = self.lane.bounds();
        narrow(i64::from(raw) + by).clamp(min.min(raw), max)
    }
}

impl Window {
    /// Choose a lane without changing the song or the selection.
    pub fn show_note_lane(&mut self, lane: NoteLane) {
        if let Some(open) = &mut self.open {
            open.held = None;
            open.typed.clear();
            open.lane = lane;
        }
    }

    fn drop_pin(&mut self) {
        let Some(open) = &mut self.open else { return };
        if open.selected.is_empty() {
            let next = open.next_value();
            open.lane.store(&mut open.next, next);
            open.held = None;
            open.typed.clear();
        } else if matches!(open.held, Some(Held::Pin { .. })) {
            self.drop_notes();
            if let Some(open) = &mut self.open {
                let last = open.last_value();
                open.lane.store(&mut open.next, last);
            }
        }
    }

    fn set_value(&mut self, raw: i32) {
        let Some(open) = &mut self.open else { return };
        let (low, high) = open.lane.bounds();
        let change = open.lane.store(&mut open.next, raw.clamp(low, high));
        self.change_chord(change);
    }

    fn shift_value(&mut self, by: i64) {
        if let Some(open) = &mut self.open {
            open.held = Some(Held::Pin { by, reset: false });
            self.drop_pin();
        }
    }

    pub(super) fn step_value(&mut self, by: i32, fine: bool, exact: bool) {
        if exact {
            self.shift_value(i64::from(by));
        } else {
            self.nudge_value(f64::from(by) * if fine { 0.1 } else { 1.0 });
        }
    }

    pub(super) fn nudge_value(&mut self, step: f64) {
        if let Some(open) = &self.open {
            let to = open.lane.amount(open.last_value()) + step;
            self.shift_value(open.towards(to));
        }
    }

    pub(super) fn value_limit(&mut self, end: bool) {
        if let Some(open) = &self.open {
            let (low, high) = open.lane.bounds();
            // Move the selection until its leading edge reaches the limit.
            let from = open.last_value();
            let to = if end { high } else { low.min(from) };
            self.shift_value(i64::from(to) - i64::from(from));
        }
    }

    pub(super) fn take_pin(&mut self, note: &Hit) {
        self.arranged.selected.clear();
        let Some(open) = &mut self.open else { return };
        if !open.leave(note) {
            open.selected.clear();
        }
        open.pages.press(note);
        open.selected.push(note.clone());
        open.typed.clear();
    }

    pub(super) fn pull_pin(&mut self, note: &Hit, drag: &Drag) {
        if drag.phase == Phase::Down {
            self.take_pin(note);
        }
        self.pull_value(-drag.dy / super::pins::REACH, drag);
    }

    pub(super) fn pull_value(&mut self, way: f32, drag: &Drag) {
        let Some(open) = &mut self.open else { return };
        match drag.phase {
            Phase::Down => {
                open.typed.clear();
                // A second drag can start within double-click time. Only
                // reset if that press is released without pulling.
                open.held = Some(Held::Pin {
                    by: 0,
                    reset: drag.clicks == 2,
                });
            }
            Phase::Move if matches!(open.held, Some(Held::Pin { .. })) => {
                let whole = if drag.press_mods.shift { 10.0 } else { 1.0 };
                let from = open.lane.amount(open.last_value());
                let moved = (from * whole + f64::from(way) * open.lane.travel()).round();
                // A pull smaller than the display step can round across
                // the starting value. Never move against the pointer.
                let by = if way < 0.0 {
                    open.towards(moved / whole).min(0)
                } else if way > 0.0 {
                    open.towards(moved / whole).max(0)
                } else {
                    0
                };
                open.held = Some(Held::Pin { by, reset: false });
            }
            Phase::Move => {}
            Phase::Up if drag.cancelled() => open.held = None,
            Phase::Up if matches!(open.held, Some(Held::Pin { reset: true, .. })) => {
                let usual = open.lane.read(&Note::default());
                self.set_value(usual);
            }
            Phase::Up => self.drop_pin(),
        }
    }

    /// Keep a half-typed value local. Backspace cannot delete notes.
    pub(super) fn key_on_value(&mut self, key: &KeyEvent) -> bool {
        let Some(open) = &mut self.open else {
            return false;
        };
        if key.mods.cmd {
            return false;
        }
        match &key.key {
            Key::Up | Key::Right => self.step_value(1, key.mods.shift, key.mods.alt),
            Key::Down | Key::Left => self.step_value(-1, key.mods.shift, key.mods.alt),
            Key::Text(text)
                if text
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'+' | b'-')) =>
            {
                if open.typed.len() + text.len() <= 20 {
                    open.typed.push_str(text);
                }
            }
            Key::Backspace => {
                open.typed.pop();
            }
            Key::Delete => open.typed.clear(),
            Key::Enter => {
                let typed = std::mem::take(&mut open.typed);
                if let Ok(number) = typed.parse::<f64>()
                    && number.is_finite()
                {
                    let raw = open.lane.units(number);
                    self.set_value(raw);
                }
            }
            Key::Escape if !open.typed.is_empty() => open.typed.clear(),
            Key::Tab => {
                open.typed.clear();
                return false;
            }
            _ => return false,
        }
        true
    }
}
