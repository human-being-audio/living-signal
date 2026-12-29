//! Keep a signed tenth of a decibel all the way to the file.

use super::{
    Preview, Theme, Window, apply,
    slider::{Slider, TRACK, preset},
};
use model::ClipGain;
use rune::{El, Key, KeyEvent, Phase, Tx, row};

const KEY: &str = "sound-gain";

pub(crate) fn label(value: ClipGain) -> String {
    studio::decibels(value.decibels())
}

pub(crate) fn gain_label(clip: &project::Clip) -> Option<String> {
    let mut levels = clip
        .sounds
        .iter()
        .flat_map(|cut| cut.readings().map(|reading| reading.gain));
    let first = levels.next()?;
    if levels.any(|v| v != first) {
        return Some("Mixed".into());
    }
    (first != ClipGain::UNITY).then(|| label(first))
}

pub(crate) fn parse(input: &str) -> Option<ClipGain> {
    let (negative, rest) = if let Some(rest) = input.strip_prefix(['-', '−']) {
        (true, rest)
    } else {
        (false, input.strip_prefix('+').unwrap_or(input))
    };
    let (whole, tenth) = match rest.split_once('.') {
        Some((whole, d)) if d.len() == 1 && d.as_bytes()[0].is_ascii_digit() => {
            (whole, i16::from(d.as_bytes()[0] - b'0'))
        }
        Some(_) => return None,
        None if rest.is_empty() => return None,
        None => (rest, 0),
    };
    if whole.len() > 2 || !whole.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let units = if whole.is_empty() {
        0
    } else {
        whole.parse::<i16>().ok()?
    };
    let amount = units * 10 + tenth;
    ClipGain::from_tenths(if negative { -amount } else { amount })
}

pub(crate) fn step(start: ClipGain, by: i32, fine: bool) -> ClipGain {
    let by = if fine { by } else { by.saturating_mul(10) };
    let target = i32::from(start.tenths()).saturating_add(by);
    if target < i32::from(ClipGain::SILENT.tenths()) {
        ClipGain::SILENT
    } else {
        i16::try_from(target)
            .ok()
            .and_then(ClipGain::from_tenths)
            .unwrap_or(ClipGain::LOUDEST)
    }
}

fn set(window: &mut Window, change: impl FnOnce(ClipGain) -> ClipGain) {
    if let Some(p) = &mut window.sound_edits {
        p.update(|p| {
            p.settings.gain = Some(change(p.values.gain.unwrap_or_default()));
            p.invalid_gain = None;
        });
    }
}

fn type_value(window: &mut Window, input: Option<&str>) {
    let Some(p) = &mut window.sound_edits else {
        return;
    };
    let mut s = p
        .typing
        .take()
        .filter(|(key, _)| *key == KEY)
        .map_or_else(String::new, |(_, s)| s);
    if let Some(text) = input {
        // Retain one excess character. A paste cannot be silently rounded.
        s.extend(text.chars().take(6_usize.saturating_sub(s.chars().count())));
    } else {
        s.pop();
    }
    p.update(|p| {
        if s.is_empty() {
            p.settings.gain = None;
            p.invalid_gain = None;
        } else if let Some(gain) = parse(&s) {
            p.settings.gain = Some(gain);
            p.invalid_gain = None;
        } else {
            p.invalid_gain = Some(s.clone());
        }
    });
    if !s.is_empty() {
        p.typing = Some((KEY, s));
    }
}

fn key_press(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    match &key.key {
        Key::Text(s)
            if !key.mods.cmd
                && !s.is_empty()
                && s.chars().all(|c| c.is_ascii_digit() || ".+-−".contains(c)) =>
        {
            type_value(window, Some(s));
        }
        Key::Backspace => type_value(window, None),
        Key::Left | Key::Down if key.mods.shift => set(window, |v| step(v, -1, true)),
        Key::Right | Key::Up if key.mods.shift => set(window, |v| step(v, 1, true)),
        Key::Enter => apply(window, tx),
        Key::Tab => {
            if let Some(p) = &mut window.sound_edits {
                p.typing = None;
            }
            return false;
        }
        _ => return false,
    }
    true
}

/// A cancelled pull must restore a mixed group or a half-typed number.
pub(super) struct Pull {
    start: ClipGain,
    before: Option<ClipGain>,
    invalid: Option<String>,
    typing: Option<(&'static str, String)>,
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a pointer selects whole tenths on a finite slider"
)]
fn pull(window: &mut Window, drag: &mut rune::Drag, tx: &mut Tx) {
    let Some(p) = &mut window.sound_edits else {
        return;
    };
    if drag.phase == Phase::Down {
        tx.focus(KEY, false);
        p.gain_pull = Some(Pull {
            start: p.values.gain.unwrap_or_default(),
            before: p.settings.gain,
            invalid: p.invalid_gain.clone(),
            typing: p.typing.clone(),
        });
        drag.data = 0.0;
        return;
    }
    let Some(saved) = &p.gain_pull else { return };
    let start = saved.start;
    if drag.phase == Phase::Move {
        drag.data = 1.0;
    } else if let Some(saved) = p.gain_pull.take()
        && drag.cancelled()
    {
        p.update(|p| {
            p.settings.gain = saved.before;
            p.invalid_gain = saved.invalid;
            p.typing = saved.typing;
        });
        return;
    }
    if drag.data > 0.0 {
        let range = if drag.press_mods.shift { 66.0 } else { 660.0 };
        let by = (drag.dx * range / TRACK).round() as i32;
        set(window, |_| step(start, by, true));
    } else if drag.clicks == 2 {
        set(window, |_| ClipGain::UNITY);
    } else {
        let by = ((drag.x / TRACK).clamp(0.0, 1.0) * 660.0).round() as i32;
        set(window, |_| step(ClipGain::SILENT, by, true));
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "absolute accessibility input is checked before rounding to tenths"
)]
fn absolute(window: &mut Window, db: f64, _: &mut Tx) {
    if (-60.0..=6.0).contains(&db) {
        set(window, |_| {
            step(ClipGain::UNITY, (db * 10.0).round() as i32, true)
        });
    }
}

pub(super) fn control(p: &Preview, theme: &Theme) -> El {
    let actual = p.values.gain.filter(|_| p.invalid_gain.is_none());
    let spoken = match &p.invalid_gain {
        Some(raw) => format!("Invalid {raw}"),
        None => actual.map_or_else(|| "Mixed".to_owned(), label),
    };
    let position = (actual.unwrap_or_default().decibels() + 60.0) / 66.0;
    let number = actual.map_or(f64::NAN, |g| f64::from(g.tenths()) / 10.0);
    let slider = Slider {
        key: KEY, label: "Gain", unit: " dB", neutral: 60.0 / 66.0,
        help: "Before track effects. Type −60 to +6 dB. Arrows move by 1 dB, Shift by 0.1. Double-click to reset.",
    }
    .view(p, theme, position, spoken)
    .range_value(number, -60.0, 6.0)
    .on_drag(pull)
    .on_key(key_press)
    .on_set_value(absolute)
    .on_step(|window: &mut Window, by, tx| set(window, |g| step(g, by, tx.mods().shift)))
    .on_step_limit(|window: &mut Window, last, _| set(window, |_| if last { ClipGain::LOUDEST } else { ClipGain::SILENT }));
    let mut line = row().gap(4.0).w_full().items_center().child(slider);
    for (key, name, words, value) in [
        ("gain-silent", "Silence this sound", "Mute", -600),
        ("gain-down", "Set gain to minus 6 dB", "−6 dB", -60),
        ("gain-reset", "Reset gain", "0 dB", 0),
    ] {
        let Some(gain) = ClipGain::from_tenths(value) else {
            continue;
        };
        line = line.child(
            preset(key, name, words, actual == Some(gain), theme)
                .on_press(move |w: &mut Window| set(w, |_| gain)),
        );
    }
    line
}

#[cfg(test)]
mod tests {
    use super::{label, parse, step};
    use model::ClipGain;

    #[test]
    fn every_tenth_can_be_typed_or_reached_from_unity() {
        for tenths in -600_i16..=60 {
            let sign = match tenths {
                ..=-1 => "−",
                0 => "",
                1.. => "+",
            };
            let n = tenths.unsigned_abs();
            let input = format!("{sign}{}.{}", n / 10, n % 10);
            let spoken = if tenths == -600 {
                "−∞ dB".to_owned()
            } else {
                format!("{input} dB")
            };
            let gain = parse(&input).unwrap();
            assert_eq!(gain.tenths(), tenths);
            assert_eq!(label(gain), spoken);
            assert_eq!(
                step(ClipGain::UNITY, i32::from(tenths), true).tenths(),
                tenths
            );
        }
        assert_eq!(step(ClipGain::UNITY, i32::MIN, false).tenths(), -600);
        assert_eq!(step(ClipGain::UNITY, i32::MAX, true).tenths(), 60);
    }

    #[test]
    fn do_not_round_a_mistyped_level() {
        for input in [
            "", ".", "-", "−+", "−60.1", "6.01", "6.1", "1.", "1.25", "006", "++1", "−∞",
        ] {
            assert_eq!(parse(input), None, "{input}");
        }
    }
}
