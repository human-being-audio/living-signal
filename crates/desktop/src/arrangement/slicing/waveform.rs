//! Choose a boundary on the whole phrase. Inspect and move it in
//! playback order below, down to one frame.

use rune::{Cursor, Drag, El, Key, KeyEvent, Phase, Tx, el, text};

use super::{Preview, STEPS, WAVE, WIDTH, Window, apply};
use crate::{
    theme::{self, Theme},
    waves,
};

#[derive(Clone, Copy)]
pub(super) struct Grab {
    prior: usize,
    mark: studio::SliceMark,
    start: i64,
    scale: f64,
    added: bool,
}

impl Preview {
    fn center(&self) -> i64 {
        self.mark()
            .map_or(self.draft.edges()[0].frame, |mark| mark.frame)
    }

    #[expect(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "pointer coordinates are approximate, single-frame movement is exact"
    )]
    fn grab(&mut self, drag: &Drag, overview: bool) -> Option<Grab> {
        let prior = self.index;
        let [a, b] = self.draft.edges();
        let scale = if overview {
            (b.frame - a.frame).max(1) as f64 / f64::from(WIDTH)
        } else {
            STEPS[self.zoom] as f64
        };
        let frame = if overview {
            a.frame
                .saturating_add((f64::from(drag.x) * scale).round() as i64)
        } else {
            self.center()
                .saturating_add((f64::from(drag.x - WIDTH / 2.0) * scale).round() as i64)
        };
        let nearest = self
            .draft
            .marks()
            .iter()
            .enumerate()
            .min_by_key(|(_, m)| m.frame.abs_diff(frame));
        let near = nearest.is_some_and(|(_, m)| m.frame.abs_diff(frame) as f64 <= 5.0 * scale);
        let added = (drag.clicks == 2 && !near) || nearest.is_none();
        if added {
            self.insert(frame);
            self.problem.is_none().then_some(())?;
        } else if overview || near {
            self.select(nearest?.0);
        } else {
            let mark = self.mark()?;
            self.move_to(frame);
            return Some(Grab {
                prior,
                mark,
                start: frame,
                scale,
                added,
            });
        }
        let mark = self.mark()?;
        Some(Grab {
            prior,
            mark,
            start: mark.frame,
            scale,
            added,
        })
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "round to the nearest output frame"
    )]
    fn drag(&mut self, drag: &Drag, overview: bool) {
        if drag.phase == Phase::Down {
            self.grabbed = self.grab(drag, overview);
            return;
        }
        let Some(g) = self.grabbed else { return };
        if drag.cancelled() {
            if g.added {
                self.remove();
            } else {
                self.problem = self.draft.restore(self.index, g.mark.at).err();
            }
            self.select(g.prior);
            self.grabbed = None;
        } else {
            let by = (f64::from(drag.dx) * g.scale).round() as i64;
            let frame = g.start.saturating_add(by);
            if frame == g.mark.frame {
                self.problem = self.draft.restore(self.index, g.mark.at).err();
            } else {
                self.move_to(frame);
            }
            if drag.phase == Phase::Up {
                self.grabbed = None;
            }
        }
    }
}

fn handle(area: El, overview: bool) -> El {
    area.cursor(Cursor::ResizeEw)
        .on_drag(move |window: &mut Window, drag, tx| {
            if drag.phase == Phase::Down {
                tx.focus(WAVE, false);
            }
            if let Some(p) = &mut window.arranged.slicing {
                p.drag(drag, overview);
            }
        })
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a fraction of a short ruler on screen"
)]
pub(super) fn overview(p: &Preview, theme: &Theme) -> El {
    let [left, right] = p.draft.edges();
    let x = |f: i64| WIDTH * (f - left.frame) as f32 / (right.frame - left.frame).max(1) as f32;
    let mut bar = el().size(WIDTH, 26.0).fill(theme.well).clip_rounded(2.0);
    let mut at = 0.0;
    let marks = p.draft.marks().iter().chain([&right]);
    for (index, mark) in marks.enumerate() {
        let next = x(mark.frame);
        let width = (next - at - 1.0).max(0.0);
        let chosen = index == p.index + 1;
        let background = if chosen {
            theme.on
        } else if index % 2 == 0 {
            theme.panel
        } else {
            theme.well
        };
        let mut strip = el().absolute(at, 0.0).size(width, 26.0).fill(background);
        if width >= 23.0 {
            strip = strip.child(
                text((index + 1).to_string())
                    .absolute(5.0, 5.0)
                    .font(theme::small())
                    .color(if chosen { theme.text } else { theme.quiet }),
            );
        }
        bar = bar.child(strip);
        if index > 0 {
            bar = bar.child(
                el().absolute(at - 1.0, 0.0)
                    .size(if chosen { 2.0 } else { 1.0 }, 26.0)
                    .fill(if chosen { theme.text } else { theme.line }),
            );
        }
        at = next;
    }
    handle(
        bar.a11y_hidden()
            .help("Drag a mark. Double-click between marks to add one."),
        true,
    )
}

fn press(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(p) = &mut window.arranged.slicing else {
        return false;
    };
    match &key.key {
        Key::Enter if !tx.key_repeat() => apply(window, tx),
        Key::Backspace | Key::Delete if !tx.key_repeat() => p.remove(),
        Key::Left | Key::Down if key.mods.shift => p.step(-1, true),
        Key::Right | Key::Up if key.mods.shift => p.step(1, true),
        Key::Text(word) if !key.mods.cmd => match word.as_str() {
            "+" | "=" => p.zoom(true),
            "-" => p.zoom(false),
            "a" | "A" if !tx.key_repeat() => p.add(key.mods.shift),
            _ => return false,
        },
        _ => return false,
    }
    true
}

#[expect(
    clippy::cast_precision_loss,
    reason = "at most 128 marks across a few hundred points"
)]
pub(super) fn detail(window: &Window, p: &Preview, height: f32, theme: &Theme) -> El {
    let step = STEPS[p.zoom];
    let middle = p.center();
    let hit = p.draft.detail(middle);
    let name = if let Some(m) = p.mark() {
        let at = studio::exact_point(m.at, window.studio.meters());
        format!(
            "Mark {} of {}, {at}, frame {}",
            p.index + 1,
            p.draft.marks().len(),
            m.frame
        )
    } else {
        "No marks. Choose a grid or press A to add one.".into()
    };
    let help = "Arrows choose a mark. Shift and an arrow move one frame. A adds a mark after this one. Shift A adds one before. Delete removes it. Plus and minus zoom. Return slices.";
    let mut area = el()
        .key(WAVE)
        .role("slider")
        .label("Slice mark")
        .a11y_value(name.as_str())
        .description_static(help)
        .help(help)
        .range_value(
            (p.index + 1) as f64,
            1.0,
            p.draft.marks().len().max(1) as f64,
        )
        .range_step(1.0)
        .focus_ring(1.5, 1.0, theme.text)
        .size(WIDTH, height)
        .fill(theme.well)
        .clip_rounded(2.0)
        .child(
            el().absolute(0.0, height / 2.0)
                .size(WIDTH, 1.0)
                .fill(theme.line)
                .a11y_hidden(),
        );
    if let Some(hit) = hit {
        let color = window.paint_of(hit.clip, theme).signal;
        let wave = waves::detail(
            window,
            &hit,
            (WIDTH, height),
            hit.age,
            step,
            (theme.well, color),
        );
        area = area.children(wave);
    }
    for (i, m) in p.draft.marks().iter().enumerate() {
        let x = WIDTH / 2.0 + (m.frame - middle) as f32 / step as f32;
        if !(0.0..WIDTH).contains(&x) {
            continue;
        }
        let selected = i == p.index;
        let color = if selected { theme.text } else { theme.quiet };
        let flag = el()
            .absolute(x - 0.75, 0.0)
            .size(if selected { 1.5 } else { 1.0 }, height)
            .fill(color)
            .child(el().absolute(-4.0, 0.0).size(9.5, 5.0).fill(color))
            .a11y_hidden();
        area = area.child(flag);
    }
    handle(area, false)
        .on_step(|w: &mut Window, by, tx| {
            if let Some(p) = &mut w.arranged.slicing {
                p.step(by, tx.mods().shift);
            }
        })
        .on_step_limit(|w: &mut Window, last, _| {
            if let Some(p) = &mut w.arranged.slicing {
                p.select(if last { usize::MAX } else { 0 });
            }
        })
        .on_key(press)
}
