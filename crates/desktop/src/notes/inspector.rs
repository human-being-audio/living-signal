//! Give the keyboard's single-step edits a visible place. The cursor
//! describes the next note until there is a selection.

use rune::{El, Key, KeyEvent, Mods, Tx, col, el, row, text};
use studio::{exact_point, key_name, length};
use timing::MeterMap;

use super::{NoteLane, Open, Window, entry, pins};
use crate::{
    glyph,
    theme::{self, Look, Theme},
    transport::button,
};

#[derive(Clone, Copy, PartialEq)]
enum Field {
    At,
    Pitch,
    Length,
}

impl Field {
    const fn name(self) -> &'static str {
        match self {
            Self::At => "Position",
            Self::Pitch => "Pitch",
            Self::Length => "Length",
        }
    }

    const fn action(self, add: bool) -> (&'static str, &'static str) {
        match (self, add) {
            (Self::At, false) => ("One step earlier", "Left"),
            (Self::At, true) => ("One step later", "Right"),
            (Self::Pitch, false) => ("One semitone lower", "Down"),
            (Self::Pitch, true) => ("One semitone higher", "Up"),
            (Self::Length, false) => ("One step shorter", "Shift+Left"),
            (Self::Length, true) => ("One step longer", "Shift+Right"),
        }
    }

    fn nudge(self, window: &mut Window, add: bool, tx: &mut Tx) {
        let key = match (self, add) {
            (Self::Pitch, false) => Key::Down,
            (Self::Pitch, true) => Key::Up,
            (_, false) => Key::Left,
            (_, true) => Key::Right,
        };
        let mods = Mods {
            shift: self == Self::Length,
            ..Mods::NONE
        };
        entry::move_or_edit(window, &KeyEvent { key, mods }, tx);
        tx.focus("notes", true);
    }

    fn step(self, add: bool, beside: bool, theme: &Theme) -> El {
        let (label, shortcut) = self.action(add);
        let icon = if self == Self::At {
            glyph::step(add, theme.text)
        } else if add {
            glyph::add(theme.text)
        } else {
            glyph::minus(theme.text)
        };
        button(&format!("note-{}-{add}", self.name()), label, theme)
            .description_static(shortcut)
            .help(format!("{label} ({shortcut})"))
            .size(if beside { 30.0 } else { 24.0 }, 30.0)
            .fill(theme.stepper())
            .hover_fill(theme.over_control)
            .press_fill(theme.on)
            .px(0.0)
            .radius(theme.edge(5.0))
            .press_on_return()
            .child(icon)
            .on_press(move |w: &mut Window, tx: &mut Tx| self.nudge(w, add, tx))
    }

    fn view(self, value: &str, beside: bool, theme: &Theme) -> El {
        let width = if beside {
            80.0
        } else if self == Self::Length {
            78.0
        } else {
            58.0
        };
        let readout = col()
            .w(width)
            .h(30.0)
            .fill(theme.readout())
            .items_center()
            .justify_center()
            .children((!beside).then(|| text(self.name()).font(theme::small()).color(theme.quiet)))
            .child(
                text(value)
                    .font(theme.number())
                    .color(theme.text)
                    .max_w(width)
                    .truncate(),
            );
        let step = row()
            .items_center()
            .gap(1.0)
            .fill(theme.readout())
            .border(if theme.look == Look::Folio { 0. } else { 1. }, theme.line)
            .radius(theme.edge(6.0))
            .help(format!("{} {value}", self.name()))
            .child(self.step(false, beside, theme))
            .child(readout)
            .child(self.step(true, beside, theme))
            .children((theme.look == Look::Folio).then(|| {
                el().absolute(0., 29.)
                    .w_full()
                    .h(1.)
                    .fill(theme.line)
                    .a11y_hidden()
            }));
        if beside {
            field(self.name(), step, theme)
        } else {
            step
        }
    }
}

pub(super) fn controls(window: &Window, open: &Open, beside: bool, theme: &Theme) -> El {
    let meter = window.clip_meter();
    let meters = MeterMap::from(meter);
    let Some((key, point, duration)) = open.entry(window) else {
        return el();
    };
    let notes = || open.selected.iter().map(|s| &s.note);
    let at = if notes().all(|n| n.at == point) {
        exact_point(point, &meters)
    } else {
        "Mixed".into()
    };
    let (low, high) = notes().fold((key, key), |(lo, hi), n| (lo.min(n.key), hi.max(n.key)));
    let pitch = if low == high {
        key_name(key)
    } else {
        format!("{}–{}", key_name(low), key_name(high))
    };
    let duration = if notes().all(|n| n.length == duration) {
        length(duration, meter)
    } else {
        "Mixed".into()
    };
    let action = entry::action(window, open, theme);
    let fields = if beside { col() } else { row().items_center() };
    fields
        .gap(if beside { 8.0 } else { 6.0 })
        .child(Field::At.view(&at, beside, theme))
        .child(Field::Pitch.view(&pitch, beside, theme))
        .child(Field::Length.view(&duration, beside, theme))
        .child(if beside {
            action.w_full().h(34.0)
        } else {
            action
        })
}

/// The same controls move above the paper if a column would leave
/// too little room for a bar, or the controls would need scrolling.
pub(super) const WIDTH: f32 = 232.0;
pub(super) fn fits(width: f32, height: f32) -> bool {
    width >= 1_000.0 && height >= 506.0
}

fn field(label: &str, widget: El, theme: &Theme) -> El {
    row()
        .w_full()
        .items_center()
        .child(text(label).font(theme.label()).color(theme.quiet))
        .child(el().grow(1.0))
        .child(widget)
}

fn lanes(open: &Open, span: (i32, i32), dial: Option<rune::Color>, theme: &Theme) -> El {
    let lane = |one: NoteLane| {
        one.mark(open.lane == one, false, true, theme)
            .px(10.0)
            .w(102.0)
            .h(28.0)
            .radius(theme.edge(5.0))
            .press_fill(
                if open.lane == one && matches!(theme.look, Look::Relay | Look::Orbit) {
                    theme.over_key()
                } else {
                    theme.on
                },
            )
    };
    let value = pins::fader(open, span, dial, theme);
    let group = col().role("radiogroup").label("Note lane").gap(4.0);
    if dial.is_some() && theme.look == Look::Orbit {
        let modes = [
            NoteLane::Velocity,
            NoteLane::Release,
            NoteLane::Tuning,
            NoteLane::Chance,
        ];
        return row()
            .key("note-values")
            .items_center()
            .gap(6.0)
            .child(group.children(modes.map(lane)))
            .child(row().key("value-label").w(100.0).child(value));
    }
    col()
        .key("note-values")
        .gap(8.0)
        .child(
            group
                .child(
                    row()
                        .gap(4.0)
                        .child(lane(NoteLane::Velocity))
                        .child(lane(NoteLane::Release)),
                )
                .child(
                    row()
                        .gap(4.0)
                        .child(lane(NoteLane::Tuning))
                        .child(lane(NoteLane::Chance)),
                ),
        )
        .child(
            if dial.is_some() {
                row().w_full().child(value)
            } else {
                field(open.lane.name(), value, theme)
            }
            .key("value-label"),
        )
}

fn section(theme: &Theme) -> El {
    col()
        .px(12.0)
        .py(12.0)
        .gap(8.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.line)
}

/// Leave the three readouts in place as the selection changes.
pub(super) fn panel(
    window: &Window,
    open: &Open,
    clip: &project::Clip,
    span: (i32, i32),
    height: f32,
    theme: &Theme,
) -> El {
    let [name, length, shorter, longer, grid, sound] =
        super::tools::clip_buttons(window, open, clip, true, true, theme);
    let paint = open.paint(window, theme);
    let dial = (height >= 562.0).then_some(paint.signal);
    let size = if dial.is_some() { 30.0 } else { 26.0 };
    let key = |button: El| {
        button
            .size(size, size)
            .fill(theme.stepper())
            .radius(theme.edge(5.0))
            .px(0.0)
            .press_fill(theme.on)
    };
    let multiple = open.sources.len() > 1;
    let name = if window.naming.is_on() || multiple {
        name.shrink()
    } else {
        name.px(0.0)
            .gap(6.0)
            .h(size)
            .fill(theme.panel)
            .radius(theme.edge(5.0))
            .child(glyph::edit(theme.quiet))
            .child(el().grow(1.0))
    };
    let bars = row()
        .items_center()
        .gap(4.0)
        .w(144.0)
        .justify_center()
        .fill(theme.readout())
        .h(size)
        .radius(theme.edge(5.0))
        .child(key(shorter))
        .child(row().w(74.0).justify_center().child(length))
        .child(key(longer));
    let title = match open.selected.len() {
        0 => "NOTE CURSOR".into(),
        1 => "SELECTED NOTE".into(),
        n => format!("{n} NOTES"),
    };
    let preview = (height >= 622.0).then(|| {
        crate::arrangement::clip_overview(clip, open.cursor, window.clip_meter(), paint, theme)
            .key("first-score")
    });
    col()
        .key("clip-toolbar")
        .w(WIDTH)
        .h_full()
        .fill(theme.panel)
        .border_sides(
            if theme.look == Look::Folio {
                [0., 0., 0., 1.]
            } else {
                [0., 1., 0., 0.]
            },
            theme.line,
        )
        .child(clip_fields(
            name,
            sound,
            preview,
            bars,
            grid,
            (size, multiple),
            theme,
        ))
        .child(
            section(theme)
                .key("inspected-values")
                .child(text(title).font(theme.legend()).color(theme.quiet))
                .child(controls(window, open, true, theme)),
        )
        .child(el().grow(1.0))
        .child(
            col()
                .key("lane-tools")
                .px(12.0)
                .py(12.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], theme.line)
                .child(lanes(open, span, dial, theme)),
        )
}
pub(super) fn docked(window: &Window, open: &Open, span: (i32, i32), height: f32, t: &Theme) -> El {
    let dial = (height >= 368.).then(|| open.paint(window, t).signal);
    let title = match open.selected.len() {
        0 => "NOTE CURSOR".into(),
        1 => "SELECTED NOTE".into(),
        n => format!("{n} NOTES"),
    };
    col()
        .key("clip-toolbar")
        .w(WIDTH)
        .h_full()
        .fill(t.panel)
        .border_sides(
            if t.look == Look::Folio {
                [0., 0., 0., 1.]
            } else {
                [0., 1., 0., 0.]
            },
            t.line,
        )
        .child(
            col()
                .key("inspected-values")
                .px(12.)
                .py(8.)
                .gap(6.)
                .child(text(title).font(t.legend()).color(t.quiet))
                .child(controls(window, open, true, t)),
        )
        .child(el().grow(1.))
        .child(
            col()
                .key("lane-tools")
                .px(12.)
                .py(10.)
                .border_sides([1., 0., 0., 0.], t.line)
                .child(lanes(open, span, dial, t)),
        )
}

fn clip_fields(
    name: El,
    sound: El,
    preview: Option<El>,
    bars: El,
    grid: El,
    (size, multiple): (f32, bool),
    theme: &Theme,
) -> El {
    let sound = sound
        .h(size)
        .radius(theme.edge(5.))
        .gap(6.)
        .child(glyph::sound(theme.text));
    let grid = grid
        .grow(1.)
        .min_w(0.)
        .h(size)
        .radius(theme.edge(5.))
        .gap(6.)
        .px(7.)
        .press_fill(theme.on)
        .child(crate::shape::unfolded(theme.quiet));
    let mut sound = Some(sound);
    section(theme)
        .key("inspected-clip")
        .child(
            row()
                .h(size)
                .items_center()
                .gap(6.)
                .child(name.grow(1.).min_w(0.))
                .children(if multiple { None } else { sound.take() }),
        )
        .children(preview)
        .child(field("Clip length", bars, theme))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(6.)
                .child(grid)
                .children(sound),
        )
}
