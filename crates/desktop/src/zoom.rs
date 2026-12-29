//! The two editors have their own scales. In each, change the scale
//! and the scroll offset together so the point under the fingers stays put.

use rune::{El, MagnifyEvent, Tx, row, text};

use crate::{
    Window,
    arrangement::HEADER,
    notes::{KEYS, beats},
    theme::Theme,
    transport::{button, word},
};

#[derive(Clone, Copy)]
pub(crate) enum Timeline {
    Arrangement,
    Clip,
}

impl Timeline {
    const fn key(self) -> &'static str {
        match self {
            Self::Arrangement => "arrangement",
            Self::Clip => "notes",
        }
    }

    const fn margin(self) -> f32 {
        match self {
            Self::Arrangement => HEADER,
            Self::Clip => KEYS,
        }
    }

    fn selection(self, window: &Window) -> Option<f32> {
        let first = match self {
            Self::Arrangement => window.arranged.selected.iter().map(|(_, p)| p.at).min(),
            Self::Clip => window
                .open
                .as_ref()?
                .selected
                .iter()
                .map(|hit| hit.note.at)
                .min(),
        };
        first.map(beats)
    }

    fn scale(self, window: &mut Window, factor: f32) -> Option<(f32, f32)> {
        let (scale, min) = match self {
            Self::Arrangement => (window.arranged.scale()?, 1.0),
            Self::Clip => {
                let open = window.open.as_mut()?;
                if open.held.is_some() {
                    return None;
                }
                open.leave_fit();
                (&mut open.beat, 8.0)
            }
        };
        let old = *scale;
        *scale = (old * factor).clamp(min, 4_096.0);
        Some((old, *scale))
    }

    pub(crate) fn magnify(self, event: MagnifyEvent, tx: &mut Tx) -> bool {
        if event.x < self.margin() || event.cancelled {
            return false;
        }
        self.zoom(1.0 + event.delta, Some(event.x - self.margin()), tx);
        true
    }

    pub(crate) fn step(self, closer: bool, tx: &mut Tx) {
        self.zoom(if closer { 2.0 } else { 0.5 }, None, tx);
    }

    /// A pointer is in viewport coordinates, a selected item is in song
    /// coordinates. Without either, keep the middle in view.
    fn zoom(self, factor: f32, x: Option<f32>, tx: &mut Tx) {
        if !factor.is_finite() || (factor - 1.0).abs() < f32::EPSILON {
            return;
        }
        tx.instant();
        tx.read_scroll_offset(self.key(), move |window: &mut Window, scroll, tx| {
            let Some(scroll) = scroll else { return };
            let Some((before, after)) = self.scale(window, factor) else {
                return;
            };
            let [left, top] = scroll.offset;
            let room = (scroll.viewport[0] - self.margin()).max(0.0);
            let selected = self.selection(window).map(|at| at * before - left);
            let anchor = x.or_else(|| selected.filter(|point| (0.0..=room).contains(point)));
            let anchor = anchor.unwrap_or(room / 2.0);
            let to = (left + anchor) * (after / before) - anchor;
            let limit = ((scroll.max[0] + room) * (after / before) - room).max(0.0);
            match (self, &mut window.open) {
                (Self::Arrangement, _) => {
                    let arranged = &mut window.arranged;
                    arranged.prepare_scroll(to.min(limit), scroll.viewport[0]);
                }
                (Self::Clip, Some(open)) => {
                    open.place_head(&window.studio);
                    open.prepare_scroll(to.min(limit));
                }
                (Self::Clip, None) => {}
            }
            tx.instant();
            tx.scroll_to_instant(self.key(), to.max(0.0), top);
        });
    }
}

pub(crate) fn clip_buttons(compact: bool, theme: &Theme) -> El {
    controls(compact, false, theme)
}

pub(crate) fn clip_keys(theme: &Theme) -> El {
    controls(false, true, theme)
}

fn controls(compact: bool, beside: bool, theme: &Theme) -> El {
    let press = |key: &str, name: &str, words: &str, closer| {
        button(key, name, theme)
            .size(
                if beside { 32.0 } else { 24.0 },
                if beside { 32.0 } else { 24.0 },
            )
            .px(0.0)
            .radius(theme.edge(if beside { 5.0 } else { 3.0 }))
            .press_fill(theme.on)
            .press_on_return()
            .child(if !beside {
                text(words).font(theme.label()).color(theme.text)
            } else if closer {
                crate::glyph::add(theme.text)
            } else {
                crate::glyph::minus(theme.text)
            })
            .on_press(move |_: &mut Window, tx: &mut Tx| Timeline::Clip.step(closer, tx))
    };
    row()
        .items_center()
        .gap(4.0)
        .children((!compact).then(|| word("Zoom", theme)))
        .child(press("clip-wider", "Zoom out of clip", "−", false))
        .child(press("clip-closer", "Zoom in on clip", "+", true))
}
