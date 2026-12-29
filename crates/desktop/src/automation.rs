//! How long the hand stays on each lane. The choices apply to this
//! performance. Capture remains the only way to write it into the song.

use project::Id;
use rune::{Align, El, Key, KeyEvent, ScrollSpec, Side, Tx, col, el, row, text};
use studio::{Automation, Command};

use crate::{
    Window,
    devices::racks::{Page, View},
    shape,
    theme::{self, Theme},
    transport::{button, list},
    window::Menu,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Back {
    Controls(Id),
    Macros(Id),
}

const MODES: [Automation; 3] = [Automation::Touch, Automation::Latch, Automation::Write];
const CLOSE: &str = "close-automation";

pub(crate) fn held(el: El, on: bool) -> El {
    if on { el.description("Held") } else { el }
}

fn called(mode: Automation) -> &'static str {
    match mode {
        Automation::Touch => "Touch",
        Automation::Latch => "Latch",
        Automation::Write => "Write",
    }
}

fn key(lane: Id, mode: Automation) -> String {
    format!("mode-{lane}-{}", called(mode))
}

impl Window {
    /// Show every lane and its performance setting.
    pub fn show_automation(&mut self) {
        let back = match self.menu {
            Some(Menu::Controls(id)) => Some(Back::Controls(id)),
            Some(Menu::Racks(Page::Macros(View::Knobs(id)))) => Some(Back::Macros(id)),
            _ => None,
        };
        if back.is_some() {
            self.close_controls();
        }
        self.clear_previews();
        self.menu = Some(Menu::Automation(back));
    }

    fn mode_key(&self, at: usize) -> String {
        key(self.control_id(at), self.studio.automation(at))
    }

    fn can_return(&self, at: usize) -> bool {
        self.studio.is_held(at) || self.studio.automation(at) == Automation::Write
    }
}

pub(crate) fn open(window: &mut Window, tx: &mut Tx) {
    window.show_automation();
    let mut lanes = 0..window.studio.project().controls.len();
    let first = lanes.find(|&i| !window.studio.is_inactive(i));
    let focus = first.map_or_else(|| CLOSE.to_owned(), |at| window.mode_key(at));
    tx.focus(focus, true);
}

fn close(window: &mut Window) {
    window.menu = match window.menu {
        Some(Menu::Automation(Some(Back::Controls(id))))
            if window.studio.project().device(id).is_some() =>
        {
            Some(Menu::Controls(id))
        }
        Some(Menu::Automation(Some(Back::Macros(id))))
            if window.studio.project().device(id).is_some() =>
        {
            Some(Menu::Racks(Page::Macros(View::Knobs(id))))
        }
        _ => None,
    };
}

pub(crate) fn transport_key(window: &mut Window, letter: &str, tx: &Tx) -> bool {
    let command = match letter {
        "a" => Command::Return(None),
        " " => Command::PlayOrStop,
        _ => return false,
    };
    if !tx.key_repeat() {
        window.act(command);
    }
    true
}

pub(crate) fn keys(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    if key.is_command('a') && key.mods.shift {
        if !tx.key_repeat() {
            close(window);
        }
        return true;
    }
    if let Key::Text(letter) = &key.key {
        return transport_key(window, letter, tx);
    }
    matches!(key.key, Key::Command(_))
}

/// Beside the lane or a knob. Give a held control back in one action.
pub(crate) fn mode(window: &Window, at: usize, theme: &Theme) -> El {
    mode_for(window, at, "how", theme)
}

/// The same button beside another control of the same lane. Both can be
/// in the window at once, so each place has a key of its own.
pub(crate) fn mode_for(window: &Window, at: usize, place: &str, theme: &Theme) -> El {
    let lane = window.control_id(at);
    let name = window.control_name(at);
    let held = window.studio.is_held(at);
    let mode = window.studio.automation(at);
    let (label, word) = if held {
        (format!("Return {name} to automation"), "Return")
    } else {
        (format!("Automation for {name}"), called(mode))
    };
    let active = held || mode == Automation::Write;
    let chip = button(&format!("{place}-{lane}"), &label, theme)
        .press_on_return()
        .h(20.0)
        .w(48.0)
        .px(3.0)
        .fill(if active { theme.text } else { theme.control })
        .hover_fill(if active {
            theme.quiet
        } else {
            theme.over_control
        })
        .child(text(word).font(theme::small()).color(if active {
            theme.ground
        } else {
            theme.text
        }))
        .disabled(window.studio.is_inactive(at) && !held);
    if held {
        chip.a11y_value("Held")
            .on_press(move |w: &mut Window| w.act(Command::Return(Some(lane))))
    } else {
        chip.a11y_value(word)
            .on_press(move |w: &mut Window, tx: &mut Tx| {
                w.show_automation();
                tx.focus(w.mode_key(at), true);
            })
    }
}

fn label(window: &Window, at: usize, name: &str, theme: &Theme) -> El {
    let studio = &window.studio;
    let value = studio.control_value(at);
    let inactive = studio.is_inactive(at);
    let mut words = value.map_or_else(
        || {
            if inactive {
                "Inactive".into()
            } else {
                "Unknown".into()
            }
        },
        |v| studio.control_words(at, v),
    );
    if studio.is_held(at) {
        words.push_str(" · Held");
    }
    col()
        .grow(1.0)
        .min_w(0.0)
        .child(text(name).font(theme::label()).color(theme.text).truncate())
        .child(
            text(words)
                .font(theme::small())
                .color(theme.quiet)
                .truncate(),
        )
}

fn line(window: &Window, at: usize, theme: &Theme) -> El {
    let studio = &window.studio;
    let lane = window.control_id(at);
    let name = window.control_name(at);
    let value = studio.control_value(at);
    let inactive = studio.is_inactive(at);
    let label = label(window, at, &name, theme);
    let choose = |mode| {
        let selected = mode == studio.automation(at);
        let disabled = inactive || (mode == Automation::Write && value.is_none());
        let word = called(mode);
        let color = if disabled {
            theme.quiet
        } else if selected {
            theme.ground
        } else {
            theme.text
        };
        button(&key(lane, mode), &format!("{word} on {name}"), theme)
            .press_on_return()
            .on_focus_change(move |_: &mut Window, focused, tx| {
                if focused {
                    tx.scroll_into_view(format!("automation-{lane}"));
                }
            })
            .w(56.0)
            .checked(selected)
            .disabled(disabled)
            .fill(if selected && !disabled {
                theme.text
            } else {
                theme.control
            })
            .hover_fill(if selected && !disabled {
                theme.quiet
            } else {
                theme.over_control
            })
            .child(text(word).font(theme::label()).color(color))
            .on_press(move |w: &mut Window| w.act(Command::Mode { lane, mode }))
    };
    let enabled = window.can_return(at);
    let back = button(
        &format!("return-{lane}"),
        &format!("Return {name} to automation"),
        theme,
    )
    .press_on_return()
    .w(64.0)
    .disabled(!enabled)
    .child(text("Return").font(theme::label()).color(if enabled {
        theme.text
    } else {
        theme.quiet
    }))
    .on_press(move |w: &mut Window, tx: &mut Tx| {
        w.act(Command::Return(Some(lane)));
        tx.focus(w.mode_key(at), tx.focus_visible());
    });
    row()
        .key(format!("automation-{lane}"))
        .w_full()
        .h(44.0)
        .px(8.0)
        .gap(4.0)
        .items_center()
        .fill(theme.panel)
        .child(label)
        .child(
            row()
                .gap(2.0)
                .focus_group()
                .focus_group_active(window.mode_key(at))
                .children(MODES.map(choose)),
        )
        .child(back)
}

pub(crate) fn view(window: &Window, height: f32, theme: &Theme) -> El {
    let count = window.studio.project().controls.len();
    let enabled = (0..count).any(|i| window.can_return(i));
    let all = button("return-all", "Return all to automation", theme)
        .press_on_return()
        .disabled(!enabled)
        .child(
            text("Return all   A")
                .font(theme::label())
                .color(if enabled { theme.text } else { theme.quiet }),
        )
        .on_press(|w: &mut Window| w.act(Command::Return(None)));
    let done = button(CLOSE, "Close automation", theme)
        .press_on_return()
        .child(shape::close(theme.text))
        .on_press(close);
    let header = row()
        .w_full()
        .items_center()
        .gap(6.0)
        .child(
            text("Automation")
                .font(theme::title())
                .color(theme.text)
                .a11y_hidden(),
        )
        .child(el().grow(1.0))
        .child(all)
        .child(done);
    let rows = col()
        .key("automation-list")
        .w_full()
        .gap(2.0)
        .max_h((((height - 136.0) / 46.0).floor() * 46.0 + 22.0).max(44.0))
        .scroll(ScrollSpec::default())
        .children((0..count).map(|at| line(window, at, theme)));
    let empty = (count == 0).then(|| text("No lanes").font(theme::label()).color(theme.quiet));
    list("automation", "project", (Side::Bottom, Align::End), theme)
        .role("dialog")
        .label("Automation")
        .modal(true, close)
        .w(496.0)
        .gap(8.0)
        .child(header)
        .children(empty)
        .child(rows)
}
