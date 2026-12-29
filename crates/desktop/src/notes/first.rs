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

/// Restore the keys to the clip, even when the full view has to be
/// mounted again before the slot or placement can take focus.
pub(super) fn close(window: &mut Window, tx: &mut Tx) {
    let Some(open) = window.open.take() else {
        return;
    };
    if open.writing.is_none() {
        return;
    }
    match window.showing {
        Showing::Launcher => tx.focus(grid::slot_key(window, 0, 0), true),
        Showing::Arrangement => {
            if let Some(track) = window.studio.project().tracks.get(0)
                && let Some(at) = track
                    .placements
                    .iter()
                    .find(|at| at.clip as usize == open.clip)
            {
                tx.focus(format!("placed-{}", at.id), true);
            }
        }
    }
}

impl Window {
    pub(crate) fn writing_first_clip(&self) -> bool {
        self.open
            .as_ref()
            .is_some_and(|open| open.writing.is_some())
    }

    /// Open a bar on the first track, without starting playback.
    pub fn first_clip(&mut self) {
        if !available(self) {
            return;
        }
        let at = (self.showing == Showing::Arrangement).then(|| self.studio.start());
        self.act(Command::Edit(Edit::FirstClip { at }));
        if self.studio.project().clips.len() == 1 {
            self.open_clip(0);
            if let Some(open) = &mut self.open {
                open.unseen = false;
                open.writing = Some(super::entry::Writing::default());
            }
        }
    }

    /// The regular Launcher and Arrangement take the space back on a view switch.
    pub(crate) fn leave_first_clip(&mut self) {
        self.open.take_if(|open| open.writing.is_some());
    }

    /// A source can go away while the clip itself survives. Never show
    /// controls for a different slot or leave the roll without a way out.
    pub(crate) fn check_first_clip(&mut self) {
        if !self.writing_first_clip() {
            return;
        }
        let song = self.studio.project();
        let present = song.tracks.get(0).is_some_and(|track| match self.showing {
            Showing::Launcher => {
                song.scenes.get(0).and_then(|scene| scene.slots.first())
                    == Some(&project::Slot::Clip(0))
            }
            Showing::Arrangement => track.placements.iter().any(|placed| placed.clip == 0),
        });
        if !present || self.open.as_ref().is_some_and(|open| open.clip != 0) {
            self.leave_first_clip();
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
                    let room = height - transport::HEIGHT;
                    let size = if inspector::fits(width, room) {
                        [width - inspector::WIDTH, room - STRIP]
                    } else {
                        [width, room - STRIP - super::TOP]
                    };
                    super::entry::resize(window, size, tx);
                    tx.focus("notes", true);
                }
            }
        });
    let w = width - left;
    let h = height - top;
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
    open.writing.as_ref()?;
    let track = window.studio.project().tracks.get(0)?;
    let paint = window.paint(Some(0), theme);
    let instrument = window
        .studio
        .names()
        .first()
        .and_then(|devices| devices.first())
        .map_or("", |(name, _)| name.as_str());
    let name = match window.showing {
        Showing::Launcher => window.studio.project().scenes.get(0)?.name.as_str(),
        Showing::Arrangement => "Arrangement",
    };
    let margin = beside && theme.look == Look::Folio;
    let title = row()
        .key("first-title")
        .w(inspector::WIDTH)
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
                .w(92.0)
                .min_w(56.0)
                .shrink()
                .child(
                    text(&track.name)
                        .font(theme.title())
                        .truncate()
                        .color(theme.text),
                )
                .child(
                    text(instrument)
                        .font(theme::small())
                        .truncate()
                        .color(theme.quiet),
                ),
        )
        .child(el().grow(1.0))
        .child(
            text(name)
                .font(theme.label())
                .truncate()
                .color(theme.quiet)
                .max_w(90.0),
        );
    let launcher = window.showing == Showing::Launcher;
    let controls = if beside {
        row()
            .items_center()
            .gap(6.0)
            .children(super::groove::shortcut(window, theme))
            .child(crate::zoom::clip_keys(theme))
            .children(super::entry::fit(open, true, theme))
            .child(el().w(1.0).h(20.0).fill(theme.line))
            .child(
                super::tools::close_button(window, theme)
                    .h(32.0)
                    .radius(theme.edge(5.0))
                    .fill(theme.panel),
            )
    } else {
        inspector::controls(window, open, false, theme)
    };
    let scope = window
        .scopes
        .strip(Some(track.id.get()), window.beats(), paint, theme)
        .key("first-scope")
        .h(30.0)
        .grow(1.0)
        .min_w(0.0)
        .clip_rounded(theme.edge(5.0));
    let mut title = Some(title);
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
            .children(launcher.then(|| grid::first_slot(window, theme)))
            .child(scope)
            .child(controls.key(if beside { "first-zoom" } else { "first-fields" }))
            .children(title),
    )
}
