//! The bars over the Arrangement, where the song starts, and what repeats.

use project::{Edit, Region};
use rune::{Cursor, El, Key, Phase, Shape, canvas, col, el, row, text};
use studio::{Command, exact_point, span};
use timing::Quarters;

use crate::{
    Window,
    arrangement::{EDGE, HEADER, SLIP},
    bars::{Snap, numbers},
    notes::beats,
    theme::{self, Theme},
    transport::button,
};

const NUMBERS: f32 = 26.0;
const LOOP: f32 = 12.0;
pub(crate) const RULER: f32 = NUMBERS + LOOP;

/// The loop while it is being pulled, and by what.
#[derive(Clone, Copy)]
pub(crate) struct Looped {
    by: Grip,
    before: Region,
    now: Region,
}

#[derive(Clone, Copy)]
enum Grip {
    /// None of it. A new one is drawn from here.
    New(f32),
    Start,
    Middle,
    End,
}

/// A loop after what holds it has gone somewhere else. `to` says where that is.
fn pulled(by: Grip, before: Region, to: impl Fn(Quarters) -> Quarters) -> Region {
    let end = before.at.plus(before.length).unwrap_or(before.at);
    match by {
        Grip::New(_) => before,
        Grip::Start => {
            let latest = end.minus(Region::SHORTEST).unwrap_or(before.at);
            let at = to(before.at).clamp(Quarters::ZERO, latest.max(Quarters::ZERO));
            between(at, end, before.on)
        }
        Grip::Middle => {
            let at = to(before.at).max(Quarters::ZERO);
            Region { at, ..before }
        }
        Grip::End => between(before.at, to(end), before.on),
    }
}

fn between(at: Quarters, end: Quarters, on: bool) -> Region {
    let length = end.minus(at).unwrap_or_default().max(Region::SHORTEST);
    Region { at, length, on }
}

/// On Auto, a loop goes by at least a beat. Its minimum length still applies.
fn automatic(window: &Window) -> Snap {
    match window.arranged.snap() {
        Snap::Sixteenth => Snap::Beat,
        snap => snap,
    }
}

/// The bars, and how close to look.
pub(crate) fn view(window: &Window, width: f32, theme: &Theme) -> El {
    let mut over = start(window, width, theme);
    let region = looped(window, width, theme);
    let beat = window.arranged.beat();
    for (x, words) in numbers(window.studio.meters(), width, beat) {
        over = over.child(
            text(words.as_str())
                .absolute(x + 3.0, 2.0)
                .font(theme::small())
                .color(theme.quiet),
        );
    }
    let zoom = |key: &str, name: &str, words: &str, closer| {
        button(key, name, theme)
            .h(24.0)
            .px(5.0)
            .w(22.0)
            .child(text(words).font(theme::small()).color(theme.text))
            .press_on_return()
            .on_press(move |_: &mut Window, tx: &mut rune::Tx| {
                crate::zoom::Timeline::Arrangement.step(closer, tx);
            })
    };
    let corner = row()
        .w(HEADER)
        .h(RULER)
        .px(5.0)
        .gap(3.0)
        .items_center()
        .sticky_left(0.0)
        .fill(theme.ground)
        .child(zoom("wider", "Show more bars", "−", false))
        .child(zoom("closer", "Show fewer bars", "+", true))
        .child(crate::edit_grid::button(window, false, theme).px(5.0))
        .child(crate::arrangement::actions::opener(window, theme));
    row()
        .h(RULER)
        .fill(theme.ground)
        .child(corner)
        .child(col().child(over).child(region))
}

/// Where the song starts from, on a strip as wide as the song. Pressing it moves
/// the start to the grid, by bars on Auto. Press twice to play from there.
fn start(window: &Window, width: f32, theme: &Theme) -> El {
    let beat = window.arranged.beat();
    let start = window.studio.start();
    let x = beats(start) * beat;
    let (left, right) = (x - 5.0, x + 5.0);
    let mark = format!("M{left} 18 H{right} L{x} {NUMBERS} Z");
    let mark = canvas(Shape::new().fill_svg(&mark, theme.text))
        .absolute(0.0, 0.0)
        .size(width, NUMBERS)
        .a11y_hidden();
    el().key("start")
        .role("slider")
        .label("Start")
        .a11y_value(exact_point(start, window.studio.meters()).as_str())
        .focusable(true)
        .focus_ring(1.5, -1.0, theme.text)
        .cursor(Cursor::Pointer)
        .size(width, NUMBERS)
        .child(mark)
        .on_drag(move |window: &mut Window, drag, _| {
            let snap = window.edit_grid.pointer(Snap::Bar, drag.press_mods.alt);
            let at = snap.nearest(window.studio.meters(), drag.x / beat);
            match drag.phase {
                Phase::Down if drag.clicks == 2 => window.act(Command::PlayFrom(at)),
                Phase::Down | Phase::Move => window.act(Command::StartAt(at)),
                Phase::Up => {}
            }
        })
        .on_key(|window: &mut Window, key, _| {
            let by = match key.key {
                Key::Left => -1,
                Key::Right => 1,
                _ => return false,
            };
            let (start, meters) = (window.studio.start(), window.studio.meters());
            let snap = window.edit_grid.snap(Snap::Bar);
            let from = match snap {
                Snap::Bar => snap.before(meters, beats(start)),
                _ => start,
            };
            let at = snap.later(meters, from, by);
            window.act(Command::StartAt(at));
            true
        })
}

/// What repeats, on a strip as wide as the song. It is pulled by its middle or
/// its ends, and pulling anywhere else draws a new one.
fn looped(window: &Window, width: f32, theme: &Theme) -> El {
    let (arranged, beat) = (&window.arranged, window.arranged.beat());
    let still = window.studio.project().region;
    let region = arranged.looped.map_or(still, |looped| looped.now);
    let part = el()
        .absolute(beats(region.at) * beat, 0.0)
        .size(beats(region.length) * beat, LOOP - 2.0)
        .fill(if region.on { theme.text } else { theme.on });
    let meters = window.studio.meters();
    let long = span(region.at, region.length, meters);
    let value = format!("{}, {long}", exact_point(region.at, meters));
    el().key("loop-region")
        .role("slider")
        .label("Loop region")
        .a11y_value(value.as_str())
        .focusable(true)
        .focus_ring(1.5, 0.0, theme.text)
        .cursor(Cursor::ResizeEw)
        .size(width, LOOP)
        .child(part)
        .on_drag(move |window: &mut Window, drag, _| match drag.phase {
            Phase::Down => {
                let before = window.studio.project().region;
                let start = beats(before.at) * beat;
                let end = start + beats(before.length) * beat;
                let by = if (start..start + EDGE).contains(&drag.x) {
                    Grip::Start
                } else if (end - EDGE..end).contains(&drag.x) {
                    Grip::End
                } else if (start..end).contains(&drag.x) {
                    Grip::Middle
                } else {
                    Grip::New(drag.x)
                };
                let now = before;
                window.arranged.looped = Some(Looped { by, before, now });
            }
            Phase::Move => pull(window, drag.dx, drag.press_mods.alt),
            Phase::Up => {
                let looped = window.arranged.looped.take();
                let looped = looped.filter(|looped| looped.now != looped.before);
                if let Some(looped) = looped.filter(|_| !drag.cancelled()) {
                    window.act(Command::Edit(Edit::Loop(looped.now)));
                }
            }
        })
        .on_key(|window: &mut Window, key, _| {
            let steps = match key.key {
                Key::Left => -1,
                Key::Right => 1,
                _ => return false,
            };
            let by = if key.mods.shift {
                Grip::End
            } else {
                Grip::Middle
            };
            let (snap, meters) = (
                window.edit_grid.snap(automatic(window)),
                window.studio.meters(),
            );
            let before = window.studio.project().region;
            let now = pulled(by, before, |at| snap.later(meters, at, steps));
            window.act(Command::Edit(Edit::Loop(now)));
            true
        })
}

/// Pull the loop this many points from where it was.
fn pull(window: &mut Window, points: f32, alt: bool) {
    let (snap, beat) = (
        window.edit_grid.pointer(automatic(window), alt),
        window.arranged.beat(),
    );
    let meters = window.studio.meters();
    let Some(looped) = &mut window.arranged.looped else {
        return;
    };
    looped.now = match looped.by {
        // A press that slips a little is not a loop.
        Grip::New(_) if points.abs() < SLIP => looped.before,
        // It takes in everything that is touched.
        Grip::New(from) => {
            let (first, last) = (from.min(from + points), from.max(from + points));
            let at = snap.before(meters, first / beat).max(Quarters::ZERO);
            let end = snap.later(meters, snap.before(meters, last / beat), 1);
            between(at, end, true)
        }
        by => pulled(by, looped.before, |at| {
            snap.pulled(meters, at, points / beat)
        }),
    };
}
