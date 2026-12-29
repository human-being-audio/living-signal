//! Keep an incomplete number local. Changing the tuning never
//! restarts the worker or changes the song under the player.

use rune::{El, TextEdit, row, text, text_input};

use super::{Preview, Studio, WAVE, Window, panel::word};
use crate::{
    theme::{self, Theme},
    transport::button,
};

pub(super) struct Tuner {
    edit: TextEdit,
    last: String,
    cents: i16,
    pub invalid: Option<&'static str>,
}

impl Tuner {
    pub(super) fn new(cents: Option<i16>) -> Self {
        let cents = cents.unwrap_or_default();
        let last = cents.to_string();
        let mut edit = TextEdit::new(last.clone());
        edit.anchor = 0;
        Self {
            edit,
            last,
            cents,
            invalid: None,
        }
    }
}

impl Preview {
    pub(super) fn read_tuning(&mut self) {
        let field = &mut self.tuner;
        if self.draft.tuning().is_none() || field.edit.text == field.last {
            return;
        }
        field.last.clone_from(&field.edit.text);
        self.error = None;
        let Ok(value) = field.last.trim().parse::<i16>() else {
            field.invalid = Some("Enter a whole number of cents from −1,200 to 1,200");
            return;
        };
        field.invalid = self.draft.keep_pitch(Some(value)).err();
        if field.invalid.is_none() {
            field.cents = value;
            self.dirty = self.draft.edited();
        }
    }

    pub(super) fn toggle_pitch(&mut self, studio: &mut Studio) {
        let cents = self.draft.tuning().is_none().then_some(self.tuner.cents);
        self.error = self.draft.keep_pitch(cents).err();
        self.tuner = Tuner::new(Some(self.tuner.cents));
        self.dirty = self.draft.edited();
        self.prepare(studio);
    }
}

pub(super) fn toggle(p: &Preview, theme: &Theme) -> El {
    let on = p.draft.tuning().is_some();
    let help = "Keep pitch when speed changes. Press P on the waveform to switch. Tune in cents. Linked recordings share one tuning.";
    word("anchor-pitch", "Keep pitch", true, theme)
        .help(help)
        .description_static(help)
        .checked(on)
        .gap(4.0)
        .fill(if on { theme.on } else { theme.well })
        .children(on.then(|| {
            text("✓")
                .font(theme::label())
                .color(theme.text)
                .a11y_hidden()
        }))
        .on_press(|w: &mut Window| {
            if let Some(p) = &mut w.anchors {
                p.toggle_pitch(&mut w.studio);
            }
        })
}

pub(super) fn controls(p: &Preview, cents: i16, theme: &Theme) -> El {
    let help = "Tune in whole cents from −1,200 to 1,200. A semitone is 100 cents.";
    let input = text_input(&p.tuner.edit, theme::label())
        .key("anchor-cents")
        .label("Tune in cents")
        .description_static(help)
        .help(help)
        .single_line()
        .size(62.0, 24.0)
        .px(6.0)
        .fill(theme.ground)
        .color(theme.text)
        .border(1.0, theme.line)
        .focus_ring(1.5, 1.0, theme.text)
        .on_edit_opt(|w: &mut Window| Some(&mut w.anchors.as_mut()?.tuner.edit))
        .on_submit(|w: &mut Window, tx| {
            if let Some(p) = &mut w.anchors {
                p.read_tuning();
                if p.tuner.invalid.is_none() {
                    tx.focus(WAVE, true);
                }
            }
        });
    let step = |up| {
        let (key, name, sign, by) = if up {
            ("anchor-up", "Raise by one cent", "+", 1)
        } else {
            ("anchor-down", "Lower by one cent", "−", -1)
        };
        let enabled = p.tuner.invalid.is_none() && (-1200..=1200).contains(&(cents + by));
        button(key, name, theme)
            .w(24.0)
            .help(name)
            .press_on_return()
            .disabled(!enabled)
            .fill(theme.well)
            .child(text(sign).font(theme::label()).color(if enabled {
                theme.text
            } else {
                theme.quiet
            }))
            .on_press(move |w: &mut Window| {
                if let Some(p) = &mut w.anchors
                    && let Some(now) = p.draft.tuning()
                {
                    p.tuner
                        .edit
                        .replace_text((now + by).clamp(-1200, 1200).to_string());
                    p.read_tuning();
                }
            })
    };
    row()
        .items_center()
        .gap(4.0)
        .child(text("Tune").font(theme::label()).color(theme.text))
        .child(step(false))
        .child(input)
        .child(step(true))
        .child(text("cents").font(theme::small()).color(theme.quiet))
}
