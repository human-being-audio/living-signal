//! Quantize and Groove use the same steps, pulls and number entry.

use super::{
    LAST, Mode, STRENGTH, TIMING, TRIPLET, Theme, WIDTH, Window, apply, position, set, theme,
};
use project::Swing;
use rune::{Cursor, El, Key, Phase, Tx, el, row, text};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    Strength,
    Swing,
    Timing,
    Velocity,
}

impl Field {
    const fn key(self) -> &'static str {
        match self {
            Self::Strength => STRENGTH,
            Self::Swing => "quantize-swing",
            Self::Timing => TIMING,
            Self::Velocity => "groove-velocity",
        }
    }

    fn update(self, window: &mut Window, f: impl FnOnce(i32) -> i32) {
        let Some(preview) = window.open.as_mut().and_then(|o| o.timing.as_mut()) else {
            return;
        };
        preview.digits.clear();
        let mut mode = preview.mode;
        let (stop, limit) = match (self, &mut mode) {
            (Self::Strength, Mode::Grid(settings)) => (&mut settings.strength, 100),
            (Self::Swing, Mode::Grid(settings)) if window.edit_grid.swing() => {
                (&mut settings.swing, LAST)
            }
            (Self::Timing, Mode::Groove(amounts)) => (&mut amounts.timing, 100),
            (Self::Velocity, Mode::Groove(amounts)) => (&mut amounts.velocity, 100),
            _ => return,
        };
        *stop = u8::try_from(f(i32::from(*stop)).clamp(0, i32::from(limit))).unwrap_or(limit);
        set(window, mode);
    }

    fn nudge(self, window: &mut Window, by: i32, shift: bool) {
        self.update(window, |stop| match self {
            Self::Strength | Self::Timing | Self::Velocity => stop + by * if shift { 1 } else { 5 },
            Self::Swing if shift => {
                let middle = i32::from(TRIPLET);
                let percent = stop - i32::from(stop >= middle) + 5 * by;
                percent + i32::from(percent >= middle)
            }
            Self::Swing => stop + by,
        });
    }

    /// Typing a whole percent changes the preview just like a step.
    /// Keep the digits only for this field, until focus or a step.
    fn type_number(self, window: &mut Window, key: &Key) {
        let Some(state) = window.open.as_mut().and_then(|open| open.timing.as_mut()) else {
            return;
        };
        let mut digits = std::mem::take(&mut state.digits);
        match key {
            Key::Text(text) if digits.len() + text.len() <= 3 => digits.push_str(text),
            Key::Backspace => {
                digits.pop();
            }
            Key::Delete => digits.clear(),
            _ => {}
        }
        if let Ok(value) = digits.parse::<i32>() {
            let stop = match self {
                Self::Swing => value - 50 + i32::from(value >= 67),
                _ => value,
            };
            self.update(window, |_| stop);
        }
        if let Some(state) = window.open.as_mut().and_then(|open| open.timing.as_mut()) {
            state.digits = digits;
        }
    }

    fn pull(self, window: &mut Window, drag: &mut rune::Drag, tx: &mut Tx, start: u8, end: u8) {
        if drag.phase == Phase::Down {
            tx.focus(self.key(), false);
            // Wait until movement to distinguish a pull from a click.
            drag.data = -1.0;
            return;
        }
        if drag.phase == Phase::Move && drag.data < 0.0 {
            drag.data = f32::from(start);
        }
        let range = f32::from(end);
        let to = if drag.cancelled() {
            if drag.data < 0.0 {
                return;
            }
            drag.data
        } else if drag.data >= 0.0 {
            let fine = if drag.press_mods.shift { 0.1 } else { 1.0 };
            drag.data + drag.dx * range * fine / WIDTH
        } else if drag.clicks == 2 {
            match self {
                Self::Timing | Self::Strength => range,
                Self::Velocity | Self::Swing => 0.0,
            }
        } else {
            drag.x * range / WIDTH
        };
        #[expect(clippy::cast_possible_truncation, reason = "one of at most 101 stops")]
        let stop = to.clamp(0.0, range).round() as i32;
        self.update(window, |_| stop);
    }

    // The toolkit leaves modified arrows to the application.
    fn key_press(self, window: &mut Window, key: &rune::KeyEvent, tx: &mut Tx) -> bool {
        match &key.key {
            Key::Text(s) if s.bytes().all(|n| n.is_ascii_digit()) => {
                self.type_number(window, &key.key);
            }
            Key::Backspace | Key::Delete => self.type_number(window, &key.key),
            Key::Left | Key::Down if key.mods.shift => self.nudge(window, -1, true),
            Key::Right | Key::Up if key.mods.shift => self.nudge(window, 1, true),
            Key::Enter => apply(window, tx),
            _ => return false,
        }
        true
    }

    pub(super) fn control(self, window: &Window, amount: u8, theme: &Theme) -> El {
        let enabled = self != Self::Swing || window.edit_grid.swing();
        let stop = if enabled { amount } else { 0 };
        let percent = format!("{stop}%");
        let (name, label, value, end, help) = match self {
            Self::Strength => (
                "Quantize strength",
                "Strength",
                percent,
                100,
                "How far notes move. Arrows change by five percent. Shift changes by one.",
            ),
            Self::Timing => (
                "Groove timing",
                "Timing",
                percent,
                100,
                "How far to move towards the copied starts. Shift changes by one percent.",
            ),
            Self::Velocity => (
                "Groove velocity",
                "Velocity",
                percent,
                100,
                "How much of the copied accents to apply. Each chord keeps its differences.",
            ),
            Self::Swing => {
                let value = match position(stop) {
                    Swing::Percent(50) => "50% straight".to_owned(),
                    Swing::Percent(n) => format!("{n}%"),
                    Swing::TwoThirds => "66⅔%".to_owned(),
                };
                (
                    "Swing",
                    "Swing",
                    value,
                    LAST,
                    "The second step in each pair. Use a straight note division for swing.",
                )
            }
        };
        let ink = if enabled { theme.text } else { theme.quiet };
        let (current, low, high, increment) = match self {
            Self::Strength | Self::Timing | Self::Velocity => (f64::from(stop), 0.0, 100.0, 5.0),
            Self::Swing => {
                let percent = match position(stop) {
                    Swing::Percent(n) => f64::from(n),
                    Swing::TwoThirds => 200.0 / 3.0,
                };
                (percent, 50.0, 75.0, 1.0)
            }
        };
        let part = f32::from(stop) / f32::from(end);
        let mut field = row()
            .key(self.key())
            .role("slider")
            .label(name)
            .description_static(help)
            .a11y_value(value.as_str())
            .range_value(current, low, high)
            .range_step(increment)
            .focus_ring(1.5, 1.0, theme.text)
            .size(WIDTH, 36.0)
            .px(7.0)
            .items_center()
            .fill(theme.well)
            .disabled(!enabled)
            .child(text(label).font(theme::label()).color(ink))
            .child(el().grow(1.0))
            .child(text(&value).font(theme::label()).color(ink));
        if enabled {
            field = field
                .child(
                    el().absolute(0.0, 32.0)
                        .size(WIDTH * part, 3.0)
                        .fill(theme.progress),
                )
                .child(
                    el().absolute((WIDTH - 4.0) * part, 28.0)
                        .size(4.0, 8.0)
                        .fill(theme.text),
                )
                .cursor(Cursor::ResizeEw)
                .on_drag(move |window: &mut Window, drag, tx| {
                    self.pull(window, drag, tx, stop, end);
                })
                .on_focus_change(|window: &mut Window, focused, _| {
                    if !focused
                        && let Some(preview) = window.open.as_mut().and_then(|o| o.timing.as_mut())
                    {
                        preview.digits.clear();
                    }
                })
                .on_step(move |window: &mut Window, by, tx| self.nudge(window, by, tx.mods().shift))
                .on_step_limit(move |window: &mut Window, last, _| {
                    self.update(window, |_| if last { i32::from(end) } else { 0 });
                })
                .on_key(move |window: &mut Window, key, tx| self.key_press(window, key, tx));
        }
        field
    }
}
