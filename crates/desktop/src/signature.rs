//! The time signature in the transport. It is the one of the bar that the song is in, and
//! setting it holds from there on.

use project::Edit;
use rune::{El, HasPopup, Key, KeyEvent, Tx, row, text};
use studio::{Command, read_signature, signature};
use timing::Meter;

use crate::{
    Window,
    theme::{Look, Theme},
    window::Menu,
};

/// What the field is known by.
pub(crate) const FIELD: &str = "signature";

/// The usual ones. Any other can be typed.
pub(crate) const USUAL: [(u8, u8); 8] = [
    (2, 4),
    (3, 4),
    (4, 4),
    (5, 4),
    (6, 8),
    (7, 8),
    (9, 8),
    (12, 8),
];

impl Window {
    /// The bar that the song is in, or starts in, and its time signature.
    fn bar_and_meter(&self) -> (i64, Meter) {
        let meters = self.studio.meters();
        let bar = meters.bar_at(self.studio.position()).unwrap_or(0);
        (bar, meters.meter_in(bar))
    }

    /// What it takes to have a time signature from there on.
    pub(crate) fn signed(&self, meter: Meter) -> Command {
        let bar = u32::try_from(self.bar_and_meter().0).unwrap_or(0);
        let meter = Some(meter);
        Command::Edit(Edit::Meter { bar, meter })
    }

    pub(crate) fn has_meter(&self, meter: Meter) -> bool {
        self.bar_and_meter().1 == meter
    }

    fn key_on_signature(&mut self, key: &KeyEvent, _: &mut Tx) -> bool {
        let typed = &mut self.signature;
        match &key.key {
            Key::Text(text) if text.chars().all(|c| c.is_ascii_digit() || c == '/') => {
                typed.push_str(text);
            }
            Key::Backspace if typed.pop().is_some() => {}
            Key::Enter if !typed.is_empty() => {
                if let Some(meter) = read_signature(&std::mem::take(typed)) {
                    self.act(self.signed(meter));
                }
            }
            Key::Escape if !typed.is_empty() => typed.clear(),
            _ => return false,
        }
        true
    }
}

pub(crate) fn field(window: &Window, theme: &Theme) -> El {
    let words = if window.signature.is_empty() {
        signature(window.bar_and_meter().1)
    } else {
        window.signature.clone()
    };
    row()
        .key(FIELD)
        .role("button")
        .label("Time signature")
        .a11y_value(words.as_str())
        .has_popup(HasPopup::Menu)
        .expanded(window.menu == Some(Menu::Signature))
        .focusable(true)
        .focus_ring(1.5, -1.0, theme.text)
        .w(44.0)
        .h(36.0)
        .radius(theme.edge(6.0))
        .items_center()
        .justify_center()
        .fill(if theme.look == Look::Folio {
            theme.panel
        } else {
            theme.well
        })
        .press_fill(theme.on)
        .hover_fill(theme.over_control)
        .child(text(words.as_str()).font(theme.number()).color(theme.text))
        .on_press(|window: &mut Window, tx: &mut Tx| {
            window.signature.clear();
            window.open_menu(Menu::Signature, tx);
        })
        .on_key(|window: &mut Window, key, tx| window.key_on_signature(key, tx))
}
