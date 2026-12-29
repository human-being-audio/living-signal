//! Four exact values, each usable without the wave. Remember invalid
//! input even on Tab so that Apply never uses an older, hidden number.

use model::{ClipGain, Speed};
use project::Sample;
use rune::{Cursor, Drag, El, Key, KeyEvent, Phase, Tx, el, row, text};

use super::{State, Window, change, request};
use crate::{
    sound_edits::{gain, speed},
    theme::{self, Theme},
};

const WIDTH: f32 = 146.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    From,
    To,
    Speed,
    Gain,
}

#[derive(Clone)]
pub(super) struct Pull {
    pub field: Field,
    pub selection: Sample,
    pub visible: [u64; 2],
    pub at: u64,
    pub moved: bool,
    error: Option<String>,
    typing: Option<(Field, String)>,
    edge: Field,
}

impl Pull {
    pub(super) fn begin(s: &State, field: Field, at: u64) -> Self {
        Self {
            field,
            selection: s.selection,
            at,
            moved: false,
            visible: s.visible,
            edge: s.edge,
            error: s.errors[field as usize].clone(),
            typing: s.typing.clone(),
        }
    }

    pub(super) fn restore(self, s: &mut State) {
        s.selection = self.selection;
        s.visible = self.visible;
        s.errors[self.field as usize] = self.error;
        s.typing = self.typing;
        s.edge = self.edge;
    }
}

impl Field {
    pub(super) const ALL: [Self; 4] = [Self::From, Self::To, Self::Speed, Self::Gain];

    pub(super) fn key(self) -> &'static str {
        match self {
            Self::From => "sample-from",
            Self::To => "sample-to",
            Self::Speed => "sample-speed",
            Self::Gain => "sample-gain",
        }
    }

    pub(super) fn name(self) -> &'static str {
        match self {
            Self::From => "From",
            Self::To => "To",
            Self::Speed => "Speed",
            Self::Gain => "Gain",
        }
    }

    fn help(self) -> &'static str {
        match self {
            Self::From => {
                "First frame, counting from zero. Type a number or move one frame with the arrows. Plus and minus zoom."
            }
            Self::To => {
                "First frame left out. Type a number or move one frame with the arrows. Plus and minus zoom."
            }
            Self::Speed => {
                "Speed and pitch change together. Type a percent or a ratio like 3/2. Arrows move by 1%, Shift by 0.01%."
            }
            Self::Gain => {
                "Before track effects. Type −60 to +6 dB. Arrows move by 1 dB, Shift by 0.1."
            }
        }
    }

    pub(super) fn problem(self) -> &'static str {
        match self {
            Self::From => "From needs a whole frame before To, starting at zero",
            Self::To => "To needs a whole frame after From, up to the end of the file",
            Self::Speed => "Choose a speed from 50% to 200% or a ratio from 1/2 to 2/1",
            Self::Gain => "Choose a gain from −60 to +6 dB, in tenths",
        }
    }

    fn words(self, s: &State) -> String {
        let v = s.selection;
        if let Some(err) = &s.errors[self as usize] {
            return format!("Invalid {err}");
        }
        match self {
            Self::From => v.from.to_string(),
            Self::To => v.end.to_string(),
            Self::Speed => speed::label(v.speed),
            Self::Gain => gain::label(v.gain),
        }
    }

    pub(super) fn bounds(self, s: &State) -> [u64; 2] {
        match self {
            Self::From => [0, s.selection.end - 1],
            Self::To => [s.selection.from + 1, s.frames],
            _ => [0, 0],
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "the displayed file range fits the 53 exact bits of the accessibility value"
    )]
    pub(super) fn range(self, s: &State) -> [f64; 3] {
        let v = s.selection;
        match self {
            Self::From | Self::To => {
                let [low, high] = self.bounds(s);
                let n = if self == Self::From { v.from } else { v.end };
                [n as f64, low as f64, high as f64]
            }
            Self::Speed => {
                let (n, d) = v.speed.ratio();
                [100.0 * f64::from(n) / f64::from(d), 50.0, 200.0]
            }
            Self::Gain => [f64::from(v.gain.tenths()) / 10.0, -60.0, 6.0],
        }
    }

    pub(super) fn frame(self, s: &mut State, frame: u64) {
        let [low, high] = self.bounds(s);
        let n = frame.clamp(low, high);
        if self == Self::From {
            s.selection.from = n;
        } else {
            s.selection.end = n;
        }
        s.edge = self;
        s.reveal(n);
        self.clear(s);
    }

    fn clear(self, s: &mut State) {
        s.errors[self as usize] = None;
        s.typing = None;
    }

    fn parse(self, s: &mut State, input: &str) -> Option<()> {
        match self {
            Self::From | Self::To => {
                let frame = input.parse::<u64>().ok()?;
                let [lo, hi] = self.bounds(s);
                if !(lo..=hi).contains(&frame) {
                    return None;
                }
                self.frame(s, frame);
            }
            Self::Speed => s.selection.speed = speed::parse(input)?,
            Self::Gain => s.selection.gain = gain::parse(input)?,
        }
        Some(())
    }

    fn type_in(self, s: &mut State, chars: Option<&str>) {
        let mut input = s
            .typing
            .take()
            .filter(|(f, _)| *f == self)
            .map_or_else(String::new, |(_, t)| t);
        if let Some(chars) = chars {
            if input.len() < 32 {
                input.extend(chars.chars().take(32 - input.len()));
            }
        } else {
            input.pop();
        }
        let invalid = self.parse(s, &input).is_none();
        s.errors[self as usize] = invalid.then(|| input.clone());
        s.typing = Some((self, input));
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "accessibility values are bounded before rounding to frames, thousandths of a percent or tenths of a decibel"
    )]
    fn absolute(self, s: &mut State, value: f64) {
        let [_, low, high] = self.range(s);
        if !value.is_finite() {
            return;
        }
        let value = value.clamp(low, high);
        match self {
            Self::From | Self::To => self.frame(s, value.round() as u64),
            Self::Speed => {
                if let Some(speed) = Speed::new((value * 1000.0).round() as u32, 100_000) {
                    s.selection.speed = speed;
                }
            }
            Self::Gain => {
                s.selection.gain = gain::step(ClipGain::UNITY, (value * 10.0).round() as i32, true);
            }
        }
        self.clear(s);
    }

    fn step(self, s: &mut State, by: i32, fine: bool) {
        match self {
            Self::From => self.frame(s, s.selection.from.saturating_add_signed(i64::from(by))),
            Self::To => self.frame(s, s.selection.end.saturating_add_signed(i64::from(by))),
            Self::Speed => s.selection.speed = speed::step(s.selection.speed, by, fine),
            Self::Gain => s.selection.gain = gain::step(s.selection.gain, by, fine),
        }
        self.clear(s);
    }

    fn accepts(self, word: &str) -> bool {
        !word.is_empty()
            && word.chars().all(|c| {
                c.is_ascii_digit()
                    || match self {
                        Self::Speed | Self::Gain => "./%+-−,".contains(c),
                        _ => "./%,".contains(c),
                    }
            })
    }

    fn press(self, window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
        if window
            .sampler
            .as_ref()
            .and_then(|e| e.ready.as_ref())
            .is_some_and(|s| s.dragging.is_some())
        {
            return key.key != Key::Escape;
        }
        let edge = matches!(self, Self::From | Self::To);
        match &key.key {
            Key::Text(t) if !key.mods.cmd && self.accepts(t) => {
                change(window, |s| self.type_in(s, Some(t)));
            }
            Key::Text(t) if edge && matches!(t.as_str(), "+" | "=" | "-" | "−") => {
                change(window, |s| {
                    s.edge = self;
                    s.zoom(matches!(t.as_str(), "+" | "="));
                });
            }
            Key::Backspace => change(window, |s| self.type_in(s, None)),
            Key::Left | Key::Down if key.mods.shift => change(window, |s| self.step(s, -1, true)),
            Key::Right | Key::Up if key.mods.shift => change(window, |s| self.step(s, 1, true)),
            Key::Enter => {
                if !tx.key_repeat() {
                    request(window, false);
                }
            }
            Key::Tab => {
                change(window, |s| s.typing = None);
                return false;
            }
            _ => return false,
        }
        true
    }

    pub(super) fn slider(self, el: El, s: &State) -> El {
        let [n, low, high] = self.range(s);
        let spoken = if matches!(self, Self::From | Self::To) {
            let words = self.words(s);
            if words == "1" {
                "1 frame".into()
            } else {
                format!("{words} frames")
            }
        } else {
            self.words(s)
        };
        el.role("slider")
            .a11y_value(spoken)
            .range_value(
                if s.errors[self as usize].is_some() {
                    f64::NAN
                } else {
                    n
                },
                low,
                high,
            )
            .range_step(1.0)
            .on_step(move |w: &mut Window, by, tx| change(w, |s| self.step(s, by, tx.mods().shift)))
            .on_step_limit(move |w: &mut Window, last, _| {
                change(w, |s| {
                    let [_, low, high] = self.range(s);
                    self.absolute(s, if last { high } else { low });
                });
            })
            .on_set_value(move |w: &mut Window, v, _| change(w, |s| self.absolute(s, v)))
            .on_key(move |w: &mut Window, k, tx| self.press(w, k, tx))
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "a small visual marker. The displayed numbers and the selection keep their precision"
    )]
    pub(super) fn view(self, s: &State, theme: &Theme) -> El {
        let [n, lo, hi] = self.range(s);
        let x = if hi <= lo {
            0.0
        } else {
            ((n - lo) / (hi - lo)) as f32
        } * (WIDTH - 4.0);
        let typed = s.typing.as_ref().filter(|(f, _)| *f == self);
        let ink = if s.errors[self as usize].is_some() {
            theme.red
        } else if typed.is_some() {
            theme.progress
        } else {
            theme.text
        };
        let value = typed.map_or_else(|| self.words(s), |(_, raw)| format!("{raw}▏"));
        let control = row()
            .key(self.key())
            .label(self.name())
            .help(self.help())
            .description_static(self.help())
            .focus_ring(1.5, 1.0, theme.text)
            .cursor(Cursor::ResizeEw)
            .size(WIDTH, 32.0)
            .px(7.0)
            .items_center()
            .gap(4.0)
            .fill(theme.well)
            .child(text(self.name()).font(theme::label()).color(theme.quiet))
            .child(el().grow(1.0))
            .child(
                text(&value)
                    .font(theme::label())
                    .color(ink)
                    .shrink()
                    .truncate()
                    .help(&value),
            )
            .child(
                el().absolute(0.0, 30.0)
                    .size(x + 2.0, 2.0)
                    .fill(theme.progress)
                    .a11y_hidden(),
            )
            .child(
                el().absolute(x, 26.0)
                    .size(4.0, 6.0)
                    .fill(theme.text)
                    .a11y_hidden(),
            )
            .on_focus_change(move |w: &mut Window, focused, _| {
                change(w, |s| {
                    if !focused && s.typing.as_ref().is_some_and(|(f, _)| *f == self) {
                        s.typing = None;
                    }
                    if focused && matches!(self, Self::From | Self::To) {
                        s.edge = self;
                    }
                });
            })
            .on_drag(move |w: &mut Window, d, tx| self.pull(w, d, tx));
        self.slider(control, s)
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "finite pointer travel selects bounded steps from an exact starting value"
    )]
    fn pull(self, window: &mut Window, d: &Drag, tx: &mut Tx) {
        change(window, |s| {
            if d.phase == Phase::Down {
                tx.focus(self.key(), false);
                s.dragging = Some(Pull::begin(s, self, 0));
                s.typing = None;
                if matches!(self, Self::From | Self::To) {
                    s.edge = self;
                }
                return;
            }
            let Some(mut pull) = s.dragging.take() else {
                return;
            };
            if d.cancelled() {
                pull.restore(s);
                return;
            }
            pull.moved |= d.phase == Phase::Move;
            if pull.moved {
                let fine = d.press_mods.shift;
                s.selection = pull.selection;
                let scale = match self {
                    Self::From | Self::To if fine => 1.0,
                    Self::From | Self::To => {
                        (pull.visible[1] - pull.visible[0]) as f64 / f64::from(WIDTH)
                    }
                    Self::Speed => (if fine { 1500.0 } else { 150.0 }) / f64::from(WIDTH),
                    Self::Gain => (if fine { 66.0 } else { 660.0 }) / f64::from(WIDTH),
                };
                let by = (f64::from(d.dx) * scale).round();
                match self {
                    Self::From => {
                        self.frame(s, pull.selection.from.saturating_add_signed(by as i64));
                    }
                    Self::To => self.frame(s, pull.selection.end.saturating_add_signed(by as i64)),
                    _ => self.step(s, by as i32, self == Self::Gain || fine),
                }
            } else if d.clicks == 2 {
                let [_, lo, hi] = self.range(s);
                self.absolute(
                    s,
                    match self {
                        Self::From => lo,
                        Self::To => hi,
                        Self::Speed => 100.0,
                        Self::Gain => 0.0,
                    },
                );
            }
            if d.phase == Phase::Move {
                s.dragging = Some(pull);
            }
        });
    }
}
