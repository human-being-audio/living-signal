//! The same keys move through actions on clips and notes.

use rune::{Align, El, Key, ScrollSpec, Side, Tx, col, el, text};

use crate::{
    Window,
    theme::{self, Theme},
    transport::{self, button},
};

#[cfg(target_os = "macos")]
const COMMAND: &str = "⌘";
#[cfg(not(target_os = "macos"))]
const COMMAND: &str = "Ctrl+";

pub(crate) trait Action: Copy + 'static {
    fn checked(self, _window: &Window) -> Option<bool> {
        None
    }
    /// An action specific to one kind of selection can leave room for
    /// the usual commands when there is nothing it could act on.
    fn hide_when_disabled(self) -> bool {
        false
    }
    fn available(self, window: &Window) -> bool;
    fn perform(self, window: &mut Window, tx: &mut Tx);
}

pub(crate) struct Menu<A: Action> {
    pub(crate) key: &'static str,
    pub(crate) name: &'static str,
    pub(crate) choices: &'static [(A, &'static str, &'static str)],
    pub(crate) breaks: &'static [usize],
    pub(crate) close: fn(&mut Window, &mut Tx),
    pub(crate) side: Side,
}

impl<A: Action> Menu<A> {
    /// Keep availability, shortcuts and the effect identical to the toolbar.
    pub(crate) fn contextual(&self, w: &Window, p: &mut crate::context::Popup) {
        for (i, &(action, label, keys)) in self.choices.iter().enumerate() {
            let enabled = action.available(w);
            if !enabled && action.hide_when_disabled() {
                continue;
            }
            if self.breaks.contains(&i) {
                p.section();
            }
            let hint = action.checked(w).map_or_else(
                || shortcut(keys),
                |on| {
                    if on {
                        "On".to_owned()
                    } else {
                        "Off".to_owned()
                    }
                },
            );
            p.item(label, hint, enabled, move |w, tx| {
                if action.available(w) {
                    action.perform(w, tx);
                }
            });
        }
    }

    fn item(&self, index: usize) -> String {
        format!("{}-{index}", self.key)
    }

    pub(crate) fn first(&self, window: &Window, tx: &mut Tx) {
        self.seek(window, tx, self.choices.len() - 1, 1);
    }

    fn seek(&self, window: &Window, tx: &mut Tx, start: usize, by: usize) {
        let len = self.choices.len();
        for i in 1..=len {
            let next = (start + i * by) % len;
            if self.choices[next].0.available(window) {
                tx.focus(self.item(next), true);
                tx.scroll_into_view(self.item(next));
                break;
            }
        }
    }

    pub(crate) fn view(
        &'static self,
        window: &Window,
        room: f32,
        title: &str,
        theme: &Theme,
    ) -> El {
        let outer = transport::list(
            &format!("{}-popup", self.key),
            self.key,
            (self.side, Align::Start),
            theme,
        )
        .w(258.0)
        .max_h(room.max(84.0))
        .modal_tx(true, self.close)
        .child(
            text(title)
                .font(theme::small())
                .color(theme.quiet)
                .truncate(),
        );
        let mut list = col()
            .key(format!("{}-operations", self.key))
            .role("menu")
            .label(self.name)
            .w_full()
            .shrink()
            .min_h(0.0)
            .gap(2.0)
            .scroll(ScrollSpec::default());
        for (index, &(action, name, keys)) in self.choices.iter().enumerate() {
            let enabled = action.available(window);
            if !enabled && action.hide_when_disabled() {
                continue;
            }
            if self.breaks.contains(&index) {
                list = list.child(el().w_full().h(1.0).fill(theme.line));
            }
            let color = if enabled { theme.text } else { theme.quiet };
            let shortcut = shortcut(keys);
            let item = button(&self.item(index), name, theme);
            let (item, detail) = if let Some(on) = action.checked(window) {
                let state = if on { "On" } else { "Off" };
                (
                    item.role("menuitemcheckbox")
                        .checked(on)
                        .a11y_value(state)
                        .fill(if on { theme.on } else { theme.control }),
                    state,
                )
            } else {
                (
                    item.role("menuitem").shortcut_hint(shortcut.as_str()),
                    shortcut.as_str(),
                )
            };
            list = list.child(
                item.disabled(!enabled)
                    .press_on_return()
                    .w_full()
                    .justify_start()
                    .child(text(name).font(theme::label()).color(color))
                    .child(el().grow(1.0))
                    .child(text(detail).font(theme::small()).color(theme.quiet))
                    .on_key(move |window: &mut Window, key, tx| {
                        let end = self.choices.len() - 1;
                        let (start, by) = match key.key {
                            Key::Up => (index, end),
                            Key::Down => (index, 1),
                            Key::Home => (end, 1),
                            Key::End => (0, end),
                            _ => return false,
                        };
                        self.seek(window, tx, start, by);
                        true
                    })
                    .on_press(move |window: &mut Window, tx: &mut Tx| {
                        (self.close)(window, tx);
                        action.perform(window, tx);
                    }),
            );
        }
        outer.child(list)
    }
}

fn shortcut(keys: &str) -> String {
    if keys.len() == 1 || keys.starts_with("Shift+") {
        format!("{COMMAND}{keys}")
    } else {
        keys.to_owned()
    }
}
