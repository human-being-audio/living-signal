//! The strip under the notes. The note fill always shows velocity.
//! The chosen lane shows the same value on every open instrument.

use std::rc::Rc;

use project::Note;
use rune::{Cursor, El, Key, Phase, Shape, canvas, el, row, text};
use timing::Meter;

use super::{Held, KEYS, NoteLane, Open, Shown, Window, beats, head, ruled};
use crate::{
    selection::key,
    theme::{self, Look, Paint, Theme},
    transport::button,
};

pub(super) const LANE: f32 = 56.0;
pub(super) const REACH: f32 = 50.0;
const PIN: f32 = 3.0;
const CAP: f32 = 8.0;
const INSET: f32 = 1.0;
const GRIP: f32 = 11.0;
const FADER: f32 = 112.0;
const VALUE: &str = "note-value";
const CENTER: f32 = LANE / 2.0;

impl NoteLane {
    const fn origin(self) -> f32 {
        match self {
            Self::Velocity | Self::Release | Self::Chance => LANE - 2.0,
            Self::Tuning => CENTER,
        }
    }

    #[expect(clippy::cast_possible_truncation, reason = "within 50 pixels")]
    fn height(self, raw: i32) -> f32 {
        let reach = if self == Self::Tuning { 0.5 } else { 1.0 };
        let fraction = self.amount(raw) / self.travel();
        REACH * fraction.clamp(-reach, reach) as f32
    }

    fn caps(self, raw: i32, high: f32) -> impl Iterator<Item = (f32, f32)> {
        let top = (self.origin() - high - 1.0).clamp(0.0, LANE - PIN);
        let beyond = self == Self::Tuning && self.amount(raw).abs() > 100.0;
        let second = if high > 0.0 { top + 5.0 } else { top - 5.0 };
        std::iter::once((top, PIN)).chain(beyond.then_some((second, PIN / 2.0)))
    }

    /// A chord shares one column of full-height sliders. Near a cap, take
    /// the closest one, front to back. Elsewhere keep the whole grip.
    fn near_cap(self, notes: &[Shown], scale: f32, x: f32, y: f32) -> Option<&Shown> {
        let mut nearest = None;
        let margin = (GRIP - PIN) / 2.0;
        let mut best = margin * margin;
        for shown in notes.iter().rev() {
            let note = &shown.hit.note;
            let local = x - beats(note.at) * scale;
            if !(0.0..GRIP).contains(&local) {
                continue;
            }
            let dx = local - local.clamp(INSET, INSET + CAP);
            let raw = self.read(note);
            for (top, height) in self.caps(raw, self.height(raw)) {
                let dy = y - y.clamp(top, top + height);
                let squared = dx.mul_add(dx, dy * dy);
                if squared < best {
                    nearest = Some(shown);
                    best = squared;
                }
            }
        }
        nearest
    }

    fn guide(self, theme: &Theme) -> El {
        let label = |word: &str, y| {
            text(word)
                .absolute(6.0, y)
                .font(theme::small())
                .color(theme.quiet)
        };
        let tuning = self == Self::Tuning;
        el().size(KEYS, LANE)
            .sticky_left(0.0)
            .fill(theme.ground)
            .a11y_hidden()
            .child(label(if tuning { "+100" } else { "100%" }, 2.0))
            .children(tuning.then(|| label("0 ct", CENTER - 7.0)))
            .child(label(if tuning { "-100" } else { "0%" }, LANE - 16.0))
    }

    fn slider(self, raw: i32) -> El {
        let (low, high) = self.bounds();
        row()
            .role("slider")
            .range_value(
                self.amount(raw),
                self.amount(low.min(raw)),
                self.amount(high),
            )
            .range_step(1.0)
    }

    pub(super) fn mark(self, active: bool, compact: bool, beside: bool, theme: &Theme) -> El {
        let lane = self.name();
        let ink = match (theme.look, active) {
            (Look::Relay | Look::Orbit, true) => theme.well,
            (_, true) => theme.text,
            _ => theme.quiet,
        };
        let ground = match (theme.look, active) {
            (Look::Relay | Look::Orbit, true) => theme.text,
            (Look::Folio, _) => theme.panel,
            (_, true) => theme.on,
            (_, false) => theme.control,
        };
        let symbol = |ink| match self {
            Self::Velocity => crate::glyph::velocity(ink),
            Self::Release => crate::glyph::release(ink),
            Self::Tuning => crate::glyph::tuning(ink),
            Self::Chance => crate::glyph::chance(ink),
        };
        button(&format!("lane-{lane}"), &format!("Show {lane}"), theme)
            .role("radio")
            .checked(active)
            .px(if compact { 4.0 } else { 6.0 })
            .radius(theme.edge(2.0))
            .fill(ground)
            .hover_fill(if active { ground } else { theme.over_control })
            .gap(if beside { 8.0 } else { 0.0 })
            .children(beside.then(|| symbol(ink)))
            .child(text(lane).font(theme.label()).color(ink))
            .children(beside.then(|| el().grow(1.0)))
            .children(active.then(|| {
                if beside && theme.look == Look::Orbit {
                    el().absolute(89., 11.).size(6., 6.).radius(3.).fill(ink)
                } else if beside {
                    el().absolute(0.0, 6.0)
                        .size(2.0, 16.0)
                        .radius(1.0)
                        .fill(ink)
                } else {
                    el().absolute(5.0, 21.0).size(14.0, 2.0).fill(ink)
                }
            }))
            .press_on_return()
            .help(self.help())
            .on_key(move |window: &mut Window, key, tx| {
                let forward = match key.key {
                    Key::Left | Key::Up => false,
                    Key::Right | Key::Down => true,
                    _ => return false,
                };
                let next = match (self, forward) {
                    (Self::Velocity, true) | (Self::Tuning, false) => Self::Release,
                    (Self::Release, true) | (Self::Chance, false) => Self::Tuning,
                    (Self::Tuning, true) | (Self::Velocity, false) => Self::Chance,
                    (Self::Chance, true) | (Self::Release, false) => Self::Velocity,
                };
                window.show_note_lane(next);
                tx.focus(format!("lane-{}", next.name()), true);
                true
            })
            .on_press(move |window: &mut Window, tx: &mut rune::Tx| {
                window.show_note_lane(self);
                tx.focus(VALUE, true);
            })
    }
}

pub(super) fn controls(open: &Open, span: (i32, i32), compact: bool, theme: &Theme) -> El {
    let lanes = [
        NoteLane::Velocity,
        NoteLane::Release,
        NoteLane::Tuning,
        NoteLane::Chance,
    ];
    let buttons = row()
        .role("radiogroup")
        .label("Note lane")
        .gap(1.0)
        .children(lanes.map(|lane| lane.mark(open.lane == lane, compact, false, theme)));
    row()
        .key("note-values")
        .gap(4.0)
        .items_center()
        .child(buttons)
        .child(
            row()
                .key("value-label")
                .child(fader(open, span, None, theme)),
        )
}

pub(super) fn inside(note: &Note, selected: bool, height: f32, look: (Paint, &Theme)) -> El {
    // The softest can still be seen.
    let high = (f32::from(note.velocity.get()) / f32::from(u16::MAX) * height).max(2.0);
    el().absolute(0.0, height - high)
        .w_full()
        .h(high)
        .fill(ink(selected, look))
}

const fn ink(selected: bool, (paint, theme): (Paint, &Theme)) -> rune::Color {
    if selected { theme.text } else { paint.signal }
}

pub(super) fn lane(
    open: &Open,
    notes: &Rc<[Shown]>,
    (width, meter): (f32, Meter),
    theme: &Theme,
) -> El {
    let mut lines = ruled(Shape::new(), (width, LANE), meter, open.beat, theme);
    if open.writing.is_some() {
        lines = spans(lines, width, open, notes, theme);
    }
    let lines = canvas(lines);
    let lines = lines.absolute(0.0, 0.0).size(width, LANE).a11y_hidden();
    let field = open.lane;
    let mut paper = el().size(width, LANE).hit().child(lines);
    if field == NoteLane::Tuning {
        paper = paper.child(
            el().absolute(0.0, CENTER)
                .size(width, 1.0)
                .fill(theme.quiet)
                .a11y_hidden(),
        );
    }
    for i in 0..notes.len() {
        paper = paper.child(pin(notes, i, open, theme));
    }
    let last = if matches!(open.held, Some(Held::Pin { .. })) {
        notes.last().filter(|one| one.selected)
    } else if !open.typed.is_empty() {
        open.selected
            .last()
            .and_then(|note| notes.iter().find(|one| one.hit == *note))
    } else {
        None
    };
    let says = last.map(|one| {
        let note = &one.hit.note;
        let raw = field.read(note);
        let y = field.origin() - field.height(raw);
        let shown = if open.typed.is_empty() {
            field.words(raw)
        } else {
            open.typed.clone()
        };
        let room = if field == NoteLane::Tuning {
            88.0
        } else {
            44.0
        };
        let right = beats(note.at) * open.beat + CAP + 2.0;
        let left = if right + room > width {
            (right - CAP - room).max(0.0)
        } else {
            right
        };
        row()
            .absolute(left, (y - 8.0).clamp(1.0, LANE - 17.0))
            .h(16.0)
            .px(3.0)
            .items_center()
            .fill(theme.ground)
            .child(text(shown.as_str()).font(theme::small()).color(theme.text))
    });
    row()
        .sticky_bottom(0.0)
        .h(LANE)
        .fill(theme.ground)
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.line)
        .child(field.guide(theme))
        .child(paper.child(head(open, LANE, theme)).children(says))
}

/// The translucent field reaches to the end of a note. It carries
/// no input. The cap at the onset remains the only handle, even for
/// several notes on one step.
fn spans(mut paper: Shape, width: f32, open: &Open, notes: &[Shown], theme: &Theme) -> Shape {
    let lane = open.lane;
    for ratio in [0.25, 0.5, 0.75] {
        let y = (LANE * ratio).round();
        paper = paper.rect([0.0, y, width, 1.0], theme.quiet.alpha(0.11));
    }
    for shown in notes {
        let note = &shown.hit.note;
        let high = lane.height(lane.read(note));
        let left = beats(note.at) * open.beat;
        let top = lane.origin() - high.max(0.0);
        let width = (beats(note.length) * open.beat - 3.0).max(1.0);
        let ink = ink(shown.selected, (shown.paint, theme));
        let end = lane.origin() - high;
        paper = match theme.look {
            Look::Relay => {
                let mut rise = paper.rect([left + 1., top, width, high.abs()], ink.alpha(0.34));
                for at in 1..=12_u8 {
                    let offset = 4. * f32::from(at);
                    if offset < high.abs() {
                        let y = lane.origin() - offset * high.signum();
                        rise = rise.rect([left + 1., y, width, 1.], theme.ground);
                    }
                }
                rise.rect([left + 1., end - 1., width, 2.], ink)
            }
            Look::Folio => paper
                .rect([left + 1., end, width, 1.], ink)
                .rect([left + width, end - 2., 1., 5.], ink),
            Look::Orbit => paper
                .rounded_rect([left + 1., top, width, high.abs()], 4., ink.alpha(0.2))
                .rounded_rect([left + 2., end - 1.5, width, 3.], 1.5, ink.alpha(0.72)),
            Look::Original => paper
                .rect([left + 1., top, width, high.abs()], ink.alpha(0.16))
                .rect([left + 1., end - 1., width, 2.], ink.alpha(0.52)),
        };
    }
    paper
}

fn pin(notes: &Rc<[Shown]>, index: usize, open: &Open, theme: &Theme) -> El {
    let shown = &notes[index];
    let note = &shown.hit.note;
    let own = Rc::clone(notes);
    let steps = Rc::clone(notes);
    let field = open.lane;
    let raw = field.read(note);
    let high = field.height(raw);
    let origin = field.origin();
    let ink = ink(shown.selected, (shown.paint, theme));
    let beat = open.beat;
    let left = beats(note.at) * beat;
    field
        .slider(raw)
        .key(format!("pin-{}", shown.key))
        // Each note already has a keyboard stop. A reader can still step the pin.
        .tab_index(-1)
        .label(format!("{} of {}", field.name(), shown.name))
        .a11y_value(field.words(raw))
        .absolute(left, 0.0)
        .size(GRIP, LANE)
        .cursor(Cursor::ResizeNs)
        .child(
            el().absolute(INSET, origin - high.max(0.0))
                .size(PIN, high.abs())
                .fill(ink),
        )
        .children(field.caps(raw, high).map(|(y, height)| {
            if open.writing.is_some() && height == PIN {
                el().absolute(INSET, (y - 2.5).clamp(0.0, LANE - CAP))
                    .size(CAP, CAP)
                    .radius(if theme.look == Look::Relay {
                        0.
                    } else {
                        CAP / 2.
                    })
                    .fill(ink)
                    .border(1.0, theme.ground)
            } else {
                el().absolute(INSET, y).size(CAP, height).fill(ink)
            }
        }))
        .on_step(move |window: &mut Window, by, tx| {
            window.take_pin(&steps[index].hit);
            window.step_value(by, tx.mods().shift, tx.mods().alt);
            tx.focus(VALUE, true);
        })
        .on_drag(move |window: &mut Window, drag, tx| {
            let mut target = &own[index];
            if drag.phase == Phase::Down {
                target = field
                    .near_cap(&own, beat, left + drag.x, drag.y)
                    .unwrap_or(target);
                // Rune counts clicks on the same slider. Two neighbouring
                // caps can share it without making a double-click.
                if drag.clicks == 2
                    && window
                        .open
                        .as_ref()
                        .and_then(|open| open.selected.last())
                        .is_none_or(|last| key(last) != key(&target.hit))
                {
                    drag.clicks = 1;
                }
                tx.focus(VALUE, false);
            }
            window.pull_pin(&target.hit, drag);
        })
}

/// The range is what the selection spans. A single tuning always starts
/// at the center line. The amount still uses the full range of the song.
pub(super) fn fader(
    open: &Open,
    (low, high): (i32, i32),
    dial: Option<rune::Color>,
    theme: &Theme,
) -> El {
    let field = open.lane;
    let shown = if !open.typed.is_empty() {
        open.typed.clone()
    } else if low == high {
        field.words(low)
    } else {
        format!("{}–{}", field.words(low), field.words(high))
    };
    let text_value = if shown.len() > 17 && open.typed.is_empty() {
        "Mixed"
    } else {
        shown.as_str()
    };
    let help = format!(
        "{} {} Shift for fine steps. Alt and arrows for one stored step.",
        shown,
        field.help()
    );
    let slider = field
        .slider(open.last_value())
        .key(VALUE)
        .label(field.name())
        .description_static(field.help())
        .a11y_value(shown.as_str())
        .help(&help)
        .focusable(true)
        .focus_ring(1.5, -1.0, theme.text)
        .items_center();
    let slider = if let Some(signal) = dial {
        slider
            .w_full()
            .h(if theme.look == Look::Orbit {
                124.0
            } else {
                88.0
            })
            .radius(theme.edge(7.0))
            .hover_fill(theme.ground)
            .cursor(Cursor::ResizeNs)
            .child(super::dial::view(
                field,
                (low, high),
                text_value,
                signal,
                theme,
            ))
    } else {
        linear(slider, field, (low, high), text_value, theme)
    };
    slider
        .on_drag(move |window: &mut Window, drag, tx| {
            if drag.phase == Phase::Down {
                tx.focus(VALUE, false);
            }
            let distance = if dial.is_some() {
                drag.dx - drag.dy
            } else {
                drag.dx
            };
            window.pull_value(distance / FADER, drag);
        })
        .on_step(|window: &mut Window, by, tx| {
            window.step_value(by, tx.mods().shift, tx.mods().alt);
        })
        .on_step_limit(|window: &mut Window, end, _| window.value_limit(end))
        .on_focus_change(|window: &mut Window, focused, _| {
            if !focused && let Some(open) = &mut window.open {
                open.typed.clear();
            }
        })
        .on_key(|window: &mut Window, key, _| window.key_on_value(key))
}

fn linear(slider: El, field: NoteLane, (low, high): (i32, i32), words: &str, theme: &Theme) -> El {
    let inside = FADER - 2.0;
    let place = |raw| {
        (field.height(raw) / REACH + if field == NoteLane::Tuning { 0.5 } else { 0.0 }) * inside
    };
    let mut from = place(low);
    let mut to = place(high);
    if low == high {
        from = from.min(place(0));
        to = to.max(place(0));
    }
    let fill = el()
        .absolute(from.min(inside - 1.0), 0.0)
        .size((to - from).max(1.0), 22.0)
        .fill(theme.on);
    slider
        .w(FADER)
        .h(24.0)
        .px(6.0)
        .fill(theme.control)
        .border(1.0, theme.ground)
        .clip_rounded(0.0)
        .cursor(Cursor::ResizeEw)
        .child(fill)
        .children((field == NoteLane::Tuning).then(|| {
            el().absolute(inside / 2.0, 18.0)
                .size(1.0, 4.0)
                .fill(theme.text)
        }))
        .child(text(words).font(theme::small()).color(theme.text))
}
