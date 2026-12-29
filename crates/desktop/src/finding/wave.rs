//! One slider chooses where to audition. The other mark is live and
//! cannot move the start or resize the selection.

use rune::{Cursor, El, Key, KeyEvent, Phase, Pixels, Tx, el};
use studio::{Audition, Command, SoundChoice, Studio};

use super::{WAVE, Window, audition};
use crate::{theme::Theme, waves};

pub(super) const WIDTH: f32 = 268.0;

pub(super) fn picture(info: &Audition) -> Pixels {
    let width = info.peaks.len();
    let mut rgba = vec![waves::CLEAR; width * 128];
    for (column, &ends) in info.peaks.iter().enumerate() {
        waves::stand(&mut rgba, (width, 128), column, ends, 1.0);
    }
    Pixels::from_rgba(
        u32::try_from(width).unwrap_or_default(),
        128,
        rgba.into_flattened(),
    )
}

#[expect(
    clippy::cast_precision_loss,
    reason = "a position in a 268 point picture"
)]
pub(super) fn cursor(studio: &Studio, selected: Option<SoundChoice>) -> f32 {
    if let Some((file, Some(at))) = studio.auditioning()
        && selected == Some(file)
        && let Some(info) = studio.auditioned()
    {
        WIDTH * (info.start + at) as f32 / info.whole as f32
    } else {
        -3.0
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "the length of a WAV file in milliseconds fits in a double"
)]
pub(super) fn seconds(info: &Audition, thousandths: u16) -> String {
    let seconds = info.frames as f64 / f64::from(info.rate) * f64::from(thousandths) * 0.001;
    if seconds >= 60.0 {
        studio::clock(seconds)
    } else {
        format!("{seconds:.3} s")
    }
}

#[expect(
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation,
    reason = "the slider has exactly a thousand positions, checked before conversion"
)]
fn set(window: &mut Window, value: f64) {
    if value.is_finite() {
        let from = value.round().clamp(0.0, 999.0) as u16;
        if from != window.browser.from {
            window.browser.from = from;
            window.act(Command::StopAudition);
        }
    }
}

fn press(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    let at = f64::from(window.browser.from);
    let step = if key.mods.shift { 1.0 } else { 10.0 };
    match key.key {
        Key::Left => set(window, at - step),
        Key::Right => set(window, at + step),
        Key::Home => set(window, 0.0),
        Key::End => set(window, 999.0),
        Key::Enter => {
            if !tx.key_repeat() {
                audition(window);
            }
        }
        _ => return false,
    }
    true
}

pub(super) fn view(window: &Window, info: &Audition, height: f32, theme: &Theme) -> El {
    let b = &window.browser;
    let x = f32::from(b.from) * (WIDTH - 1.0) / 1000.0;
    let cursor = el()
        .absolute(0.0, 0.0)
        .size(1.5, height)
        .fill(theme.progress)
        .live_offset(&b.head)
        .a11y_hidden();
    let line = el()
        .absolute(x, 0.0)
        .size(1.0, height)
        .fill(theme.text)
        .a11y_hidden();
    let cap = el()
        .absolute((x - 3.0).clamp(0.0, WIDTH - 7.0), 0.0)
        .size(7.0, 4.0)
        .fill(theme.text)
        .a11y_hidden();
    let help = "Left and Right move by one percent. Hold Shift for a tenth. Return auditions.";
    let wave = b.pixels.as_ref().map(|(_, pixels)| {
        el().absolute(0.0, 0.0)
            .size(WIDTH, height)
            .pixels(pixels)
            .pixels_tint(theme.quiet)
            .a11y_hidden()
    });
    el().key(WAVE)
        .role("slider")
        .label("Audition start")
        .description_static(help)
        .help(help)
        .a11y_value(seconds(info, b.from).as_str())
        .range_value(f64::from(b.from), 0.0, 999.0)
        .range_step(10.0)
        .focus_ring(1.5, 1.0, theme.text)
        .size(WIDTH, height)
        .fill(theme.well)
        .clip_rounded(2.0)
        .cursor(Cursor::ResizeEw)
        .children(wave)
        .child(line)
        .child(cap)
        .child(cursor)
        .on_drag(|window: &mut Window, drag, tx| {
            if drag.phase == Phase::Down {
                tx.focus(WAVE, false);
            }
            set(window, f64::from(drag.x / WIDTH) * 1000.0);
        })
        .on_step(|window: &mut Window, by, _| {
            set(
                window,
                f64::from(window.browser.from) + f64::from(by) * 10.0,
            );
        })
        .on_step_limit(|window: &mut Window, end, _| {
            set(window, if end { 999.0 } else { 0.0 });
        })
        .on_set_value(|window: &mut Window, value, _| set(window, value))
        .on_key(press)
}
