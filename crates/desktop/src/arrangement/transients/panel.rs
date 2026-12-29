//! A close view in playback order, including any edits to direction and gain.

use super::{Action, KEY, MARK, Preview, STEPS, Window, close};
use crate::{
    shape,
    theme::{self, Theme},
    transport::{self, button},
    waves,
};
use rune::{Align, Cursor, El, Key, Phase, Side, Tx, el, row, text};
use studio::Transient;

const WIDTH: f32 = 398.0;
const HEIGHT: f32 = 78.0;

fn arrow(earlier: bool, fine: bool, p: &Preview, theme: &Theme) -> El {
    let (key, name, disabled) = match (earlier, fine) {
        (true, false) => ("previous", "Previous transient", p.index == 0),
        (false, false) => ("next", "Next transient", p.index + 1 == p.points.len()),
        (true, true) => (
            "back",
            "One frame earlier",
            p.hit().is_none_or(|hit| hit.age == hit.ages[0]),
        ),
        (false, true) => (
            "forward",
            "One frame later",
            p.hit().is_none_or(|hit| hit.age + 1 >= hit.ages[1]),
        ),
    };
    let color = if disabled { theme.quiet } else { theme.text };
    let icon = if earlier {
        shape::earlier(color)
    } else {
        shape::later(color)
    };
    let by = if earlier { -1 } else { 1 };
    button(&format!("attack-{key}"), name, theme)
        .w(24.0)
        .press_on_return()
        .disabled(disabled)
        .help(name)
        .fill(theme.well)
        .child(icon)
        .on_press(move |window: &mut Window| Preview::step(window, by, fine))
}

fn header(p: &Preview, track: &str, theme: &Theme) -> El {
    let heading = format!("Transients  ·  {track}");
    row()
        .w_full()
        .gap(4.0)
        .items_center()
        .child(
            text(heading)
                .font(theme::title())
                .color(theme.text)
                .shrink()
                .truncate(),
        )
        .child(el().grow(1.0))
        .child(arrow(true, false, p, theme))
        .child(
            text(format!("{} of {}", p.index + 1, p.points.len()))
                .font(theme::label())
                .color(theme.text),
        )
        .child(arrow(false, false, p, theme))
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "a few hundred screen points or an index under 65536"
)]
fn waveform(window: &Window, p: &Preview, track: &str, hit: &Transient<'_>, theme: &Theme) -> El {
    let scale = STEPS[p.zoom];
    let limit = 180 * scale;
    let offset = p.adjustment.clamp(-limit, limit);
    let center = hit.age - offset;
    let x = WIDTH / 2.0 + offset as f32 / scale as f32;
    let color = window.paint_of(hit.clip, theme).signal;
    let wave = waves::detail(
        window,
        hit,
        (WIDTH, HEIGHT),
        center,
        scale,
        (theme.well, color),
    );
    let name = format!(
        "{} of {} · {track} · Frame {}",
        p.index + 1,
        p.points.len(),
        hit.frame
    );
    let help = "Arrows choose a transient. Shift and an arrow move one frame. Return trims all selected clips crossing here.";
    let mark = el()
        .absolute(x - 0.75, 0.0)
        .size(1.5, HEIGHT)
        .fill(theme.text)
        .child(el().absolute(-4.0, 0.0).size(9.5, 5.0).fill(theme.text))
        .child(
            el().absolute(-4.0, HEIGHT - 5.0)
                .size(9.5, 5.0)
                .fill(theme.text),
        );
    el().key(MARK)
        .role("slider")
        .label("Transient")
        .description_static(help)
        .a11y_value(name.as_str())
        .focus_ring(1.5, 1.0, theme.text)
        .range_value((p.index + 1) as f64, 1.0, p.points.len() as f64)
        .range_step(1.0)
        .size(WIDTH, HEIGHT)
        .fill(theme.well)
        .clip_rounded(2.0)
        .cursor(Cursor::ResizeEw)
        .child(
            el().absolute(0.0, HEIGHT / 2.0)
                .size(WIDTH, 1.0)
                .fill(theme.line),
        )
        .children(wave)
        .child(mark)
        .on_drag(move |window: &mut Window, drag, tx| {
            if drag.phase == Phase::Down {
                tx.focus(MARK, false);
            }
            Preview::change(window, |p| {
                if drag.phase == Phase::Down {
                    let delta = ((drag.x - WIDTH / 2.0) * scale as f32).round() as i64;
                    p.grabbed = if (drag.x - x).abs() < 5.0 {
                        p.adjustment
                    } else {
                        p.adjustment - offset + delta
                    };
                }
                p.grabbed
                    .saturating_add((drag.dx * scale as f32).round() as i64)
            });
        })
        .on_step(|window: &mut Window, by, tx| Preview::step(window, by, tx.mods().shift))
        .on_step_limit(|window: &mut Window, last, _| {
            Preview::change(window, |p| {
                p.index = if last { p.points.len() - 1 } else { 0 };
                0
            });
        })
        .on_key(|window: &mut Window, key, tx| {
            match key.key {
                Key::Enter => Action::Trim.apply(window, tx),
                Key::Left | Key::Down if key.mods.shift => Preview::step(window, -1, true),
                Key::Right | Key::Up if key.mods.shift => Preview::step(window, 1, true),
                _ => return false,
            }
            true
        })
}

fn controls(p: &Preview, hit: &Transient<'_>, theme: &Theme) -> El {
    let zoom = |closer: bool| {
        let (key, name, words, disabled) = if closer {
            ("near", "Zoom in on transient", "+", p.zoom == 0)
        } else {
            (
                "far",
                "Zoom out from transient",
                "−",
                p.zoom == STEPS.len() - 1,
            )
        };
        button(&format!("attack-{key}"), name, theme)
            .disabled(disabled)
            .press_on_return()
            .w(24.0)
            .help(name)
            .fill(theme.well)
            .child(text(words).font(theme::label()).color(if disabled {
                theme.quiet
            } else {
                theme.text
            }))
            .on_press(move |window: &mut Window| {
                if let Some(p) = &mut window.arranged.transients {
                    p.zoom = if closer {
                        p.zoom.saturating_sub(1)
                    } else {
                        (p.zoom + 1).min(STEPS.len() - 1)
                    };
                }
            })
    };
    let frame = format!("Frame {}", hit.frame);
    let delta = if hit.adjustment == 0 {
        "0 frames".to_owned()
    } else {
        format!("{:+} frames", hit.adjustment)
    };
    row()
        .gap(4.0)
        .w_full()
        .items_center()
        .child(zoom(false))
        .child(zoom(true))
        .child(el().grow(1.0))
        .child(text(frame).font(theme::label()).color(theme.text))
        .child(el().grow(1.0))
        .child(arrow(true, true, p, theme))
        .child(
            button("reset-attack", "Reset transient", theme)
                .disabled(hit.adjustment == 0)
                .press_on_return()
                .child(text(delta).font(theme::small()).color(theme.text))
                .on_press(|window: &mut Window| Preview::change(window, |_| 0)),
        )
        .child(arrow(false, true, p, theme))
}

fn actions(p: &Preview, theme: &Theme) -> El {
    let can_cut = p.across > 0;
    let command = |key, name, words: &str, what: Action, active| {
        let fill = if matches!(what, Action::Trim) {
            theme.on
        } else {
            theme.control
        };
        let color = if active { theme.text } else { theme.quiet };
        button(key, name, theme)
            .press_on_return()
            .disabled(!active)
            .fill(fill)
            .child(text(words).font(theme::label()).color(color))
            .on_press(move |window: &mut Window, tx: &mut Tx| what.apply(window, tx))
    };
    row()
        .w_full()
        .gap(3.0)
        .items_center()
        .child(
            button("cancel-attack", "Cancel", theme)
                .press_on_return()
                .child(text("Cancel").font(theme::label()).color(theme.text))
                .on_press(close),
        )
        .child(el().grow(1.0))
        .child(command(
            "mark-attack",
            "Set start here",
            "Set start",
            Action::Start,
            true,
        ))
        .child(command(
            "split-attack",
            "Split at transient",
            "Split",
            Action::Split,
            can_cut,
        ))
        .child(command(
            "trim-attack",
            "Trim to transient",
            "Trim to transient",
            Action::Trim,
            can_cut,
        ))
}

fn position(hit: &Transient<'_>, status: &str, theme: &Theme) -> El {
    let lead = i64::from(studio::SOUND_FADE);
    let name = format!("{lead}-frame lead-in");
    let available = hit.age - hit.ages[0] - hit.adjustment;
    let disabled = available < lead || hit.adjustment == -lead;
    let help = "Put the cut one safety fade before the detected attack.";
    row()
        .w_full()
        .gap(4.0)
        .items_center()
        .child(
            text(status)
                .key("attack-position")
                .role("status")
                .font(theme::small())
                .color(theme.quiet)
                .truncate()
                .shrink(),
        )
        .child(el().grow(1.0))
        .child(
            button("attack-lead", &name, theme)
                .help(help)
                .description_static(help)
                .disabled(disabled)
                .press_on_return()
                .child(text(name).font(theme::small()).color(if disabled {
                    theme.quiet
                } else {
                    theme.text
                }))
                .on_press(move |window: &mut Window| Preview::change(window, |_| -lead)),
        )
}

pub(crate) fn view(window: &Window, theme: &Theme) -> Option<El> {
    let p = window.arranged.transients.as_ref()?;
    let hit = p.hit()?;
    let track = &window.studio.project().tracks.get(hit.track)?.name;
    let place = studio::exact_point(hit.at, window.studio.meters());
    let count = match p.across {
        0 => "At an edge".to_owned(),
        1 => "1 clip".to_owned(),
        n => format!("{n} clips"),
    };
    let status = format!("{place}  ·  {count}");
    Some(
        transport::list("attack-preview", KEY, (Side::Bottom, Align::Start), theme)
            .role("dialog")
            .label("Transients")
            .w(WIDTH + 22.0)
            .gap(6.0)
            .modal_tx(true, close)
            .child(header(p, track, theme))
            .child(waveform(window, p, track, &hit, theme))
            .child(controls(p, &hit, theme))
            .child(position(&hit, &status, theme))
            .child(actions(p, theme)),
    )
}
