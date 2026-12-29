//! Preview note starts on the current grid. The song changes only on Apply.

mod controls;

use controls::Field;
use project::{Chord, Hit, Swing};
use rune::{Align, El, Side, Tx, el, row, text};

use super::{Theme, Window, button, groove::Amounts, theme};
use crate::transport;

const STRENGTH: &str = "quantize-strength";
const TIMING: &str = "groove-timing";
pub(super) const WIDTH: f32 = 238.0;

/// There is a stop for exactly 2:1 between 66% and 67%.
const TRIPLET: u8 = 17;
const LAST: u8 = 26;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Settings {
    strength: u8,
    swing: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            strength: 100,
            swing: 0,
        }
    }
}

fn position(stop: u8) -> Swing {
    match stop.cmp(&TRIPLET) {
        std::cmp::Ordering::Less => Swing::Percent(50 + stop),
        std::cmp::Ordering::Equal => Swing::TwoThirds,
        std::cmp::Ordering::Greater => Swing::Percent(49 + stop),
    }
}

impl Settings {
    pub(super) fn change(self, window: &Window) -> Chord {
        let swing = if window.edit_grid.swing() {
            position(self.swing)
        } else {
            Swing::Percent(50)
        };
        Chord::Quantize {
            step: window.note_step(),
            strength: self.strength,
            swing,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Grid(Settings),
    Groove(Amounts),
}

/// Recalculate on a change of settings. A moving playhead gets the same
/// picture as before, without having to fit the chords all over again.
pub(crate) struct Preview {
    mode: Mode,
    digits: String,
    after: Result<Vec<Hit>, &'static str>,
    moved: usize,
}

impl Preview {
    pub(super) fn hits(&self) -> Option<&[Hit]> {
        self.after.as_deref().ok()
    }
}

fn set(window: &mut Window, mode: Mode) {
    let Some(open) = &window.open else { return };
    if open.timing.as_ref().is_some_and(|p| p.mode == mode) || open.selected.is_empty() {
        return;
    }
    let song = window.studio.project();
    let after = match mode {
        Mode::Grid(settings) => song.preview_chord(&open.selected, settings.change(window)),
        Mode::Groove(amounts) => {
            let Some(pattern) = &window.groove else {
                return;
            };
            song.preview_groove(
                &open.selected,
                &pattern.groove,
                amounts.timing,
                amounts.velocity,
            )
        }
    };
    let moved = after.as_ref().map_or(0, |hits| {
        hits.iter()
            .zip(&open.selected)
            .filter(|(a, b)| a.note.at != b.note.at || a.note.velocity != b.note.velocity)
            .count()
    });
    let Some(open) = &mut window.open else { return };
    open.held = None;
    open.typed.clear();
    open.timing = Some(Preview {
        mode,
        after,
        moved,
        digits: String::new(),
    });
}

impl Window {
    /// Inspect the timing of the current selection.
    pub fn show_quantize(&mut self) {
        set(self, Mode::Grid(self.quantize));
    }

    /// Preview a copied groove on the current selection.
    pub fn show_groove(&mut self) {
        if let Some(pattern) = &self.groove {
            set(self, Mode::Groove(pattern.amounts));
        }
    }
}

pub(super) fn show_groove(window: &mut Window, tx: &mut Tx) {
    window.show_groove();
    tx.focus(TIMING, true);
}

pub(super) fn show(window: &mut Window, tx: &mut Tx) {
    window.show_quantize();
    tx.focus(STRENGTH, true);
}

pub(crate) fn close(window: &mut Window, tx: &mut Tx) {
    if let Some(open) = &mut window.open {
        open.timing = None;
    }
    tx.focus("notes", true);
}

fn apply(window: &mut Window, tx: &mut Tx) {
    let Some(preview) = window.open.as_ref().and_then(|o| o.timing.as_ref()) else {
        return;
    };
    if preview.after.is_err() {
        return;
    }
    let mode = preview.mode;
    close(window, tx);
    match mode {
        Mode::Grid(settings) => {
            window.quantize = settings;
            window.change_chord(settings.change(window));
        }
        Mode::Groove(amounts) => window.apply_groove(amounts),
    }
}

impl Preview {
    fn message(&self, count: usize) -> String {
        let (plural, singular) = match self.mode {
            Mode::Grid(_) => ("move", "moves"),
            Mode::Groove(_) => ("change", "changes"),
        };
        let moved = self.moved;
        match self.after {
            Err(why) => why.to_owned(),
            Ok(_) if moved == 0 => format!("No notes {plural}"),
            Ok(_) if count == 1 => format!("One note {singular}"),
            Ok(_) if moved == 1 => format!("1 of {count} notes {singular}"),
            Ok(_) => format!("{moved} of {count} notes {plural}"),
        }
    }
}

pub(crate) fn view(window: &Window, theme: &Theme) -> Option<El> {
    let open = window.open.as_ref()?;
    let preview = open.timing.as_ref()?;
    let message = preview.message(open.selected.len());
    let panel = transport::list(
        "timing-preview",
        "close-notes",
        (Side::Top, Align::End),
        theme,
    )
    .role("dialog")
    .w(WIDTH + 22.0)
    .gap(7.0)
    .modal_tx(true, close);
    let title = |what: &str, grid: &str| {
        text(format!("{what}  ·  {grid}"))
            .font(theme::title())
            .color(theme.text)
    };
    let (panel, action) = match preview.mode {
        Mode::Grid(settings) => (
            panel
                .label("Quantize notes")
                .child(title("Quantize", window.edit_grid.note_label()))
                .child(Field::Strength.control(window, settings.strength, theme))
                .child(Field::Swing.control(window, settings.swing, theme)),
            "Apply quantize",
        ),
        Mode::Groove(amounts) => {
            let pattern = window.groove.as_ref()?;
            let heading = row()
                .items_center()
                .w_full()
                .child(title("Groove", pattern.grid))
                .child(el().grow(1.0))
                .child(
                    text(&pattern.summary)
                        .font(theme::small())
                        .color(theme.quiet),
                );
            (
                panel
                    .label("Groove")
                    .child(heading)
                    .child(pattern.diagram(window, theme))
                    .child(Field::Timing.control(window, amounts.timing, theme))
                    .child(Field::Velocity.control(window, amounts.velocity, theme)),
                "Apply to notes",
            )
        }
    };
    let controls = row()
        .items_center()
        .gap(6.0)
        .w_full()
        .child(el().grow(1.0))
        .child(
            button("cancel-timing", "Cancel", theme)
                .press_on_return()
                .child(text("Cancel").font(theme::label()).color(theme.text))
                .on_press(close),
        )
        .child(
            button("apply-timing", action, theme)
                .disabled(preview.after.is_err())
                .press_on_return()
                .fill(theme.on)
                .child(text("Apply").font(theme::label()).color(theme.text))
                .on_press(apply),
        );
    Some(
        panel
            .child(
                text(&message)
                    .key("timing-summary")
                    .role("status")
                    .font(theme::small())
                    .color(theme.quiet),
            )
            .child(controls),
    )
}
