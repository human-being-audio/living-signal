//! A numbered overview and one waveform per pass. Only draw the
//! visible rows, even for an hour spent going round two bars.

use project::{Comp, TakeLane, TakeLanes};
use rune::{Color, Cursor, El, Phase, Tx, col, el, row, text};
use timing::Quarters;

use super::{
    Editor, Window, input,
    panel::{action, interval},
};
use crate::{
    notes::beats,
    theme::{self, Paint, Theme},
    waves,
};

const LEFT: f32 = 78.0;
const GAP: f32 = 6.0;
const WIDTH: f32 = 556.0;
pub(super) const INNER: f32 = LEFT + GAP + WIDTH;

fn rect(x: f32, y: f32, width: f32, height: f32, color: Color) -> El {
    el().absolute(x, y)
        .size(width, height)
        .fill(color)
        .a11y_hidden()
}

struct Strips<'a> {
    window: &'a Window,
    editor: &'a Editor,
    group: &'a Comp,
    theme: &'a Theme,
    paint: Paint,
    height: f32,
}

impl Strips<'_> {
    fn x(&self, at: Quarters) -> f32 {
        (WIDTH * (beats(at) / beats(self.group.length))).clamp(0.0, WIDTH)
    }

    fn sections(&self) -> impl Iterator<Item = (u64, Quarters, Quarters)> + '_ {
        let picks = &self.group.picks;
        picks.iter().enumerate().map(|(i, p)| {
            let end = picks.get(i + 1).map_or(self.group.length, |p| p.at);
            (p.pass, p.at, end)
        })
    }

    fn overview(&self) -> El {
        let current = self.editor.selected.start;
        let mut until = -1.0;
        let parts = self.sections().filter_map(|(pass, start, end)| {
            let (left, right) = (self.x(start), self.x(end));
            let active = start <= current && current < end;
            if !active && left < until {
                return None;
            }
            until = left + 1.0;
            let (fill, ink) = if active {
                (self.paint.signal, self.paint.ink)
            } else {
                (self.paint.idle, self.paint.drawn)
            };
            let width = (right - left - 1.0).max(1.0);
            let bar = row()
                .absolute(left, 0.0)
                .size(width, 24.0)
                .fill(fill)
                .clip_rounded(2.0)
                .items_center()
                .justify_center()
                .a11y_hidden();
            let number = pass.saturating_add(1);
            Some(if width >= 18.0 {
                let label = if width > 64.0 {
                    format!("Pass {number}")
                } else {
                    number.to_string()
                };
                bar.child(text(label).font(theme::label()).color(ink))
            } else {
                bar
            })
        });
        let rail = el()
            .key("comp-rail")
            .size(WIDTH, 24.0)
            .fill(self.theme.well)
            .cursor(Cursor::Pointer)
            .clip_rounded(2.0)
            .help("Choose a phrase in the comp")
            .children(parts)
            .on_drag(|w: &mut Window, d, tx| {
                if d.phase != Phase::Up || d.cancelled {
                    return;
                }
                let Some(editor) = w.comp.as_ref() else {
                    return;
                };
                let Some((group, _)) = editor.channel(w) else {
                    return;
                };
                let q = beats(group.length) * d.x / d.w;
                let i = group.picks.partition_point(|p| beats(p.at) <= q);
                if let Some(pick) = group.picks.get(i.saturating_sub(1)) {
                    input::select_phrase(w, pick.at, tx);
                }
            });
        row()
            .gap(GAP)
            .items_center()
            .child(
                row()
                    .w(LEFT)
                    .justify_center()
                    .child(text("Comp").font(theme::title()).color(self.theme.text)),
            )
            .child(rail)
    }

    fn picked(&self, pass: u64) -> (Vec<El>, String) {
        let mut ranges = Vec::new();
        let mut count = 0;
        let mut marks = Vec::new();
        let mut until = -1.0;
        for (p, start, end) in self.sections() {
            if p != pass {
                continue;
            }
            count += 1;
            if count <= 4 {
                ranges.push(interval(self.window, start, end));
            }
            let left = self.x(start);
            if left >= until {
                let width = (self.x(end) - left).max(1.0);
                marks.push(rect(left, 0.0, width, 3.0, self.paint.signal));
                marks.push(rect(left, 0.0, 1.5, 7.0, self.paint.signal));
                until = left + 1.0;
            }
        }
        let description = if ranges.is_empty() {
            "Unused".into()
        } else if count > 4 {
            format!("{count} phrases in the comp. Use the brackets to visit each phrase")
        } else {
            format!("In the comp from {}", ranges.join(", "))
        };
        (marks, description)
    }

    fn selection(&self) -> [El; 3] {
        let s = self.editor.selected;
        let a = self.x(s.start);
        let b = self.x(s.end);
        let y = self.height;
        let ink = self.theme.text;
        [
            rect(a, 0.0, (b - a).max(1.0), y, ink.alpha(0.1)),
            rect(a, 0.0, 1.5, y, ink),
            rect((b - 1.5).max(a), 0.0, 1.5, y, ink),
        ]
    }

    fn lane(&self, lane: &TakeLane) -> El {
        let pass = lane.pass;
        let on = self.editor.selected.pass == pass;
        let t = self.theme;
        let ink = if on { self.paint.signal } else { t.quiet };
        let number = pass.saturating_add(1);
        let name = format!("Pass {number}");
        let (marks, picked) = self.picked(pass);
        let (start, end) = (self.x(lane.at), self.x(lane.end));
        let wave = waves::lane_wave(
            self.window,
            lane,
            (self.editor.source.origin, self.group.length),
            (WIDTH, self.height),
            (t.well, ink),
        );
        let coverage = interval(self.window, lane.at, lane.end);
        let notice = wave.notice.map(str::to_owned).or(wave.lost);
        let state = if on { "Selected. " } else { "" };
        let label = format!(
            "{state}{name}, {coverage}. {picked}. {}. {}",
            self.editor.mics.linked,
            notice.as_deref().unwrap_or("No lost sound")
        );
        let button = action(&format!("lane-{pass}"), &label, &name, t)
            .w(LEFT)
            .h(self.height)
            .checked(on)
            .px(2.0)
            .fill(if on { t.on } else { t.ground })
            .help(&label)
            .on_press(move |w: &mut Window, tx: &mut Tx| input::choose(w, pass, tx));
        let mut strip = el()
            .key(format!("pass-wave-{pass}"))
            .size(WIDTH, self.height)
            .clip_rounded(2.0)
            .fill(t.panel)
            .a11y_hidden()
            .cursor(Cursor::ResizeEw)
            .help("Drag across a pass to pick a phrase. Hold Option to go off the grid.")
            .child(rect(
                start,
                0.0,
                (end - start).max(1.0),
                self.height,
                t.well,
            ))
            .children(wave.layers)
            .children(marks)
            .on_drag(move |w: &mut Window, d, tx| input::swipe(w, pass, d, tx));
        if on {
            strip = strip.children(self.selection());
        }
        if let Some(why) = notice {
            strip = strip.child(
                text(why)
                    .absolute(6.0, 5.0)
                    .font(theme::small())
                    .color(t.text)
                    .fill(t.well)
                    .px(3.0)
                    .truncate(),
            );
        }
        row().gap(GAP).items_center().child(button).child(strip)
    }
}

pub(super) fn view(
    window: &Window,
    e: &Editor,
    (group, member): (&Comp, &TakeLanes),
    room: f32,
    paint: Paint,
    theme: &Theme,
) -> El {
    let lanes = &member.lanes;
    let count = lanes.len();
    // Keep the row under the pointer until the swipe is over.
    let centre = e.before.unwrap_or(e.selected).pass;
    let index = lanes.partition_point(|l| l.pass < centre);
    let visible = if room >= 730.0 {
        7
    } else if room >= 600.0 {
        5
    } else if room >= 380.0 {
        3
    } else {
        2
    };
    let first = index
        .saturating_sub(visible / 2)
        .min(count.saturating_sub(visible));
    let height = if room >= 700.0 {
        44.0
    } else if room >= 570.0 {
        38.0
    } else if room >= 380.0 {
        28.0
    } else {
        25.0
    };
    let strips = Strips {
        window,
        editor: e,
        group,
        theme,
        paint,
        height,
    };
    let rows = lanes
        .iter()
        .skip(first)
        .take(visible)
        .map(|lane| strips.lane(lane));
    col().gap(4.0).child(strips.overview()).children(rows)
}
