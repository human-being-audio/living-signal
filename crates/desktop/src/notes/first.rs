//! One way into the existing note editor from an empty song.

use project::Edit;
use rune::{El, Shape, Tx, canvas_with, col, el, row, text};
use studio::Command;

use super::{Open, Window, inspector};
use crate::{
    arrangement, glyph, grid,
    theme::{self, Look, Theme},
    transport::{self, button},
    window::{Showing, Stage},
};

const START: &str = "first-clip";
pub(super) const STRIP: f32 = 48.0;

fn available(window: &Window) -> bool {
    window.stage == Stage::Play
        && window.chain.is_none()
        && window.open.is_none()
        && window.studio.project().can_begin_clip()
}

pub(crate) fn focus(window: &Window, tx: &mut Tx) {
    if available(window) && window.menu.is_none() && !window.is_searching() {
        tx.focus(START, true);
    }
}

impl Window {
    /// Open a bar on the first track, without starting playback.
    pub fn first_clip(&mut self) {
        if !available(self) {
            return;
        }
        let at = (self.showing == Showing::Arrangement).then(|| self.studio.start());
        self.act(Command::Edit(Edit::FirstClip { at }));
        if self.studio.project().clips.len() == 1 {
            if let Some(placed) = self.studio.project().tracks[0].placements.first().copied() {
                self.open_placement((0, placed));
            } else {
                self.open_clip(0);
                self.keep_slot(0, 0, true);
            }
            if let Some(open) = &mut self.open {
                open.expanded = true;
            }
        }
    }
}

/// A quiet registration grid on the empty Launcher. No slots or
/// notes until the player chooses New clip.
fn matrix(theme: &Theme) -> El {
    let ink = theme.quiet.alpha(0.14);
    let look = theme.look;
    canvas_with(move |[w, h], _| {
        let mut drawing = Shape::new();
        for y in 0..128_u16 {
            let top = f32::from(y) * 24.0 + 12.0;
            if top >= h {
                break;
            }
            if look == Look::Folio {
                if y % 8 < 5 {
                    drawing = drawing.rect([0., top, w, 1.], ink);
                }
                continue;
            }
            for x in 0..256_u16 {
                let left = f32::from(x) * 24.0 + 12.0;
                if left >= w {
                    break;
                }
                drawing = match look {
                    Look::Relay if x % 4 == 0 && y % 4 == 0 => drawing
                        .rect([left - 3., top, 7., 1.], ink)
                        .rect([left, top - 3., 1., 7.], ink),
                    Look::Orbit if x % 2 == y % 2 => {
                        drawing.rounded_rect([left, top, 2., 2.], 1., ink)
                    }
                    Look::Orbit => drawing,
                    _ => drawing.rect([left, top, 1.5, 1.5], ink),
                };
            }
        }
        drawing
    })
    .absolute(0.0, 0.0)
    .w_full()
    .h_full()
    .a11y_hidden()
}

/// Repeat the first action's four attacks in the track header.
fn motif(t: &Theme, ink: rune::Color) -> El {
    if t.look == Look::Original {
        return glyph::keys(ink);
    }
    let mut shape = Shape::new();
    for (n, y) in (0..4_u8).zip([10., 4., 13., 7.]) {
        let x = 8. * f32::from(n);
        shape = match t.look {
            Look::Relay => shape
                .rect([x, y, 5., 12.], ink)
                .rect([x, y - 4., 5., 2.], ink),
            Look::Folio => shape
                .rounded_rect([x, y + 6., 6., 6.], 3., ink)
                .rect([x + 4.5, y - 3., 1.5, 12.], ink),
            _ => shape.rounded_rect([x, y - 2., 6., 16.], 3., ink),
        };
    }
    rune::canvas(shape).size(30., 28.).a11y_hidden()
}

pub(crate) fn start(window: &Window, (width, height): (f32, f32), theme: &Theme) -> Option<El> {
    if !available(window) {
        return None;
    }
    let (left, top, where_to) = match window.showing {
        Showing::Launcher => (grid::SCENES, transport::HEIGHT, "Scene 1"),
        Showing::Arrangement => (
            arrangement::HEADER,
            transport::HEIGHT + crate::ruler::RULER,
            "Start",
        ),
    };
    let action = button(START, "New clip", theme)
        .on_mount(|window: &mut Window, tx| focus(window, tx))
        .press_on_return()
        .description(format!(
            "One bar on a new Bass track at {where_to}. Enter opens the notes."
        ))
        .help("New clip")
        .h(68.0)
        .w(252.0)
        .radius(theme.edge(10.0))
        .focus_ring(1.5, 4.0, theme.text)
        .focus_ring_radius(theme.edge(11.0))
        .fill(theme.text)
        .hover_fill(theme.over_key())
        .press_fill(theme.quiet)
        .gap(18.0)
        .child(motif(theme, theme.well))
        .child(
            col()
                .gap(1.0)
                .w(96.0)
                .child(text("New clip").font(theme.heading()).color(theme.well))
                .child(text("Bass · 1 bar").font(theme.label()).color(theme.well))
                .a11y_hidden(),
        )
        .child(
            row()
                .px(6.0)
                .h(24.0)
                .items_center()
                .radius(theme.edge(5.0))
                .border(1.0, theme.well.alpha(0.45))
                .child(text("Enter").font(theme.keycap()).color(theme.well))
                .a11y_hidden(),
        )
        .on_press(move |window: &mut Window, tx: &mut Tx| {
            if !tx.key_repeat() {
                window.first_clip();
                if window.open.is_some() {
                    super::layout::prepare(window, tx);
                    tx.focus("notes", true);
                }
            }
        });
    let left = left + crate::library::width(window, width);
    let w = width - left;
    let h = height - top;
    let action = crate::library::first(window, action, theme);
    if window.showing == Showing::Launcher {
        Some(
            el().absolute(left, top)
                .size(w, h)
                .fill(theme.instrument().ground)
                .child(matrix(theme))
                .child(action.absolute((w / 2.0 - 126.0).round(), (h / 2.0 - 34.0).round())),
        )
    } else {
        Some(action.absolute(
            (width.midpoint(left) - 126.0).round(),
            (height.midpoint(top) - 34.0).round(),
        ))
    }
}

pub(super) fn strip(window: &Window, open: &Open, beside: bool, theme: &Theme) -> Option<El> {
    if !open.expanded {
        return None;
    }
    let song = window.studio.project();
    let origin = open.track(window);
    let track = origin.and_then(|t| song.tracks.get(t));
    let paint = open.paint(window, theme);
    let instrument = origin
        .and_then(|i| window.studio.names().get(i))
        .and_then(|d| d.first())
        .map_or("", |(name, _)| name.as_str());
    let launcher = open.slot(window);
    let name = launcher.map_or_else(
        || {
            if origin.is_some() {
                "Arrangement"
            } else {
                "Clip time"
            }
        },
        |(_, row)| song.scenes[row].name.as_str(),
    );
    let title = origin.map_or(song.clips[open.clip].name.as_str(), |i| {
        window.labels.tracks[i].as_str()
    });
    let margin = beside && theme.look == Look::Folio;
    let (wide, show_scope) = strip_room(window, beside, launcher.is_some());
    let title = row()
        .key("first-title")
        .w(wide)
        .h_full()
        .px(12.0)
        .items_center()
        .gap(10.0)
        .border_sides(
            if margin {
                [0., 0., 0., 1.]
            } else {
                [0., 1., 0., 0.]
            },
            theme.line,
        )
        .child(motif(theme, paint.drawn))
        .child(
            col()
                .grow(1.)
                .min_w(56.0)
                .shrink()
                .child(text(title).font(theme.title()).truncate().color(theme.text))
                .child(
                    text(instrument)
                        .font(theme::small())
                        .truncate()
                        .color(theme.quiet),
                ),
        )
        .children((wide >= inspector::WIDTH).then(|| {
            text(name)
                .font(theme.label())
                .truncate()
                .color(theme.quiet)
                .max_w(90.0)
        }));
    let controls = strip_controls(window, open, beside, theme);
    let scope = window
        .scopes
        .strip(track.map(|t| t.id.get()), window.beats(), paint, theme)
        .key("first-scope")
        .h(30.0)
        .grow(1.0)
        .min_w(0.0)
        .clip_rounded(theme.edge(5.0));
    let mut title = (wide > 0.).then_some(title);
    Some(
        row()
            .w_full()
            .h(STRIP)
            .pl(if margin { 10.0 } else { 0.0 })
            .pr(if margin { 0.0 } else { 10.0 })
            .items_center()
            .fill(theme.panel)
            .gap(10.0)
            .border_sides([0.0, 0.0, 1.0, 0.0], theme.line)
            .children(if margin { None } else { title.take() })
            .children(launcher.map(|(track, scene)| grid::editor_slot(window, track, scene, theme)))
            .children(
                devices_in_strip(window)
                    .then(|| super::detail::devices(window, open, true, theme))
                    .flatten(),
            )
            .child(if show_scope {
                scope
            } else {
                el().grow(1.).min_w(0.)
            })
            .child(controls.key(if beside { "first-zoom" } else { "first-fields" }))
            .children(title),
    )
}

/// Reserve the inline inspector, the row gaps and launch controls first.
/// In tight spaces the lower toolbar also names the active track.
fn strip_room(window: &Window, beside: bool, launcher: bool) -> (f32, bool) {
    if beside {
        return (inspector::WIDTH, true);
    }
    let free = window.roll_room.get().0
        - 494.
        - 40.
        - if launcher {
            grid::launch_width(window)
        } else {
            0.
        }
        - if devices_in_strip(window) { 100. } else { 0. };
    let wide = if free >= 150. {
        free.min(inspector::WIDTH)
    } else {
        0.
    };
    (wide, free - wide >= 56.)
}

pub(super) fn devices_in_strip(w: &Window) -> bool {
    w.roll_expanded() && w.roll_room.get().0 >= 1000.
}

fn strip_controls(window: &Window, open: &Open, beside: bool, theme: &Theme) -> El {
    if beside {
        row()
            .items_center()
            .gap(6.0)
            .children(super::groove::shortcut(window, theme))
            .child(crate::zoom::clip_keys(theme))
            .child(super::entry::fit(open, true, theme))
            .child(super::layout::switch(open, true, theme))
            .child(el().w(1.0).h(20.0).fill(theme.line))
            .child(
                super::tools::close_button(window, theme)
                    .h(32.0)
                    .radius(theme.edge(5.0))
                    .fill(theme.panel),
            )
    } else {
        inspector::controls(window, open, false, theme)
    }
}
