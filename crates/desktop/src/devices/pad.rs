//! Keep the instrument and its effects editable beside their sound.
mod gesture;
use gesture::Target;
pub(crate) use gesture::{State, observe};

use crate::{
    Window, automation, dial, shape,
    theme::{self, Theme},
    transport::button,
    window::Menu,
};
use project::{Axis, Device, Id};
use rune::{Color, Cursor, El, LineCap, Phase, Shape, Tx, canvas, col, el, row, text};
use studio::PadControl;

const HEIGHT: f32 = 94.;
const ACROSS: f32 = 112.;
const WIDE: f32 = 242.;
const STRIP: f32 = 108.;
/// What `Touch`, `Latch`, `Write` or `Return` takes beside a value.
const MODE: f32 = 38.;

pub(super) fn key(id: Id, axis: Axis) -> String {
    format!("assign-{}-{}", id.get(), axis.name())
}

fn pair(d: &Device) -> bool {
    d.is_plugin()
        || d.parameters()
            .iter()
            .filter(|k| !k.is_switch())
            .nth(1)
            .is_some()
}

pub(super) fn width(d: &Device, roomy: bool, tight: bool) -> f32 {
    if !roomy {
        return super::WIDTH;
    }
    if pair(d) {
        return WIDE;
    }
    if tight && d.parameters().is_empty() {
        return 124.;
    }
    if tight { 156. } else { super::WIDTH }
}

fn surface(values: [Option<f32>; 2], signal: Color, t: &Theme) -> Shape {
    let [x, y] = values;
    let across = |p: f32| 9. + p * (ACROSS - 18.);
    let up = |p: f32| HEIGHT - 9. - p * (HEIGHT - 18.);
    let mut ink = Shape::new().rounded_rect([0., 0., ACROSS, HEIGHT], t.edge(4.), t.well);
    for column in 0..=8_u8 {
        for row in 0..=8_u8 {
            let (weight, color) = if column % 4 == 0 && row % 4 == 0 {
                (2., t.quiet)
            } else {
                (1., t.line)
            };
            let x = across(f32::from(column) / 8.);
            let y = up(f32::from(row) / 8.);
            ink = ink.rounded_rect(
                [x - weight / 2., y - weight / 2., weight, weight],
                weight / 2.,
                color,
            );
        }
    }
    if let Some(x) = x.map(across) {
        ink = ink.segment([x, 4.], [x, HEIGHT - 4.], 1., LineCap::Round, signal);
    }
    if let Some(y) = y.map(up) {
        ink = ink.segment([4., y], [ACROSS - 4., y], 1., LineCap::Round, signal);
    }
    if x.is_some() || y.is_some() {
        let x = across(x.unwrap_or(0.5));
        let y = up(y.unwrap_or(0.5));
        ink = ink
            .rounded_rect([x - 7., y - 7., 14., 14.], 7., t.well)
            .rounded_rect([x - 5.5, y - 5.5, 11., 11.], 5.5, signal)
            .rounded_rect([x - 2.5, y - 2.5, 5., 5.], 2.5, t.well);
    }
    ink
}

fn moveable(face: El, key: String, target: Target, t: &Theme) -> El {
    face.key(key.clone())
        .focusable(true)
        .focus_ring(1.5, 1., t.text)
        .on_key(move |w: &mut Window, k, _| target.press(w, k))
        .on_focus_change(move |w: &mut Window, focused, _| {
            if !focused {
                target.blur(w);
            }
        })
        .on_drag(move |w: &mut Window, d, tx| {
            if d.phase == Phase::Down {
                tx.focus(&key, false);
            }
            target.drag(w, d);
        })
}

struct AxisView<'a> {
    axis: Axis,
    knob: &'a PadControl,
    value: f64,
    words: String,
    held: bool,
}

impl<'a> AxisView<'a> {
    fn of(w: &Window, part: Id, axis: Axis, knob: &'a PadControl) -> Self {
        let state = &w.gestures.pad;
        let value = state.value(part, axis, knob);
        let words = state
            .entry(
                Target {
                    part,
                    axis: Some(axis),
                },
                knob,
            )
            .map_or_else(
                || {
                    if let Some(knob) = knob.knob {
                        studio::parameter_text(knob, value)
                    } else {
                        knob.lane
                            .map_or_default(|i| w.studio.control_words(i, value))
                    }
                },
                String::from,
            );
        Self {
            axis,
            knob,
            value,
            words,
            held: knob.lane.is_some_and(|at| w.studio.is_held(at)),
        }
    }

    /// Who has the control now. Say it in words, because the button
    /// that says so to the eye is beside this and not in it.
    const fn state(&self) -> &'static str {
        match (self.held, self.knob.lane) {
            (true, _) => "Held",
            (false, Some(_)) => "Automated",
            (false, None) => "",
        }
    }

    /// Choose how long a hand stays, or give the lane back.
    fn mode(&self, w: &Window, t: &Theme) -> Option<El> {
        let at = self.knob.lane?;
        Some(automation::mode_for(w, at, "pad-how", t).w(MODE).px(1.))
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "a position from zero to one"
    )]
    fn share(&self) -> f32 {
        self.knob.setting.share(self.value) as f32
    }

    fn slider(&self, part: Id, called: &str, face: El, t: &Theme) -> El {
        let axis = self.axis;
        let id = format!("pad-{}-{}", part.get(), axis.name());
        let target = Target {
            part,
            axis: Some(axis),
        };
        let setting = &self.knob.setting;
        let title = format!("{called} {} value", axis.name());
        let state = match self.state() {
            "" => String::new(),
            state => format!("{state}. "),
        };
        let description = format!(
            "{state}{}. Drag up or right, use the arrow keys or type a value. Double-click to reset.",
            setting.name
        );
        moveable(face, id, target, t)
            .role("slider")
            .label(title)
            .description(description)
            .range_value(self.knob.limited(self.value), setting.least, setting.most)
            .a11y_value(&self.words)
            .cursor(Cursor::ResizeEw)
            .on_step(move |w: &mut Window, by, _| target.step(w, by, false))
            .on_step_limit(move |w: &mut Window, end, _| target.limit(w, end))
            .on_set_value(move |w: &mut Window, to, _| target.number(w, to))
    }

    fn dial(&self, w: &Window, part: Id, called: &str, signal: Color, t: &Theme) -> El {
        let at = self.share();
        let face = canvas(dial::knob((0., at), (at, at), signal, t)).size(dial::SIDE, dial::SIDE);
        let label = col()
            .gap(4.)
            .grow(1.)
            .shrink()
            .child(
                text(&self.knob.setting.name)
                    .font(theme::small())
                    .color(t.quiet)
                    .truncate(),
            )
            .child(text(&self.words).font(t.label()).color(t.text).truncate());
        let slider = self.slider(
            part,
            called,
            row()
                .w_full()
                .h(HEIGHT)
                .items_center()
                .fill(t.well)
                .hover_fill(t.control)
                .clip_rounded(t.edge(4.))
                .child(face)
                .child(label),
            t,
        );
        // Under the value, and not a part of what can be dragged.
        let mode = self.mode(w, t);
        el().w_full()
            .h(HEIGHT)
            .child(slider)
            .children(mode.map(|mode| mode.absolute(dial::SIDE, HEIGHT - 24.)))
    }
}

fn selector(
    w: &Window,
    d: &Device,
    called: &str,
    axis: Axis,
    v: Option<&AxisView<'_>>,
    signal: Color,
    t: &Theme,
) -> El {
    let part = d.id;
    let name = v.map_or_else(
        || {
            if d.axes()[axis.index()].is_some() {
                "Unavailable"
            } else {
                "Assign"
            }
        },
        |v| v.knob.setting.name.as_str(),
    );
    let title = format!("Assign {} on {called}", axis.name());
    let choose = button(&key(part, axis), &title, t)
        .w(STRIP)
        .h(22.)
        .px(5.)
        .gap(4.)
        .justify_start()
        .a11y_value(name)
        .disabled(!d.can_assign_axes())
        .child(text(axis.name()).font(t.index()).color(t.text))
        .child(text(name).font(t.label()).color(t.text).truncate().shrink())
        .child(el().grow(1.))
        .child(shape::unfolded(t.quiet))
        .on_press(move |w: &mut Window, tx: &mut Tx| w.open_menu(Menu::Axis(part, axis), tx));
    let readout = if let Some(v) = v {
        let mode = v.mode(w, t);
        // `-1200 cents` has to fit beside `Return`.
        let (wide, inside, font) = if mode.is_some() {
            let wide = STRIP - MODE - 2.;
            (wide, wide, theme::small())
        } else {
            (STRIP, STRIP - 6., t.label())
        };
        let track = el()
            .size(wide, 2.)
            .fill(t.on)
            .child(el().size(wide * v.share(), 2.).fill(signal));
        let face = col()
            .w(wide)
            .h(22.)
            .items_center()
            .justify_center()
            .fill(t.well)
            .hover_fill(t.control)
            .clip_rounded(t.edge(2.))
            .child(
                text(&v.words)
                    .font(font)
                    .color(t.text)
                    .truncate()
                    .max_w(inside),
            )
            .child(track.absolute(0., 20.));
        row()
            .w(STRIP)
            .gap(2.)
            .items_center()
            .child(v.slider(part, called, face, t).help(v.words.as_str()))
            .children(mode)
    } else {
        el().size(STRIP, 22.)
            .fill(t.well)
            .radius(t.edge(2.))
            .a11y_hidden()
    };
    col().gap(1.).child(choose).child(readout)
}

pub(super) fn view(
    w: &Window,
    (track, at): (usize, usize),
    d: &Device,
    called: &str,
    t: &Theme,
) -> Option<El> {
    if d.is_plugin()
        && (w.studio.condition(track, at) != Some(studio::Condition::Running)
            || (d.xy.is_none()
                && !w
                    .studio
                    .settings(track, at)
                    .iter()
                    .any(|s| s.steps != 1 && s.most > s.least)))
    {
        return None;
    }
    let controls = w.studio.pad_controls(track, at);
    let part = d.id;
    let views = [Axis::X, Axis::Y].map(|axis| {
        controls[axis.index()]
            .as_ref()
            .map(|k| AxisView::of(w, part, axis, k))
    });
    let signal = w.paint(Some(track), t).signal;
    if !pair(d) {
        return views
            .iter()
            .flatten()
            .next()
            .map(|v| v.dial(w, part, called, signal, t));
    }
    let shares = views.each_ref().map(|v| v.as_ref().map(AxisView::share));
    let mut face = el()
        .size(ACROSS, HEIGHT)
        .child(canvas(surface(shares, signal, t)).size(ACROSS, HEIGHT));
    if shares.iter().any(Option::is_some) {
        let target = Target { part, axis: None };
        let values = views
            .iter()
            .flatten()
            .map(|v| {
                let state = match v.state() {
                    "" => String::new(),
                    state => format!(", {}", state.to_lowercase()),
                };
                let name = &v.knob.setting.name;
                format!("{} {name} {}{state}", v.axis.name(), v.words)
            })
            .collect::<Vec<_>>()
            .join(", ");
        face = moveable(face, format!("pad-{}", part.get()), target, t)
            .role("group")
            .label(format!("{called} XY pad"))
            .a11y_value(values)
            .description("Drag or use arrows. Shift for fine control. Double-click to reset.");
    } else {
        face = face.child(
            el().absolute(0., 0.)
                .size(ACROSS, HEIGHT)
                .justify_center()
                .items_center()
                .child(text("Assign X or Y").font(t.label()).color(t.quiet)),
        );
    }
    let controls = col().gap(4.).children(
        [Axis::X, Axis::Y]
            .map(|axis| selector(w, d, called, axis, views[axis.index()].as_ref(), signal, t)),
    );
    Some(
        row()
            .h(HEIGHT)
            .w_full()
            .gap(8.)
            .items_center()
            .child(face)
            .child(controls),
    )
}
