//! The slider and spoken value use percent. A typed ratio survives
//! unchanged even when its decimal expansion would never end.

use model::Speed;
use rune::{El, Key, KeyEvent, Phase, Tx, row};

use super::{
    Preview, Theme, Window, apply,
    slider::{Slider, TRACK, preset},
};

const KEY: &str = "sound-speed";

/// Skip the common case without making a string. A tail kept for a
/// crossfade may be the only part of a clip at a different speed.
pub(crate) fn speed_label(clip: &project::Clip) -> Option<String> {
    let mut speeds = clip
        .sounds
        .iter()
        .flat_map(project::Cut::readings)
        .map(|reading| reading.map.is_none().then_some(reading.speed));
    let first = speeds.next()?;
    if speeds.any(|s| s != first) {
        return Some("Mixed".to_owned());
    }
    let Some(first) = first else {
        return Some("Follows beat".to_owned());
    };
    (first != Speed::NORMAL).then(|| label(first))
}

fn digits(s: &str) -> Option<u32> {
    s.bytes()
        .all(|c| c.is_ascii_digit())
        .then(|| s.parse().ok())?
}

pub(crate) fn parse(input: &str) -> Option<Speed> {
    if let Some((n, d)) = input.split_once('/') {
        return Speed::new(digits(n)?, digits(d)?);
    }
    let s = input.strip_suffix('%').unwrap_or(input);
    let (whole, fraction) = s.split_once('.').unwrap_or((s, ""));
    if fraction.len() > 3 {
        return None;
    }
    let amount = digits(whole)?
        .checked_mul(1000)?
        .checked_add(digits(&format!("{fraction:0<3}"))?)?;
    Speed::new(amount, 100_000)
}

pub(crate) fn label(speed: Speed) -> String {
    let (n, d) = speed.ratio();
    let scaled = u64::from(n) * 100_000;
    let divisor = u64::from(d);
    if !scaled.is_multiple_of(divisor) {
        return format!("{n}/{d}");
    }
    let v = scaled / divisor;
    let s = format!("{}.{:03}", v / 1000, v % 1000);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s}%")
}

/// Step a ratio before rounding. Only a result that needs more than
/// 32 bits in lowest terms falls back to the nearest 0.001 percent.
pub(crate) fn step(speed: Speed, by: i32, fine: bool) -> Speed {
    let (numerator, denominator) = speed.ratio();
    let scale = if fine { 10_000 } else { 100 };
    let d = i128::from(denominator) * scale;
    let n = (i128::from(numerator) * scale + i128::from(by) * i128::from(denominator))
        .clamp(d / 2, d * 2);
    if let Some(value) = timing::Quarters::from_ratio(n, d) {
        let (a, b) = value.ratio();
        if let (Ok(a), Ok(b)) = (u32::try_from(a), u32::try_from(b))
            && let Some(next) = Speed::new(a, b)
        {
            return next;
        }
    }
    let rounded = (n * 100_000 + d / 2) / d;
    u32::try_from(rounded)
        .ok()
        .and_then(|p| Speed::new(p, 100_000))
        .unwrap_or(speed)
}

fn set(window: &mut Window, change: impl FnOnce(Speed) -> Speed) {
    let Some(p) = &mut window.sound_edits else {
        return;
    };
    p.update(|p| {
        p.settings.speed = Some(change(p.values.speed.unwrap_or_default()));
        p.invalid_speed = None;
    });
    p.request(&mut window.studio);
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
    if let Some(t) = input {
        // Even a pair of full u32s fits. Keep the first extra character
        // so a paste cannot turn into a valid but different ratio.
        s.extend(t.chars().take(22_usize.saturating_sub(s.len())));
    } else {
        s.pop();
    }
    p.update(|p| {
        if s.is_empty() {
            p.invalid_speed = None;
            p.settings.speed = None;
        } else if let Some(speed) = (s.len() <= 21).then(|| parse(&s)).flatten() {
            p.invalid_speed = None;
            p.settings.speed = Some(speed);
        } else {
            p.invalid_speed = Some(s.clone());
        }
    });
    if !s.is_empty() {
        p.typing = Some((KEY, s));
    }
    if p.invalid_speed.is_none() {
        p.request(&mut window.studio);
    }
}

fn key_press(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    match &key.key {
        Key::Text(s)
            if !key.mods.cmd
                && !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_digit() || b"./%+-".contains(&c)) =>
        {
            type_value(window, Some(s));
        }
        Key::Backspace => type_value(window, None),
        Key::Left | Key::Down if key.mods.shift => set(window, |s| step(s, -1, true)),
        Key::Right | Key::Up if key.mods.shift => set(window, |s| step(s, 1, true)),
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

/// A drag may start at a recurring fraction, an unfinished entry or
/// an untouched group. None of those fits in the pointer's f32 slot.
pub(super) struct Pull {
    start: Speed,
    before: Option<Speed>,
    invalid: Option<String>,
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "pointer travel selects a bounded number of steps. The start stays exact"
)]
fn pull(window: &mut Window, drag: &mut rune::Drag, tx: &mut Tx) {
    let Some(p) = &mut window.sound_edits else {
        return;
    };
    if drag.phase == Phase::Down {
        tx.focus(KEY, false);
        p.pull = Some(Pull {
            start: p.values.speed.unwrap_or_default(),
            before: p.settings.speed,
            invalid: p.invalid_speed.clone(),
        });
        drag.data = 0.0;
        return;
    }
    let Some(saved) = &p.pull else { return };
    let start = saved.start;
    if drag.phase == Phase::Move {
        drag.data = 1.0;
    } else if let Some(saved) = p.pull.take()
        && drag.cancelled()
    {
        if drag.data > 0.0 {
            p.update(|p| {
                p.settings.speed = saved.before;
                p.invalid_speed = saved.invalid;
            });
            p.request(&mut window.studio);
        }
        return;
    }
    if drag.data > 0.0 {
        let fine = drag.press_mods.shift;
        let range = if fine { 1_500.0 } else { 150.0 };
        let by = (drag.dx * range / TRACK).round() as i32;
        set(window, |_| step(start, by, fine));
    } else if drag.clicks == 2 {
        set(window, |_| Speed::NORMAL);
    } else {
        let percent = (50.0 + 150.0 * (drag.x / TRACK).clamp(0.0, 1.0)).round() as u32;
        if let Some(speed) = Speed::new(percent, 100) {
            set(window, |_| speed);
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "a mark on a small slider. The typed value stays exact"
)]
fn slider(p: &Preview, theme: &Theme) -> El {
    let value = if let Some(raw) = &p.invalid_speed {
        format!("Invalid {raw}")
    } else {
        p.values.speed.map_or_else(|| "Mixed".to_owned(), label)
    };
    let (n, d) = p.values.speed.unwrap_or_default().ratio();
    let percent = 100.0 * f64::from(n) / f64::from(d);
    let position = ((percent - 50.0) / 150.0) as f32;
    let help = "Speed and pitch change together. Type a percent or a ratio like 3/2. Arrows step by 1%, Shift by 0.01%.";
    Slider {
        key: KEY,
        label: "Speed",
        unit: " %",
        help,
        neutral: 1.0 / 3.0,
    }
    .view(p, theme, position, value)
    .range_value(percent, 50.0, 200.0)
    .on_drag(pull)
    .on_step(|window: &mut Window, by, tx| set(window, |s| step(s, by, tx.mods().shift)))
    .on_step_limit(|window: &mut Window, last, _| {
        set(window, |s| step(s, if last { 150 } else { -150 }, false));
    })
    .on_key(key_press)
}

pub(super) fn control(p: &Preview, theme: &Theme) -> El {
    if p.piece().follow.is_some()
        || p.all
            && p.sources
                .pieces()
                .iter()
                .any(|piece| piece.follow.is_some())
    {
        let label = if p.all
            && p.sources
                .pieces()
                .iter()
                .any(|piece| piece.follow.is_none())
        {
            "Mixed speeds · Some cuts follow the beat"
        } else {
            "Follows beat · Pitch follows speed"
        };
        return row()
            .w_full()
            .h(28.0)
            .items_center()
            .px(8.0)
            .fill(theme.well)
            .child(
                rune::text(label)
                    .key("sound-follows")
                    .role("status")
                    .font(crate::theme::label())
                    .color(theme.text),
            );
    }
    let mut line = row()
        .gap(4.0)
        .w_full()
        .items_center()
        .child(slider(p, theme));
    for (key, name, words, n, d) in [
        ("speed-half", "Half speed", "½×", 1, 2),
        ("speed-normal", "Original speed", "1×", 1, 1),
        ("speed-double", "Double speed", "2×", 2, 1),
    ] {
        let Some(speed) = Speed::new(n, d) else {
            continue;
        };
        let on = p.invalid_speed.is_none() && p.values.speed == Some(speed);
        line = line.child(
            preset(key, name, words, on, theme)
                .on_press(move |window: &mut Window| set(window, |_| speed)),
        );
    }
    line
}

#[cfg(test)]
mod tests {
    use super::{label, parse};
    use model::Speed;

    #[test]
    fn steps_keep_a_third_exact_and_stop_at_the_two_ends() {
        let s = Speed::new(2, 3).unwrap();
        assert_eq!(super::step(s, 1, false), Speed::new(203, 300).unwrap());
        assert_eq!(super::step(s, 1, true), Speed::new(20003, 30000).unwrap());
        assert_eq!(super::step(s, i32::MAX, true), Speed::new(2, 1).unwrap());
        assert_eq!(super::step(s, i32::MIN, false), Speed::new(1, 2).unwrap());
    }

    #[test]
    fn a_displayed_speed_can_be_typed_back_exactly() {
        for (p, q, value) in [
            (1, 2, "50%"),
            (2, 1, "200%"),
            (7, 8, "87.5%"),
            (99_999, 100_000, "99.999%"),
            (2, 3, "2/3"),
            (u32::MAX, u32::MAX - 1, "4294967295/4294967294"),
        ] {
            let speed = Speed::new(p, q).unwrap();
            assert_eq!(label(speed), value);
            assert_eq!(parse(value), Some(speed));
        }
        assert_eq!(parse("87.500"), Speed::new(7, 8));
        assert_eq!(parse("6/4"), Speed::new(3, 2));
    }

    #[test]
    fn keep_incomplete_or_excess_precision_out_of_the_song() {
        for value in [
            "",
            "0",
            "1/0",
            "3/",
            "3/2%",
            "50.0001%",
            "49.999",
            "200.001",
            "200/99",
            "1/2/1",
            "+101",
            "200..",
            "4294967296/4294967295",
            "499999999999999",
        ] {
            assert_eq!(parse(value), None, "{value}");
        }
    }
}
