//! Type milliseconds or whole frames. Mouse, keys and accessibility
//! actions all adjust the same draft.

use rune::{Cursor, El, Key, KeyEvent, Phase, Tx, el, row, text};

use super::{FIRST, Preview, Theme, Window, apply, panel::WIDTH};
use crate::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Field {
    In,
    Out,
}

/// Three decimal places in milliseconds also distinguish adjacent
/// frames on a 192 kHz interface. Round once, with ties upward.
pub(crate) fn duration(frames: u64, rate: u32) -> String {
    let rate = u128::from(rate.max(1));
    let micros = (u128::from(frames) * 1_000_000 + rate / 2) / rate;
    let value = format!("{}.{:03}", micros / 1_000, micros % 1_000);
    let value = value.trim_end_matches('0').trim_end_matches('.');
    format!("{value} ms")
}

pub(crate) fn parse(value: &str, rate: u32, in_frames: bool) -> Option<u64> {
    if in_frames {
        return value.parse().ok();
    }
    let (whole, decimal) = value.split_once('.').unwrap_or((value, ""));
    if decimal.len() > 3 || !decimal.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let whole = if whole.is_empty() {
        0
    } else {
        whole.parse::<u64>().ok()?
    };
    let extra = format!("{decimal:0<3}").parse::<u64>().ok()?;
    let micros = u128::from(whole) * 1_000 + u128::from(extra);
    u64::try_from((micros * u128::from(rate) + 500_000) / 1_000_000).ok()
}

impl Field {
    const fn key(self) -> &'static str {
        match self {
            Self::In => FIRST,
            Self::Out => "sound-fade-out",
        }
    }
    fn value(self, preview: &Preview) -> Option<u64> {
        match self {
            Self::In => preview.values.fade_in,
            Self::Out => preview.values.fade_out,
        }
    }
    fn set(self, preview: &mut Preview, n: Option<u64>) {
        preview.invalid[self as usize] = None;
        match self {
            Self::In => preview.settings.fade_in = n,
            Self::Out => preview.settings.fade_out = n,
        }
    }
    fn set_at(self, window: &mut Window, choose: impl FnOnce(&Preview) -> u64) {
        let Some(p) = &mut window.sound_edits else {
            return;
        };
        let n = choose(p);
        p.update(|p| self.set(p, Some(n)));
    }
    fn step(self, window: &mut Window, by: i32, fine: bool) {
        self.set_at(window, |p| {
            let unit = if fine || p.frames {
                1
            } else {
                u64::from(p.revision.rate).div_ceil(1_000)
            };
            let delta = i64::from(by) * i64::try_from(unit).unwrap_or_default();
            let now = self.value(p).unwrap_or_default();
            let next = now.saturating_add_signed(delta).min(p.values.shortest);
            if next != 1 {
                next
            } else if by < 0 || p.values.shortest < 2 {
                0
            } else {
                2
            }
        });
    }

    fn type_value(self, p: &mut Preview, input: Option<&str>) {
        let mut value = p
            .typing
            .take()
            .filter(|(field, _)| *field == self.key())
            .map_or_else(String::new, |(_, s)| s);
        if let Some(input) = input {
            if value.len() + input.len() <= 14 {
                value.push_str(input);
            }
        } else {
            value.pop();
        }
        if value.is_empty() {
            p.update(|p| self.set(p, None));
            return;
        }
        let n = parse(&value, p.revision.rate, p.frames);
        if let Some(n) = n {
            self.set(p, Some(n));
        } else {
            p.invalid[self as usize] = Some(value.clone());
        }
        p.refresh();
        p.typing = Some((self.key(), value));
    }

    fn key_press(self, window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(p) = &mut window.sound_edits else {
            return false;
        };
        match &key.key {
            Key::Text(s)
                if !key.mods.cmd
                    && !s.is_empty()
                    && s.bytes().all(|c| c.is_ascii_digit() || c == b'.') =>
            {
                self.type_value(p, Some(s));
            }
            Key::Backspace => self.type_value(p, None),
            Key::Left | Key::Down if key.mods.shift => self.step(window, -1, true),
            Key::Right | Key::Up if key.mods.shift => self.step(window, 1, true),
            Key::Enter => apply(window, tx),
            Key::Tab => {
                p.typing = None;
                return false;
            }
            _ => return false,
        }
        true
    }

    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "pointer motion is limited to the number of pixels. Typing gives exact frames"
    )]
    pub(super) fn handle(self, p: &Preview, x: f32, theme: &Theme) -> El {
        let view = p.values.shown;
        let span = (view.end - view.first).max(1);
        let from = match self {
            Self::In => view.fade_in,
            Self::Out => view.fade_out,
        };
        let sign = if self == Self::In { 1.0 } else { -1.0 };
        let left = (x - 9.0).clamp(0.0, WIDTH - 18.0);
        el().key(format!("{}-handle", self.key()))
            .a11y_hidden()
            .absolute(left, 0.0)
            .size(18.0, 20.0)
            .cursor(Cursor::ResizeEw)
            .child(
                el().absolute((x - left - 4.0).clamp(0.0, 10.0), 0.0)
                    .size(8.0, 8.0)
                    .fill(theme.text)
                    .border(1.0, theme.well)
                    .radius(1.0),
            )
            .on_drag(move |window: &mut Window, drag, tx| {
                if drag.phase == Phase::Down {
                    drag.data = from as f32;
                    tx.focus(self.key(), false);
                    return;
                }
                let target = f64::from(drag.data)
                    + sign * f64::from(drag.dx) / f64::from(WIDTH) * span as f64;
                self.set_at(window, |p| {
                    let n = (target.round() as u64).min(p.values.shortest);
                    if n == 1 { 0 } else { n }
                });
            })
    }

    fn description(self, p: &Preview) -> String {
        if let Some(input) = &p.invalid[self as usize] {
            return format!("{input} · Invalid");
        }
        let Some(n) = self.value(p) else {
            return "Mixed".into();
        };
        let ms = duration(n, p.revision.rate);
        if p.frames {
            format!("{n} frames · {ms}")
        } else {
            format!("{ms} · {n} frames")
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a handle position on a bounded track. Keyboard entry keeps whole frames"
    )]
    pub(super) fn control(self, p: &Preview, width: f32, theme: &Theme) -> El {
        let name = match self {
            Self::In => "Fade in",
            Self::Out => "Fade out",
        };
        let value = self.description(p);
        let now = self.value(p).unwrap_or_default();
        let max = p.values.shortest.max(1);
        let ratio = now.min(max) as f32 / max as f32;
        let typed = p.typing.as_ref().filter(|(which, _)| *which == self.key());
        let ink = if typed.is_some() {
            theme.progress
        } else {
            theme.text
        };
        let words = typed.map_or_else(
            || {
                if width < WIDTH {
                    value.split(" · ").next().unwrap_or(&value).to_owned()
                } else {
                    value.clone()
                }
            },
            |(_, s)| {
                let unit = if p.frames { "frames" } else { "ms" };
                format!("{s}▏ {unit}")
            },
        );
        let unit = if p.frames {
            1.0
        } else {
            1_000.0 / f64::from(p.revision.rate)
        };
        let help = "Type a value or use the arrows. Shift changes by one frame. Enter applies all sound edits.";
        row()
            .key(self.key())
            .role("slider")
            .label(name)
            .description_static(help)
            .a11y_value(value.as_str())
            .range_value(now.min(max) as f64 * unit, 0.0, max as f64 * unit)
            .range_step(1.0)
            .focus_ring(1.5, 1.0, theme.text)
            .size(width, 28.0)
            .px(8.0)
            .items_center()
            .fill(theme.well)
            .cursor(Cursor::ResizeEw)
            .child(text(name).font(theme::label()).color(theme.text))
            .child(el().grow(1.0))
            .child(
                text(words)
                    .font(theme::label())
                    .color(ink)
                    .shrink()
                    .truncate(),
            )
            .child(
                el().absolute(0.0, 25.0)
                    .size(width * ratio, 3.0)
                    .fill(theme.progress),
            )
            .child(
                el().absolute((width - 4.0) * ratio, 22.0)
                    .size(4.0, 6.0)
                    .fill(theme.text),
            )
            .on_drag(move |window: &mut Window, drag, tx| {
                if drag.phase == Phase::Down {
                    tx.focus(self.key(), false);
                }
                let part = f64::from((drag.x / width).clamp(0.0, 1.0));
                self.set_at(window, |p| {
                    let n = (p.values.shortest as f64 * part).round() as u64;
                    if n == 1 { 0 } else { n }
                });
            })
            .on_step(move |window: &mut Window, by, tx| self.step(window, by, tx.mods().shift))
            .on_step_limit(move |window: &mut Window, last, _| {
                self.set_at(window, |p| if last { p.values.shortest } else { 0 });
            })
            .on_key(move |window: &mut Window, key, tx| self.key_press(window, key, tx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_printed_time_comes_back_to_the_same_frame() {
        for rate in [44_100, 48_000, 96_000, 192_000] {
            for frame in [
                0,
                2,
                3,
                7,
                34,
                49,
                258,
                44_101,
                48_000,
                335_555,
                221_000_001,
            ] {
                let label = duration(frame, rate);
                assert_eq!(
                    parse(label.trim_end_matches(" ms"), rate, false),
                    Some(frame)
                );
            }
        }
        assert_eq!(parse("2.0", 44_100, true), None);
        assert_eq!(parse(".125", 48_000, false), Some(6));
        assert_eq!(parse("10.0009", 48_000, false), None);
    }
}
