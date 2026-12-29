//! Shared marks, typing and presets for the two sound sliders.
use super::{Preview, Theme, panel::WIDTH};
use crate::{theme, transport::button};
use rune::{Cursor, El, el, row, text};

pub(super) const TRACK: f32 = WIDTH - 3.0 * 46.0;

pub(super) struct Slider {
    pub key: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    pub help: &'static str,
    pub neutral: f32,
}

impl Slider {
    pub(super) fn view(self, p: &Preview, theme: &Theme, position: f32, value: String) -> El {
        let typed = p.typing.as_ref().filter(|(key, _)| *key == self.key);
        let ink = if typed.is_some() {
            theme.progress
        } else {
            theme.text
        };
        let words = typed.map_or_else(
            || value.clone(),
            |(_, s)| {
                let unit = if s.contains(['/', '%']) {
                    ""
                } else {
                    self.unit
                };
                format!("{s}▏{unit}")
            },
        );
        row()
            .key(self.key)
            .role("slider")
            .label(self.label)
            .description_static(self.help)
            .help(self.help)
            .a11y_value(value)
            .range_step(1.0)
            .focus_ring(1.5, 1.0, theme.text)
            .size(TRACK, 28.0)
            .px(8.0)
            .items_center()
            .fill(theme.well)
            .cursor(Cursor::ResizeEw)
            .child(text(self.label).font(theme::label()).color(theme.text))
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
                    .size(TRACK * position, 3.0)
                    .fill(theme.progress),
            )
            .child(
                el().absolute((TRACK - 1.0) * self.neutral, 22.0)
                    .size(1.0, 6.0)
                    .fill(theme.quiet),
            )
            .child(
                el().absolute((TRACK - 4.0) * position, 22.0)
                    .size(4.0, 6.0)
                    .fill(theme.text),
            )
    }
}

pub(super) fn preset(
    key: &'static str,
    name: &'static str,
    words: &'static str,
    on: bool,
    theme: &Theme,
) -> El {
    let preset = button(key, name, theme)
        .size(42.0, 28.0)
        .px(0.0)
        .checked(on)
        .press_on_return()
        .help(name)
        .fill(if on { theme.on } else { theme.well })
        .child(text(words).font(theme::label()).color(theme.text));
    if on {
        preset.child(el().absolute(10.0, 24.0).size(22.0, 2.0).fill(theme.text))
    } else {
        preset
    }
}
