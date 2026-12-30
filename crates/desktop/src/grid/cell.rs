use super::{Does, El, ROW, Theme, Window, row, theme};
/// Something in the grid that can be pressed.
pub(super) struct Cell {
    pub(super) key: String,
    /// For those who can't see it.
    pub(super) name: String,
    pub(super) width: f32,
    pub(super) does: Does,
}

impl Cell {
    /// The gap around a cell is part of it, so that there is nothing between two
    /// of them to hit by mistake.
    pub(super) fn view(self, window: &Window, theme: &Theme) -> El {
        let Self {
            key,
            name,
            width,
            does,
        } = self;
        let cell = row()
            .key(key)
            .role("button")
            .label(name)
            .focusable(true)
            .press_on_return()
            .focus_ring(1.5, -1.0, theme.text)
            .w(width)
            .h(ROW)
            .px(7.0)
            .gap(6.0)
            .items_center()
            .fill(if theme.look == theme::Look::Folio {
                theme.panel
            } else {
                theme.control
            })
            .hover_fill(theme.over_control)
            .radius(if theme.look == theme::Look::Orbit {
                6.0
            } else {
                0.0
            })
            .border(1.0, theme.ground);
        window.on_stage(cell, does, theme)
    }
}

impl Cell {
    pub(super) fn slot(
        window: &Window,
        track: usize,
        index: usize,
        called: &str,
        place: bool,
        does: Does,
    ) -> (Self, f32) {
        let (width, height) = if window.roll_expanded() {
            (super::launch_width(window), 34.)
        } else if place {
            (super::TRACK - ROW, ROW)
        } else {
            (super::TRACK, ROW)
        };
        (
            Self {
                key: super::slot_key(window, track, index),
                name: window.labels.slot(track, index, called),
                width,
                does,
            },
            height,
        )
    }
}
