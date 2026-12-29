//! What each track sounds like right now, and the mix: the last bar of it, drawn over
//! itself in time with the song. What was just heard is the brightest.

use std::{collections::HashMap, fmt::Write};

use project::Mix;
use rune::{El, LineCap, LiveText, Pixels, Shape, canvas, canvas_with, el};
use studio::{COLUMNS, Seen, Studio, Trace, Traces, decibels};

use crate::{
    theme::{Look, Paint, Theme},
    waves,
};

const ROWS: usize = 48;

/// How strong the oldest column is next to the newest.
const OLDEST: f32 = 0.38;

/// Quiet sounds are drawn a little higher than they are, or nobody would see them.
const CURVE: f32 = 0.7;

#[derive(Default)]
pub(crate) struct Scopes {
    /// By the id of each track, and by none for the mix.
    all: HashMap<Option<u64>, Scope>,
    /// Behind each device that is shown, by its id.
    behind: HashMap<u64, Scope>,
    traces: Traces,
}

struct Scope {
    seen: Seen,
    /// The columns as they are drawn, and what they were worked out from.
    drawn: [[f32; 2]; COLUMNS],
    from: [[f32; 2]; COLUMNS],
    picture: Pixels,
    is_clear: bool,
    /// The loudest in the last bar, in words.
    pub(crate) words: LiveText,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            seen: Seen::default(),
            drawn: [[0.0; 2]; COLUMNS],
            from: [[0.0; 2]; COLUMNS],
            picture: Pixels::new(),
            is_clear: true,
            words: LiveText::new(""),
        }
    }
}

impl Scopes {
    /// Take in what has been heard since the last time, also behind the devices of the
    /// strip that is shown.
    pub(crate) fn look(&mut self, studio: &Studio, shown: Option<usize>) {
        let tracks = studio.project().tracks.iter();
        let strips = tracks.map(|track| Some(track.id.get())).chain([None]);
        let strips: Vec<_> = strips.collect();
        self.all.retain(|strip, _| strips.contains(strip));
        let now = studio.traces();
        let are_new = !now.are_same(&self.traces);
        self.traces.clone_from(now);
        for strip in strips {
            let scope = self.all.entry(strip).or_default();
            let trace = now.of(strip).filter(|_| studio.is_sounding());
            let Some(trace) = trace else {
                scope.clear();
                continue;
            };
            scope.follow(trace, are_new);
        }
        let shown = shown.and_then(|strip| studio.project().strip(strip));
        let devices = shown.into_iter().flat_map(|strip| &strip.devices);
        let devices: Vec<_> = devices.map(|device| device.id.get()).collect();
        // The others don't have to draw any more.
        self.behind.retain(|&device, _| {
            let stays = devices.contains(&device);
            if !stays && let Some(tap) = now.behind(device) {
                tap.watch(false);
            }
            stays
        });
        for device in devices {
            let scope = self.behind.entry(device).or_default();
            let tap = now.behind(device).filter(|_| studio.is_sounding());
            let Some(tap) = tap else {
                scope.clear();
                continue;
            };
            tap.watch(true);
            scope.follow(tap.trace(), are_new);
        }
    }

    /// The scope behind a device, and how loud it is there.
    pub(crate) fn behind(
        &self,
        device: u64,
        size: (f32, f32),
        look: (u8, Paint),
        theme: &Theme,
    ) -> (El, Option<LiveText>) {
        let scope = self.behind.get(&device);
        let words = scope.map(|scope| scope.words.clone());
        (framed(scope, size, look, theme), words)
    }

    /// A strip with other controls on either side. Both layers follow
    /// its measured width. Even at the minimum size we see a whole bar.
    pub(crate) fn strip(&self, track: Option<u64>, beats: u8, paint: Paint, theme: &Theme) -> El {
        let line = theme.line;
        let faint = theme.quiet.alpha(0.24);
        let ticks = canvas_with(move |[width, height], _| {
            let mut rule = Shape::new();
            let y = (height / 2.0).floor();
            let gap = width / f32::from(beats.max(1));
            if gap >= 4.0 {
                for i in 1..beats {
                    let x = (f32::from(i) * gap).floor();
                    rule = rule
                        .rect([x, 0.0, 1.0, height], line)
                        .rect([x, y - 3.0, 1.0, 7.0], faint);
                }
            }
            if gap >= 32.0 {
                for i in 0..beats {
                    for quarter in 1..=3_u8 {
                        let x = ((f32::from(i) + f32::from(quarter) * 0.25) * gap).floor();
                        rule = rule.rect([x, y - 1.0, 1.0, 3.0], faint);
                    }
                }
            }
            rule.rect([0.0, y, width, 1.0], line)
        });
        let picture = self.all.get(&track).map(|scope| {
            el().absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .pixels(&scope.picture)
                .pixels_tint(paint.signal)
        });
        el().fill(theme.well)
            .a11y_hidden()
            .child(ticks.absolute(0.0, 0.0).w_full().h_full())
            .children(picture)
    }

    /// The scope of a track, or of the mix, as large as this.
    pub(crate) fn view(
        &self,
        strip: Option<u64>,
        size: (f32, f32),
        look: (u8, Paint),
        theme: &Theme,
    ) -> El {
        framed(self.all.get(&strip), size, look, theme)
    }
}

/// A scope on dark ground, with a line for every beat.
fn framed(
    scope: Option<&Scope>,
    (width, height): (f32, f32),
    (beats, paint): (u8, Paint),
    theme: &Theme,
) -> El {
    let mut lines = String::new();
    for beat in 1..beats {
        let x = (width * f32::from(beat) / f32::from(beats)).round() + 0.5;
        // Writing to text can't fail.
        let _always = write!(lines, "M{x} 0 V{height} ");
    }
    let lines = Shape::new().stroke_svg(&lines, 1.0, LineCap::Butt, theme.line);
    let lines = if theme.look != Look::Original && height >= 20. {
        reference(lines, width, height, beats, theme)
    } else {
        lines
    };
    let lines = canvas(lines).absolute(0.0, 0.0).size(width, height);
    let sound = scope.map(|scope| {
        el().absolute(0.0, 0.0)
            .size(width, height)
            .pixels(&scope.picture)
            .pixels_tint(paint.signal)
    });
    el().size(width, height)
        .fill(theme.well)
        .a11y_hidden()
        .child(lines)
        .children(sound)
}

/// Midline and half-beats in the actual bar. The trace always draws last.
fn reference(mut lines: Shape, width: f32, height: f32, beats: u8, t: &Theme) -> Shape {
    let y = (height / 2.).floor();
    let step = width / f32::from(beats.max(1));
    if t.look != Look::Orbit {
        lines = lines.rect([0., y, width, 1.], t.line);
    }
    if step >= 10. {
        for i in 0..beats {
            let x = ((f32::from(i) + 0.5) * step).floor();
            lines = match t.look {
                Look::Orbit => lines.rounded_rect([x - 1., y - 1., 2., 2.], 1., t.line),
                _ if t.indexed || t.look == Look::Relay => lines
                    .rect([x, y - 2., 1., 5.], t.line)
                    .rect([x, 0., 1., 3.], t.line)
                    .rect([x, height - 3., 1., 3.], t.line),
                _ => lines.rect([x, height - 4., 1., 4.], t.line),
            };
        }
    }
    lines
}

impl Scope {
    fn follow(&mut self, trace: &Trace, is_new: bool) {
        if is_new {
            self.seen.switch(trace);
        }
        if self.seen.look(trace) {
            self.draw();
            let level = 20.0 * libm::log10f(self.seen.loudest().max(1e-6));
            let words = if level > Mix::QUIETEST {
                decibels(level)
            } else {
                String::new()
            };
            self.words.set(words);
        }
    }

    /// Nothing is heard any more, so there is nothing to see either.
    fn clear(&mut self) {
        if !std::mem::replace(&mut self.is_clear, true) {
            self.seen = Seen::default();
            self.picture.set(1, 1, vec![0; 4]);
            self.words.set("");
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "a place in a small picture"
    )]
    fn draw(&mut self) {
        self.is_clear = false;
        let mut rgba = vec![waves::CLEAR; COLUMNS * ROWS];
        let up = |side: f32| libm::copysignf(libm::powf(side.abs(), CURVE), side);
        // Only a few columns are new each time.
        let new = self.seen.columns.iter().zip(&mut self.from);
        for ((now, from), drawn) in new.zip(&mut self.drawn) {
            if now.map(f32::to_bits) != from.map(f32::to_bits) {
                (*from, *drawn) = (*now, now.map(up));
            }
        }
        for (column, &ends) in self.drawn.iter().enumerate() {
            let age = (self.seen.head + COLUMNS - column) % COLUMNS;
            let young = 1.0 - age as f32 / COLUMNS as f32;
            let strength = OLDEST + (1.0 - OLDEST) * young * young;
            waves::stand(&mut rgba, (COLUMNS, ROWS), column, ends, strength);
        }
        let rgba = rgba.into_flattened();
        self.picture.set(COLUMNS as u32, ROWS as u32, rgba);
    }
}
