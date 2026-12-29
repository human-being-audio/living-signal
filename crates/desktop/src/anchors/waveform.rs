//! The waveform stays in the original file's order. One slider
//! controls the frame of the selected anchor, even in a dense map.

use rune::{Cursor, Drag, El, Key, KeyEvent, Phase, Shape, Tx, canvas, el, text};

use super::{Preview, WAVE, WIDTH, Window, apply, input::number};
use crate::{
    theme::{self, Theme},
    waves,
};

/// The same handle identifies the tool and the anchor being moved.
pub(super) fn pin(t: &Theme) -> El {
    handle(t, 6.)
}

// Keep the stem on the selected frame even when the head of the
// handle would fall outside the picture.
fn handle(t: &Theme, stem: f32) -> El {
    use theme::Look;
    let tip = Shape::new().rect([stem - 1., 4., 2., 9.], t.text);
    let mark = match t.look {
        Look::Relay => tip
            .rect([1., 1., 10., 6.], t.text)
            .rect([3., 3., 6., 2.], t.well),
        Look::Folio => tip.fill([[0., 0.], [12., 0.], [stem, 8.]], t.text),
        Look::Orbit | Look::Original => tip
            .rounded_rect([1., 0., 10., 10.], 5., t.text)
            .rounded_rect([4., 3., 4., 4.], 2., t.well),
    };
    canvas(mark).size(12., 14.).a11y_hidden()
}

#[derive(Clone, Copy)]
pub(super) struct Grab {
    prior: usize,
    first: u64,
    view: [u64; 2],
    added: bool,
}

impl Preview {
    fn visible(&self) -> [u64; 2] {
        if let Some(g) = self.grab {
            return g.view;
        }
        let end = self.draft.file().frames;
        let count = (end >> self.zoom).max(128).min(end);
        let left = self
            .point()
            .frame
            .saturating_sub(count / 2)
            .min(end - count);
        [left, left + count]
    }

    pub(super) fn closer(&self) -> bool {
        let [a, b] = self.visible();
        b - a > 128
    }

    fn nearest(&self, frame: u64) -> usize {
        let points = self.draft.points();
        let i = points.partition_point(|p| p.frame < frame);
        if i == points.len()
            || i > 0 && points[i - 1].frame.abs_diff(frame) <= points[i].frame.abs_diff(frame)
        {
            i - 1
        } else {
            i
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "a drag covers at most 2^32 frames, final placement can be typed exactly"
    )]
    fn drag(&mut self, drag: &Drag) {
        if drag.phase == Phase::Down {
            let prior = self.active;
            let view = self.visible();
            let [a, b] = view;
            let scale = (b - a) as f64 / f64::from(WIDTH);
            let offset = (f64::from(drag.x) * scale).round() as i64;
            let frame = a.saturating_add_signed(offset).clamp(a, b);
            let i = self.nearest(frame);
            let near = self.draft.points()[i].frame.abs_diff(frame) as f64 <= 5.0 * scale;
            let added = drag.clicks == 2 && !near;
            if added {
                self.add(Some(frame));
                if self.error.is_some() {
                    return;
                }
            } else {
                self.select(i);
            }
            self.grab = Some(Grab {
                prior,
                first: self.point().frame,
                view,
                added,
            });
            return;
        }
        let Some(g) = self.grab else { return };
        let scale = (g.view[1] - g.view[0]) as f64 / f64::from(WIDTH);
        if drag.cancelled() {
            self.grab = None;
            if g.added {
                self.remove();
            } else {
                self.move_to(g.first);
            }
            self.select(g.prior);
        } else {
            let delta = (f64::from(drag.dx) * scale).round() as i64;
            self.move_to(g.first.saturating_add_signed(delta));
            if drag.phase == Phase::Up {
                self.grab = None;
            }
        }
        if self.grab.is_none() {
            self.dirty = self.draft.edited();
        }
    }
}

fn press(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(p) = &mut window.anchors else {
        return false;
    };
    match &key.key {
        Key::Enter => apply(window, tx),
        Key::Delete | Key::Backspace => {
            if !tx.key_repeat() {
                p.remove();
            }
        }
        Key::Text(s) if !key.mods.cmd => match s.as_str() {
            "[" => p.select(p.active.saturating_sub(1)),
            "]" => p.select(p.active + 1),
            "p" | "P" => {
                if !tx.key_repeat() {
                    p.toggle_pitch(&mut window.studio);
                    if p.draft.tuning().is_some() {
                        tx.focus("anchor-cents", true);
                    }
                }
            }
            "a" | "A" => {
                if !tx.key_repeat() {
                    p.add(None);
                }
            }
            "+" | "=" if p.closer() => p.zoom += 1,
            "-" => p.zoom = p.zoom.saturating_sub(1),
            _ => return false,
        },
        _ => return false,
    }
    true
}

#[expect(
    clippy::cast_precision_loss,
    reason = "pixel positions within the current view of a recording"
)]
fn marks(mut area: El, p: &Preview, height: f32, theme: &Theme) -> El {
    let [start, end] = p.visible();
    let points = p.draft.points();
    let x = |frame: u64| {
        WIDTH * frame.saturating_sub(start).min(end - start) as f32 / (end - start) as f32
    };
    let first = points.partition_point(|a| a.frame < start);
    let last = points.partition_point(|a| a.frame <= end);
    let selected = x(p.point().frame);
    let label = |beat, at: f32, active| {
        let words = number(beat);
        let width = 8.0 * f32::from(u16::try_from(words.len()).unwrap_or(8).min(8)) + 2.0;
        text(words)
            .font(if active {
                theme.label()
            } else {
                theme::small()
            })
            .absolute(
                (at - width / 2.0 + 1.0).clamp(3.0, WIDTH - width - 1.0),
                1.0,
            )
            .w(width)
            .truncate()
            .color(if active { theme.text } else { theme.quiet })
            .a11y_hidden()
    };
    let mut drawn = -2.0;
    let mut next = 0.0;
    for a in &points[first..last] {
        let at = x(a.frame);
        if (at - selected).abs() < 2.0 || at - drawn < 2.0 {
            continue;
        }
        drawn = at;
        area = area.child(
            el().absolute(at.min(WIDTH - 1.0), 17.0)
                .size(1.0, height - 17.0)
                .fill(theme.quiet)
                .a11y_hidden(),
        );
        if at >= next && (at - selected).abs() >= 62.0 {
            area = area.child(label(a.beat, at, false));
            next = at + 54.0;
        }
    }
    let at = selected.clamp(1.0, WIDTH - 1.0);
    let area = area.child(label(p.point().beat, at, true));
    if theme.look != theme::Look::Original {
        let x = (at - 6.).clamp(0., WIDTH - 12.);
        return area
            .child(
                el().absolute(at - 1., 18.)
                    .size(2., height - 18.)
                    .fill(theme.text)
                    .a11y_hidden(),
            )
            .child(handle(theme, at - x).absolute(x, 15.));
    }
    area.child(
        el().absolute(at - 1.0, 17.0)
            .size(2.0, height - 17.0)
            .fill(theme.text)
            .a11y_hidden(),
    )
    .child(
        el().absolute((at - 5.0).clamp(0.0, WIDTH - 10.0), 16.0)
            .size(10.0, 5.0)
            .fill(theme.text)
            .a11y_hidden(),
    )
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "whole frame numbers up to 2^32 fit in a double, bounded before converting back"
)]
pub(super) fn view(window: &Window, p: &Preview, height: f32, theme: &Theme) -> El {
    let a = p.point();
    let words = format!(
        "Anchor {} of {}, beat {}, frame {}",
        p.active + 1,
        p.draft.points().len(),
        number(a.beat),
        a.frame
    );
    let help = "Arrows move one frame. Brackets select an anchor. A adds one. P switches Keep pitch. Double-click between anchors to add one there. Return applies.";
    let [low, high] = p.limits();
    let area = el()
        .key(WAVE)
        .role("slider")
        .label("Anchor frame")
        .description_static(help)
        .help(help)
        .a11y_value(words.as_str())
        .range_value(a.frame as f64, low as f64, high as f64)
        .range_step(1.0)
        .focus_ring(1.5, 1.0, theme.text)
        .size(WIDTH, height)
        .fill(theme.well)
        .clip_rounded(theme.edge(2.0))
        .cursor(Cursor::ResizeEw)
        .child(
            el().absolute(0.0, f32::midpoint(height, 18.0))
                .size(WIDTH, 1.0)
                .fill(theme.line)
                .a11y_hidden(),
        );
    let color = window.paint_of(p.side().clip, theme).signal;
    let interval = p.visible().map(|n| i64::try_from(n).unwrap_or(i64::MAX));
    let wave = p.original.as_ref().and_then(|original| {
        waves::recording(
            window,
            p.draft.file(),
            original,
            interval,
            (WIDTH, height - 18.0),
            (theme.well, color),
        )
    });
    let body = el()
        .absolute(0.0, 18.0)
        .size(WIDTH, height - 18.0)
        .a11y_hidden()
        .children(wave);
    marks(area.child(body), p, height, theme)
        .on_drag(|window: &mut Window, drag, tx| {
            if drag.phase == Phase::Down {
                tx.focus(WAVE, false);
            }
            if let Some(p) = &mut window.anchors {
                p.drag(drag);
            }
        })
        .on_step(|window: &mut Window, by, _| {
            if let Some(p) = &mut window.anchors {
                p.move_to(p.point().frame.saturating_add_signed(by.into()));
            }
        })
        .on_step_limit(|window: &mut Window, end, _| {
            if let Some(p) = &mut window.anchors {
                p.move_to(p.limits()[usize::from(end)]);
            }
        })
        .on_set_value(|window: &mut Window, value, _| {
            if value.is_finite()
                && let Some(p) = &mut window.anchors
            {
                p.move_to(value.round().clamp(0.0, p.draft.file().frames as f64) as u64);
            }
        })
        .on_key(press)
}
