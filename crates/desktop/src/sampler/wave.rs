//! The file always runs left to right. Only the audition head changes
//! direction. Zoom keeps the edge being edited under the player's eye.

use rune::{Cursor, Drag, El, Phase, el};
use studio::SampleDraft;

use super::{Field, State, Window, change, field::Pull};
use crate::{theme::Theme, waves};

pub(super) const WIDTH: f32 = 602.0;
const MIN: u64 = 128;

fn source(
    selection: project::Sample,
    voice: sound::varispeed::Voice,
    (heard, total): (usize, usize),
) -> Option<u64> {
    if heard >= total {
        return None;
    }
    let offset = voice.source_frame(heard as u64)?;
    Some(if selection.backwards {
        selection.end - 1 - offset
    } else {
        selection.from + offset
    })
}

impl State {
    fn showing(&mut self, at: u64, length: u64) {
        let length = length.max(MIN).min(self.frames);
        let left = at.saturating_sub(length / 2).min(self.frames - length);
        self.visible = [left, left + length];
    }

    pub(super) fn fit(&mut self) {
        let v = self.selection;
        let count = v.end - v.from;
        self.showing(v.from + count / 2, count + count / 5);
    }

    pub(super) fn reveal(&mut self, frame: u64) {
        let [lo, hi] = self.visible;
        if !(lo..=hi).contains(&frame) {
            self.showing(frame, hi - lo);
        }
    }

    pub(super) fn closer(&self) -> bool {
        self.visible[1] - self.visible[0] > MIN
    }

    fn edge_frame(&self) -> u64 {
        if self.edge == Field::From {
            self.selection.from
        } else {
            self.selection.end
        }
    }

    pub(super) fn zoom(&mut self, closer: bool) {
        let [a, b] = self.visible;
        let n = b - a;
        self.showing(
            self.edge_frame(),
            if closer { n.div_ceil(2) } else { n * 2 },
        );
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "only a position in a 602 point picture. A file has at most 2^40 frames"
    )]
    fn x(&self, n: u64) -> f32 {
        let [a, b] = self.visible;
        let position = (n.clamp(a, b) - a) as f64 / (b - a).max(1) as f64;
        (position * f64::from(WIDTH)) as f32
    }

    pub(super) fn cursor(&self, position: Option<(usize, usize)>, rate: u32) {
        let x = position.and_then(|at| {
            let n = source(self.selection, self.root(rate)?, at)?;
            let [lo, hi] = self.visible;
            (lo..hi).contains(&n).then(|| self.x(n).min(WIDTH - 1.5))
        });
        self.head.set([x.unwrap_or(-3.0), 0.0]);
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "the pointer is clamped to the visible interval, with exact grabs near either end"
    )]
    fn begin_wave(&mut self, d: &Drag) {
        let [lo, hi] = self.visible;
        let sample = self.selection;
        let left = (d.x - self.x(sample.from)).abs();
        let right = (d.x - self.x(sample.end)).abs();
        let both = left.min(right) < 8.0 && left.max(right) < 10.0;
        let from = if both { d.y < d.h * 0.5 } else { left <= right };
        let (edge, frame, dist) = if from {
            (Field::From, sample.from, left)
        } else {
            (Field::To, sample.end, right)
        };
        let n = if dist <= 7.0 && (lo..=hi).contains(&frame) {
            frame
        } else {
            let scale = (hi - lo) as f64 / f64::from(WIDTH);
            lo.saturating_add_signed((f64::from(d.x) * scale).round() as i64)
                .clamp(lo, hi)
        };
        self.dragging = Some(Pull::begin(self, edge, n));
        edge.frame(self, n);
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        reason = "rounding pointer travel to a whole frame within the original view"
    )]
    fn drag(&mut self, d: &Drag) {
        if d.phase == Phase::Down {
            self.begin_wave(d);
            return;
        }
        let Some(saved) = self.dragging.take() else {
            return;
        };
        if d.cancelled() {
            saved.restore(self);
            return;
        }
        let [lo, hi] = saved.visible;
        let scale = if d.press_mods.shift {
            1.0
        } else {
            (hi - lo) as f64 / f64::from(WIDTH)
        };
        let delta = (f64::from(d.dx) * scale).round() as i64;
        saved
            .field
            .frame(self, saved.at.saturating_add_signed(delta).clamp(lo, hi));
        if d.phase == Phase::Move {
            self.dragging = Some(saved);
        }
    }

    fn marks(&self, theme: &Theme, height: f32) -> Vec<El> {
        let [lo, hi] = self.visible;
        let sample = self.selection;
        let left = self.x(sample.from);
        let right = self.x(sample.end);
        let mut marks = Vec::with_capacity(8);
        let strip = |x, y, w, h, ink| el().absolute(x, y).size(w, h).fill(ink).a11y_hidden();
        for (x, w) in [(0.0, left), (right, WIDTH - right)] {
            if w > 0.0 {
                marks.push(strip(x, 0.0, w, height, theme.well.alpha(0.74)));
            }
        }
        if right > left {
            for y in [0.0, height - 2.0] {
                marks.push(strip(left, y, right - left, 2.0, theme.text));
            }
        }
        for (n, x, top) in [(sample.from, left, true), (sample.end, right, false)] {
            if !(lo..=hi).contains(&n) {
                continue;
            }
            let x = x.clamp(0.0, WIDTH - 2.0);
            let y = if top { 0.0 } else { height - 7.0 };
            marks.push(strip(x, 0.0, 2.0, height, theme.text));
            let flag = if top {
                x.min(WIDTH - 12.0)
            } else {
                (x - 10.0).max(0.0)
            };
            marks.push(strip(flag, y, 12.0, 7.0, theme.text));
        }
        marks
    }
}

pub(super) fn view(
    window: &Window,
    draft: &SampleDraft,
    s: &State,
    height: f32,
    theme: &Theme,
) -> El {
    let interval = s.visible.map(|n| i64::try_from(n).unwrap_or(i64::MAX));
    let wave = waves::recording(
        window,
        &draft.file,
        &draft.original,
        interval,
        (WIDTH, height),
        (theme.well, theme.quiet),
    );
    let head = el()
        .absolute(0.0, 0.0)
        .size(1.5, height)
        .fill(theme.text)
        .live_offset(&s.head)
        .a11y_hidden();
    let help = "Pull the start at the top or the end at the bottom. Shift moves a frame at a time. Plus and minus zoom.";
    let area = el()
        .key("sample-wave")
        .label(format!("Waveform, {}", s.edge.name()))
        .help(help)
        .description_static(help)
        .focus_ring(1.5, 1.0, theme.text)
        .size(WIDTH, height)
        .fill(theme.well)
        .clip_rounded(2.0)
        .cursor(Cursor::ResizeEw)
        .child(
            el().absolute(0.0, 0.0)
                .size(WIDTH, height)
                .a11y_hidden()
                .children(wave),
        )
        .children(s.marks(theme, height))
        .child(head)
        .on_drag(|w: &mut Window, d, tx| {
            if d.phase == Phase::Down {
                tx.focus("sample-wave", false);
            }
            change(w, |s| s.drag(d));
        });
    s.edge.slider(area, s)
}

#[test]
fn the_cursor_stops_after_ten_seconds_without_crossing_the_rest_of_the_sample() {
    let mut selection = project::Sample {
        sound: project::Id::new(),
        from: 100,
        end: 960_100,
        speed: model::Speed::new(1, 2).unwrap(),
        gain: model::ClipGain::UNITY,
        backwards: true,
    };
    let voice = sound::varispeed::Voice::at_root(960_000, 48_000, 48_000, (1, 2)).unwrap();
    assert_eq!(source(selection, voice, (0, 480_000)), Some(960_099));
    assert_eq!(source(selection, voice, (240_000, 480_000)), Some(840_099));
    assert_eq!(source(selection, voice, (479_999, 480_000)), Some(720_100));
    assert_eq!(source(selection, voice, (480_000, 480_000)), None);
    selection.backwards = false;
    assert_eq!(source(selection, voice, (240_000, 480_000)), Some(120_100));
    assert_eq!(source(selection, voice, (480_000, 480_000)), None);
}
