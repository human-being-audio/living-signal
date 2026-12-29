//! A copy keeps the source grid. The marks under the peaks stay on
//! those grid lines. A peak to the left is early. One to the right is late.

use project::Groove;
use rune::{Cursor, El, Phase, Shape, canvas, el, row, text};
use timing::Quarters;
use touch::Velocity;

use super::{Theme, Window, beats, button, quantize, theme};
use crate::window::Stage;

const WIDTH: u16 = 230;
const HEIGHT: f32 = 42.0;
const KEY: &str = "inspect-groove";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Amounts {
    pub timing: u8,
    pub velocity: u8,
}

struct Mark {
    step: u16,
    x: f32,
    offset: Quarters,
    peak: Velocity,
}

impl Mark {
    /// A short label for the drawing. Give the exact difference as
    /// well when reading out a step.
    fn timing(&self, division: Quarters) -> (String, String) {
        let (n, d) = self.offset.ratio();
        if n == 0 {
            return ("on the grid".into(), "On the grid".into());
        }
        let way = if n < 0 { "early" } else { "late" };
        let tenths = (1000.0 * beats(self.offset).abs() / beats(division)).round();
        let part = if tenths == 0.0 {
            "<0.1".into()
        } else {
            format!("{}", tenths / 10.0)
        };
        (
            format!("{part}% {way}"),
            format!("{}/{d} quarter {way}", n.unsigned_abs()),
        )
    }
}

pub(crate) struct Pattern {
    pub(super) groove: Groove,
    pub(super) grid: &'static str,
    pub(super) amounts: Amounts,
    pub(super) summary: String,
    divisions: u16,
    marks: Vec<Mark>,
    selected: usize,
    // Keep the highest peak in each column when several steps share a
    // pixel. The arrows and the reader can still visit every one.
    peaks: Vec<(f32, f32)>,
}

impl Pattern {
    fn new(groove: Groove, grid: &'static str) -> Self {
        let summary = if groove.steps() == 1 {
            "1 step".to_owned()
        } else {
            format!("{} of {} steps", groove.len(), groove.steps())
        };
        // Even 99 whole notes at the smallest grid have just 6,336 steps.
        let divisions = u16::try_from(groove.steps()).unwrap_or(u16::MAX);
        let gap = f32::from(WIDTH) / f32::from(divisions);
        let mut columns = [None::<Velocity>; WIDTH as usize];
        let mut marks = Vec::with_capacity(groove.len());
        for (i, offset, peak) in groove.accents() {
            let step = u16::try_from(i).unwrap_or(divisions - 1) + 1;
            let x = (f32::from(step) - 0.5 + beats(offset) / beats(groove.step())) * gap;
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a column in the bar"
            )]
            let column = (x as usize).min(columns.len() - 1);
            columns[column] = columns[column].max(Some(peak));
            marks.push(Mark {
                step,
                x,
                offset,
                peak,
            });
        }
        let peaks = (0..WIDTH)
            .filter_map(|x| {
                let peak = columns[usize::from(x)]?;
                let value = f32::from(peak.get()) / f32::from(u16::MAX);
                Some((f32::from(x) + 0.5, value))
            })
            .collect();
        Self {
            groove,
            grid,
            amounts: Amounts {
                timing: 100,
                velocity: 0,
            },
            summary,
            divisions,
            marks,
            selected: 0,
            peaks,
        }
    }

    fn nearest(&mut self, x: f32) {
        let past = self.marks.partition_point(|mark| mark.x < x);
        self.selected = match (past.checked_sub(1), self.marks.get(past)) {
            (Some(i), Some(next)) if x - self.marks[i].x < next.x - x => i,
            _ => past.min(self.marks.len() - 1),
        };
    }

    fn signal(&self, window: &Window, theme: &Theme) -> El {
        let mut signal = Shape::new();
        let floor = HEIGHT - 8.0;
        let ink = window
            .open
            .as_ref()
            .map_or(theme.progress, |open| open.paint(window, theme).drawn);
        let gap = f32::from(WIDTH) / f32::from(self.divisions);
        if gap >= 3.0 {
            for i in 0..self.divisions {
                let x = (f32::from(i) + 0.5) * gap;
                signal = signal.stroke([[x, floor + 2.0], [x, HEIGHT - 1.0]], 1.0, theme.quiet);
            }
        }
        let wide = if self.divisions <= 32 { 3.0 } else { 1.5 };
        for &(x, peak) in &self.peaks {
            let top = floor - 3.0 - peak * (floor - 6.0);
            signal = signal.stroke([[x, top], [x, floor]], wide, ink);
        }
        let x = self.marks[self.selected].x;
        signal = signal.fill(
            [[x - 3.5, HEIGHT], [x + 3.5, HEIGHT], [x, floor + 1.0]],
            theme.text,
        );
        canvas(signal)
            .absolute(4.0, 0.0)
            .size(f32::from(WIDTH), HEIGHT)
            .a11y_hidden()
    }

    /// Step through occupied marks only. Looking at a mark cannot
    /// change which accents apply.
    pub(super) fn diagram(&self, window: &Window, theme: &Theme) -> El {
        let selected = &self.marks[self.selected];
        let step = selected.step;
        let (when, exact) = selected.timing(self.groove.step());
        let peak = studio::velocity(selected.peak);
        let value = format!("Step {step} of {}, {when}, velocity {peak}", self.divisions);
        let label = |s: &str| text(s).font(theme::small()).color(theme.text).a11y_hidden();
        let readout = row()
            .absolute(6.0, HEIGHT)
            .size(quantize::WIDTH - 12.0, 20.0)
            .items_center()
            .child(label(&format!("Step {step}")))
            .child(el().grow(1.0))
            .child(label(&when))
            .child(el().grow(1.0))
            .child(label(&format!("Velocity {peak}")));
        el().key(KEY)
            .role("slider")
            .label("Groove pattern")
            .a11y_value(value)
            .description(format!(
                "{exact}. Arrows visit each played step. Timing is shown as a share of the step."
            ))
            .range_value(f64::from(step), 1.0, f64::from(self.divisions))
            .range_step(1.0)
            .focus_ring(1.5, 1.0, theme.text)
            .size(quantize::WIDTH, HEIGHT + 20.0)
            .fill(theme.well)
            .child(self.signal(window, theme))
            .child(readout)
            .cursor(Cursor::ResizeEw)
            .on_drag(|window: &mut Window, drag, tx| {
                let Some(pattern) = &mut window.groove else {
                    return;
                };
                if drag.phase == Phase::Down {
                    tx.focus(KEY, false);
                }
                pattern.nearest(drag.x - 4.0);
            })
            .on_step(|window: &mut Window, by, _| {
                if let Some(pattern) = &mut window.groove {
                    let last = pattern.marks.len() - 1;
                    pattern.selected = pattern
                        .selected
                        .saturating_add_signed(by as isize)
                        .min(last);
                }
            })
            .on_step_limit(|window: &mut Window, last, _| {
                if let Some(pattern) = &mut window.groove {
                    pattern.selected = if last { pattern.marks.len() - 1 } else { 0 };
                }
            })
    }
}

impl Window {
    /// Take the timing and accents from the current note selection.
    pub fn copy_groove(&mut self) {
        let Some(open) = &self.open else { return };
        match self.studio.project().copy_groove(
            &open.selected,
            self.note_step(),
            self.clip_meter().bar(),
        ) {
            Ok(groove) => self.groove = Some(Pattern::new(groove, self.edit_grid.note_label())),
            Err(why) => self.studio.report(why.into()),
        }
    }

    pub(super) fn apply_groove(&mut self, amounts: Amounts) {
        let (Some(open), Some(pattern)) = (&self.open, &mut self.groove) else {
            return;
        };
        let plan = self.studio.project().groove(
            &open.selected,
            &pattern.groove,
            amounts.timing,
            amounts.velocity,
        );
        if plan.is_ok() {
            pattern.amounts = amounts;
        }
        self.finish_change(plan);
    }
}

/// Keep the copied bar visible after leaving the source. Its button
/// stays in reach even if the other tools have to scroll.
pub(super) fn shortcut(window: &Window, theme: &Theme) -> Option<El> {
    let pattern = window.groove.as_ref()?;
    let enabled = window.stage != Stage::Map && !window.open.as_ref()?.selected.is_empty();
    let grid = pattern.grid;
    let color = if enabled { theme.text } else { theme.quiet };
    Some(
        button("copied-groove", "Apply copied groove", theme)
            .gap(6.0)
            .disabled(!enabled)
            .press_on_return()
            .a11y_value(format!("{grid}, {}", pattern.summary))
            .help("Preview the copied groove on selected notes")
            .child(text("Groove").font(theme::label()).color(color))
            .child(text(grid).font(theme::small()).color(theme.quiet))
            .on_press(quantize::show_groove),
    )
}
