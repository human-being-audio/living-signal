//! How every quantity is written, so that it reads the same everywhere.

use project::{LostSound, Mix, Trigger};
use timing::{BarPlace, Latency, Meter, MeterMap, Quarters};
use touch::{Tuning, Velocity};

/// Where in the song a beat is: bar, beat and sixteenth, like `17.3.2`. The beats are
/// those of the time signature, so there are seven in a bar of 7/8.
#[must_use]
pub fn place(at: Quarters, meters: &MeterMap) -> String {
    let [bar, beat, sixteenth] = parts(at, meters);
    format!("{bar}.{beat}.{sixteenth}")
}

/// The same, without what follows from it being on a bar or on a beat.
#[must_use]
pub fn point(at: Quarters, meters: &MeterMap) -> String {
    match parts(at, meters) {
        [bar, 1, 1] => bar.to_string(),
        [bar, beat, 1] => format!("{bar}.{beat}"),
        [bar, beat, sixteenth] => format!("{bar}.{beat}.{sixteenth}"),
    }
}

/// Where an editable item starts. Positions between sixteenths get their
/// exact fraction of the beat. The running clock can stay short.
#[must_use]
pub fn exact_point(at: Quarters, meters: &MeterMap) -> String {
    if let Ok(BarPlace { bar, beat, past }) = meters.place_at(at)
        && at >= Quarters::ZERO
        && 4 % past.ratio().1 != 0
    {
        let offset = length(past, meters.meter_in(bar));
        return format!("{}.{} + {offset}", bar + 1, beat + 1);
    }
    point(at, meters)
}

fn parts(at: Quarters, meters: &MeterMap) -> [i64; 3] {
    let sixteenth = Quarters::new(1, 4).unwrap_or_default();
    let place = meters.place_at(at.max(Quarters::ZERO));
    place.map_or([1; 3], |BarPlace { bar, beat, past }| {
        let sixteenths = past.whole_steps(sixteenth).unwrap_or(0);
        [bar + 1, i64::from(beat) + 1, sixteenths + 1]
    })
}

/// Milliseconds, with a decimal only while it matters.
#[must_use]
pub fn latency(latency: Latency, sample_rate: u32) -> String {
    milliseconds(u64::from(latency.get()), sample_rate)
}

fn milliseconds(frames: u64, sample_rate: u32) -> String {
    let rate = u64::from(sample_rate.max(1));
    let tenths = (frames * 10_000 + rate / 2) / rate;
    if tenths < 100 {
        format!("{}.{} ms", tenths / 10, tenths % 10)
    } else {
        format!("{} ms", (frames * 1_000 + rate / 2) / rate)
    }
}

/// How long some sound is: in milliseconds, or in seconds once it takes one, with a decimal
/// only while it matters.
pub(crate) fn duration(frames: u64, sample_rate: u32) -> String {
    let rate = u64::from(sample_rate.max(1));
    let rounded = |parts: u64| (frames.saturating_mul(parts).saturating_add(rate / 2)) / rate;
    match rounded(10) {
        _ if rounded(1_000) < 1_000 => milliseconds(frames, sample_rate),
        tenths @ ..100 => format!("{}.{} s", tenths / 10, tenths % 10),
        _ => format!("{} s", rounded(1)),
    }
}

/// How much of a recording is silent because it never arrived. More can be missing than
/// anybody knows.
#[must_use]
pub fn lost(frames: u64, sample_rate: u32, is_all: bool) -> String {
    let more = if is_all { "" } else { " or more" };
    format!("{}{more} lost", duration(frames, sample_rate))
}

/// The same for a take, and where in the song that is.
#[must_use]
pub fn lost_at(sound: &LostSound, meters: &MeterMap) -> String {
    let long = lost(sound.microseconds, 1_000_000, sound.is_all);
    let at = point(sound.at, meters);
    match sound.places {
        0 => format!("{long} after {at}"),
        1 => format!("{long} at {at}"),
        places => format!("{long} in {places} places, the first at {at}"),
    }
}

/// Quarter notes per minute, to a hundredth.
#[must_use]
pub fn tempo(speed: Quarters) -> String {
    let (top, bottom) = speed.ratio();
    let hundredths = top
        .checked_mul(100)
        .and_then(|top| top.checked_add(bottom / 2));
    let hundredths = hundredths.map_or(0, |top| top.div_euclid(bottom));
    let (whole, part) = (hundredths / 100, hundredths % 100);
    let written = format!("{whole}.{part:02}");
    let written = written.trim_end_matches('0').trim_end_matches('.');
    format!("{written} BPM")
}

/// A number that nobody has a better name for, with as much of it as can be read.
#[must_use]
pub fn plain(value: f64) -> String {
    let size = value.abs();
    let written = if size >= 1_000.0 {
        format!("{value:.0}")
    } else if size >= 10.0 {
        format!("{value:.1}")
    } else {
        format!("{value:.3}")
    };
    match written.trim_end_matches('0').trim_end_matches('.') {
        _ if !written.contains('.') => written,
        "" | "-" | "-0" => "0".into(),
        short => short.to_owned(),
    }
}

/// How long something has been going on.
#[must_use]
pub fn clock(seconds: f64) -> String {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "it is what somebody has waited for"
    )]
    let seconds = seconds.max(0.0) as u64;
    let (minutes, second) = (seconds / 60, seconds % 60);
    match minutes / 60 {
        0 => format!("{minutes}:{second:02}"),
        hours => format!("{hours}:{:02}:{second:02}", minutes % 60),
    }
}

/// How loud something is. The quietest there is reads as silence.
#[must_use]
pub fn decibels(volume: f32) -> String {
    if volume <= Mix::QUIETEST {
        return "−∞ dB".into();
    }
    // So that nothing reads as minus nothing.
    let tenths = (volume * 10.0).round() / 10.0;
    let sign = if tenths < 0.0 {
        "−"
    } else if tenths > 0.0 {
        "+"
    } else {
        ""
    };
    format!("{sign}{:.1} dB", tenths.abs())
}

/// Which side something is on, and how far in percent.
#[must_use]
pub fn pan(pan: f32) -> String {
    let percent = (pan * 100.0).round();
    if percent < 0.0 {
        format!("{} L", -percent)
    } else if percent > 0.0 {
        format!("{percent} R")
    } else {
        "C".into()
    }
}

/// How hard a note is played, with a decimal only if it is not a whole percent.
#[must_use]
pub fn velocity(velocity: Velocity) -> String {
    let tenths = (velocity.share() * 1_000.0).round();
    format!("{}%", tenths / 10.0)
}

/// Signed cents. Give small deviations from zero and the open upper
/// limit enough places to distinguish them from the limit itself.
#[must_use]
pub fn tuning(pitch: Tuning) -> String {
    if pitch == Tuning::NONE {
        return "0 ct".into();
    }
    let cents = pitch.cents();
    let short = (cents * 100.0).round() / 100.0;
    let shown = if short == 0.0 || short.abs() >= 6400.0 {
        (cents * 1_000_000.0).round() / 1_000_000.0
    } else {
        short
    };
    format!("{shown:+} ct")
}

/// The name of a key. Middle C is `C3`.
#[must_use]
pub fn key_name(key: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let octave = i16::from(key / 12) - 2;
    format!("{}{octave}", NAMES[usize::from(key % 12)])
}

/// How long something is that has no place: in bars if it is whole bars, or in beats.
#[must_use]
pub fn length(length: Quarters, meter: Meter) -> String {
    let bars = length.whole_steps(meter.bar()).unwrap_or(0);
    if bars > 0 && meter.bar().times(bars) == Ok(length) {
        return bars_of(bars);
    }
    // A quarter note is `unit / 4` of these beats.
    let (top, bottom) = length.ratio();
    let beats = Quarters::from_ratio(top * i128::from(meter.unit()), bottom * 4);
    match beats.unwrap_or_default().ratio() {
        (1, 1) => "1 beat".into(),
        (beats, 1) => format!("{beats} beats"),
        (top, bottom) if top < bottom => format!("{top}/{bottom} beat"),
        (top, bottom) => format!("{top}/{bottom} beats"),
    }
}

/// How long something is from some place on, in the bars that it covers.
#[must_use]
pub fn span(from: Quarters, long: Quarters, meters: &MeterMap) -> String {
    let line = |at: Quarters| {
        let bar = meters.bar_at(at).ok()?;
        (meters.bar_start(bar) == Ok(at)).then_some(bar)
    };
    let end = from.plus(long).ok().and_then(line);
    match line(from).zip(end) {
        Some((first, end)) if end > first => bars_of(end - first),
        _ => length(long, meters.meter_at(from).unwrap_or_default()),
    }
}

fn bars_of(bars: i64) -> String {
    match bars {
        1 => "1 bar".into(),
        bars => format!("{bars} bars"),
    }
}

/// A time signature, like `7/8`.
#[must_use]
pub fn signature(meter: Meter) -> String {
    format!("{}/{}", meter.beats(), meter.unit())
}

/// A time signature as it is typed. `None` if there is none like it.
#[must_use]
pub fn read_signature(text: &str) -> Option<Meter> {
    let (beats, unit) = text.trim().split_once('/')?;
    Meter::new(beats.trim().parse().ok()?, unit.trim().parse().ok()?)
}

/// A pad, key or knob, like `C3` or `CC 20`. The channel is written unless it is
/// the first.
#[must_use]
pub fn trigger(trigger: Trigger) -> String {
    let (name, channel) = match trigger {
        Trigger::Note { channel, key } => (key_name(key), channel),
        Trigger::Control { channel, number } => (format!("CC {number}"), channel),
    };
    match channel {
        0 => name,
        channel => format!("{name} ch {}", u16::from(channel) + 1),
    }
}

/// The same number and unit at the device and on its lane.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a fader in its displayed range or a whole key from 0 to 127"
)]
pub fn parameter_text(knob: project::Parameter, value: f64) -> String {
    if knob == project::parameter::ONE_SHOT {
        return if value >= 0.5 { "One shot" } else { "Gate" }.into();
    }
    match knob.unit {
        "key" => {
            let key = knob.limited(value) as u8;
            return format!("{} ({key})", key_name(key));
        }
        "ratio" => return format!("{}%", plain(knob.limited(value) * 100.0)),
        "dB" => return decibels(knob.limited(value) as f32),
        "pan" => return pan(knob.limited(value) as f32),
        _ => {}
    }
    if knob.is_switch() {
        return if value >= 0.5 { "On" } else { "Off" }.into();
    }
    let gap = if matches!(knob.unit, "%" | "×") {
        ""
    } else {
        " "
    };
    let unit = if knob.unit == "turns" && value.to_bits() == 1.0_f64.to_bits() {
        "turn"
    } else {
        knob.unit
    };
    format!("{}{gap}{unit}", plain(knob.limited(value)))
}

/// Accept the number as written on the control, or the number alone.
#[must_use]
pub fn parse_parameter(knob: project::Parameter, typed: &str) -> Option<f64> {
    let typed = typed.trim().to_ascii_lowercase().replace('−', "-");
    if knob == project::parameter::ONE_SHOT {
        match typed.as_str() {
            "gate" => return Some(0.),
            "one shot" => return Some(1.),
            _ => {}
        }
    }
    if knob.unit == "key" && typed.starts_with(|c: char| c.is_ascii_alphabetic()) {
        let typed = typed.replace('♯', "#");
        let key = (0..=127).find(|&k| {
            key_name(k).eq_ignore_ascii_case(&typed)
                || parameter_text(knob, f64::from(k)).eq_ignore_ascii_case(&typed)
        })?;
        return Some(f64::from(key));
    }
    if knob.unit == "dB" && matches!(typed.as_str(), "-∞" | "-∞ db" | "-inf" | "-inf db") {
        return Some(knob.least);
    }
    if knob.unit == "pan" {
        if typed == "c" {
            return Some(0.0);
        }
        let (amount, sign) = if let Some(n) = typed.strip_suffix('l') {
            (n, -1.0)
        } else {
            (typed.strip_suffix('r').unwrap_or(&typed), 1.0)
        };
        let percent = amount
            .trim_end()
            .trim_end_matches('%')
            .trim_end()
            .parse::<f64>()
            .ok()?;
        return percent
            .is_finite()
            .then(|| knob.limited(sign * percent / 100.0));
    }
    if knob.is_switch() {
        match typed.as_str() {
            "on" => return Some(1.0),
            "off" => return Some(0.0),
            _ => {}
        }
    }
    if knob.unit == "ratio" {
        let number = typed
            .strip_suffix('%')
            .unwrap_or(&typed)
            .trim_end()
            .parse::<f64>()
            .ok()?;
        return number.is_finite().then(|| knob.limited(number / 100.0));
    }
    let (number, factor) = match knob.unit {
        "Hz" if typed.ends_with("khz") => (typed.strip_suffix("khz")?, 1_000.0),
        "turns" if typed.ends_with("turn") => (typed.strip_suffix("turn")?, 1.0),
        "×" if typed.ends_with('x') => (typed.strip_suffix('x')?, 1.0),
        unit => (
            typed
                .strip_suffix(&unit.to_ascii_lowercase())
                .unwrap_or(&typed),
            1.0,
        ),
    };
    let value = number.trim_end().parse::<f64>().ok()? * factor;
    value.is_finite().then(|| knob.limited(value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn root_keys_are_named_as_on_the_piano_and_gate_is_the_usual_release() {
        use project::parameter::{ONE_SHOT, ROOT};
        for (n, name) in [(0, "C-2"), (60, "C3"), (61, "C#3"), (127, "G8")] {
            let value = f64::from(n);
            let both = format!("{name} ({n})");
            assert_eq!(parameter_text(ROOT, value), both);
            assert_eq!(parse_parameter(ROOT, name), Some(value));
            assert_eq!(parse_parameter(ROOT, &both), Some(value));
            assert_eq!(parse_parameter(ROOT, &n.to_string()), Some(value));
        }
        assert_eq!(parse_parameter(ROOT, "c#3"), Some(61.));
        assert_eq!(parse_parameter(ROOT, "C♯3"), Some(61.));
        assert_eq!(parse_parameter(ROOT, "C3 (61)"), None);
        assert_eq!(parse_parameter(ROOT, "Gate"), None);
        assert_eq!(parameter_text(ONE_SHOT, ONE_SHOT.usual), "Gate");
        assert_eq!(parameter_text(ONE_SHOT, 1.), "One shot");
        assert_eq!(parse_parameter(ONE_SHOT, "Gate"), Some(0.));
        assert_eq!(parse_parameter(ONE_SHOT, "One shot"), Some(1.));
    }

    #[test]
    fn macros_take_percent_in_a_lane_as_well_as_on_the_knob() {
        let knob = project::parameter::AMOUNT;
        for at in 0..=100 {
            let value = f64::from(at) / 100.0;
            assert_eq!(parameter_text(knob, value), format!("{at}%"));
            assert_eq!(parse_parameter(knob, &format!("{at} %")), Some(value));
            assert_eq!(parse_parameter(knob, &at.to_string()), Some(value));
        }
        assert_eq!(parse_parameter(knob, "−4%"), Some(0.0));
        assert_eq!(parse_parameter(knob, "101%"), Some(1.0));
        assert_eq!(parse_parameter(knob, "NaN%"), None);
        assert_eq!(parse_parameter(knob, "inf"), None);
        assert_eq!(parse_parameter(knob, "0.7%"), Some(0.7 / 100.0));
        assert_eq!(
            parse_parameter(project::parameter::SPREAD, "0.7%"),
            Some(0.7)
        );
    }

    fn q(top: i64, bottom: u32) -> Quarters {
        Quarters::new(top, bottom).unwrap()
    }

    #[test]
    fn numbers_say_no_more_than_can_be_read() {
        for (value, written) in [
            (0.0, "0"),
            (-0.000_1, "0"),
            (0.5, "0.5"),
            (0.123_456, "0.123"),
            (-3.25, "-3.25"),
            (10.0, "10"),
            (440.04, "440"),
            (99.96, "100"),
            (20_000.0, "20000"),
            (-1_234.5, "-1234"),
        ] {
            assert_eq!(plain(value), written);
        }
    }

    #[test]
    fn places_count_from_one() {
        for (at, whole, short) in [
            (q(0, 1), "1.1.1", "1"),
            (q(64, 1), "17.1.1", "17"),
            (q(66, 1), "17.3.1", "17.3"),
            (q(265, 4), "17.3.2", "17.3.2"),
            // A sixteenth lasts until the next one.
            (q(63_999, 1_000), "16.4.4", "16.4.4"),
            (q(-3, 1), "1.1.1", "1"),
        ] {
            let common = &MeterMap::default();
            let words = (place(at, common), point(at, common));
            assert_eq!((words.0.as_str(), words.1.as_str()), (whole, short));
        }
    }

    #[test]
    fn latency_is_written_in_milliseconds() {
        for (frames, rate, written) in [
            (0, 48_000, "0.0 ms"),
            (31, 48_000, "0.6 ms"),
            (479, 48_000, "10 ms"),
            (6_144, 48_000, "128 ms"),
            (6_207, 48_000, "129 ms"),
            (6_144, 44_100, "139 ms"),
        ] {
            assert_eq!(latency(Latency::new(frames), rate), written, "{frames}");
        }
    }

    #[test]
    fn what_was_lost_says_how_much_and_where() {
        let sound = |places, microseconds, is_all| LostSound {
            places,
            microseconds,
            at: q(66, 1),
            is_all,
        };
        for (sound, long, whole) in [
            (sound(1, 10_000, true), "10 ms lost", "10 ms lost at 17.3"),
            (
                sound(4, 1_250_000, true),
                "1.3 s lost",
                "1.3 s lost in 4 places, the first at 17.3",
            ),
            (
                sound(4_096, 500_000, false),
                "500 ms or more lost",
                "500 ms or more lost in 4096 places, the first at 17.3",
            ),
            // Too many were lost before to know about these.
            (
                sound(0, 0, false),
                "0.0 ms or more lost",
                "0.0 ms or more lost after 17.3",
            ),
        ] {
            let LostSound {
                microseconds,
                is_all,
                ..
            } = sound;
            assert_eq!(lost(microseconds, 1_000_000, is_all), long);
            assert_eq!(lost_at(&sound, &MeterMap::default()), whole);
        }
    }

    #[test]
    fn a_duration_is_in_seconds_once_it_takes_one() {
        for (frames, rate, written) in [
            (32, 48_000, "0.7 ms"),
            (256, 48_000, "5.3 ms"),
            (512, 44_100, "12 ms"),
            (47_975, 48_000, "999 ms"),
            // These round up to the next unit, and to one digit less.
            (47_976, 48_000, "1.0 s"),
            (57_600, 48_000, "1.2 s"),
            (477_599, 48_000, "9.9 s"),
            (477_600, 48_000, "10 s"),
            (3_600 * 96_000, 96_000, "3600 s"),
            (u64::MAX, 1, "18446744073709551615 s"),
        ] {
            assert_eq!(duration(frames, rate), written, "{frames}");
        }
    }

    #[test]
    fn a_tempo_has_no_more_digits_than_it_needs() {
        for (speed, written) in [
            (q(174, 1), "174 BPM"),
            (q(120, 1), "120 BPM"),
            (q(17_433, 100), "174.33 BPM"),
            (q(1_745, 10), "174.5 BPM"),
            (q(523, 3), "174.33 BPM"),
        ] {
            assert_eq!(tempo(speed), written);
        }
    }

    #[test]
    fn a_trigger_reads_like_the_controller_does() {
        let note = |channel, key| Trigger::Note { channel, key };
        let knob = |channel, number| Trigger::Control { channel, number };
        for (touched, written) in [
            (note(0, 60), "C3"),
            (note(0, 0), "C-2"),
            (note(9, 37), "C#1 ch 10"),
            (knob(0, 20), "CC 20"),
            (knob(15, 1), "CC 1 ch 16"),
        ] {
            assert_eq!(trigger(touched), written);
        }
    }

    #[test]
    fn a_mix_reads_like_a_mixer() {
        for (volume, written) in [
            (0.0, "0.0 dB"),
            (-0.01, "0.0 dB"),
            (-6.0, "−6.0 dB"),
            (3.25, "+3.3 dB"),
            (-59.9, "−59.9 dB"),
            (-60.0, "−∞ dB"),
        ] {
            assert_eq!(decibels(volume), written);
        }
        for (side, written) in [(0.0, "C"), (-0.001, "C"), (-0.5, "50 L"), (1.0, "100 R")] {
            assert_eq!(pan(side), written);
        }
    }

    #[test]
    fn tuning_in_cents_distinguishes_one_native_step_from_zero() {
        for (parts, written) in [
            (0, "0 ct"),
            (1, "+0.000003 ct"),
            (-1, "-0.000003 ct"),
            (335_544, "+1 ct"),
            (-8_388_608, "-25 ct"),
            (4_194_304, "+12.5 ct"),
            (i32::MIN, "-6400 ct"),
            (i32::MAX, "+6399.999997 ct"),
        ] {
            assert_eq!(tuning(Tuning::new(parts)), written);
        }
    }

    #[test]
    fn a_velocity_reads_in_percent_and_not_in_bits() {
        for (bits, written) in [
            (0, "0%"),
            (512, "0.8%"),
            (655, "1%"),
            (32_768, "50%"),
            // 100 of 127, and what a note has that doesn't say.
            (51_492, "78.6%"),
            (52_428, "80%"),
            (65_534, "100%"),
            (65_535, "100%"),
        ] {
            assert_eq!(velocity(Velocity::new(bits)), written, "{bits}");
        }
    }

    #[test]
    fn lengths_are_in_the_largest_unit_that_fits() {
        for (beats, written) in [
            (q(4, 1), "1 bar"),
            (q(16, 1), "4 bars"),
            (q(1, 1), "1 beat"),
            (q(6, 1), "6 beats"),
            (q(1, 4), "1/4 beat"),
            (q(3, 2), "3/2 beats"),
            (q(0, 1), "0 beats"),
        ] {
            assert_eq!(length(beats, Meter::default()), written);
        }
    }

    #[test]
    fn lengths_go_by_the_time_signature() {
        let seven = Meter::new(7, 8).unwrap();
        for (beats, written) in [
            (q(7, 2), "1 bar"),
            (q(7, 1), "2 bars"),
            (q(4, 1), "8 beats"),
            (q(1, 2), "1 beat"),
            (q(1, 4), "1/2 beat"),
        ] {
            assert_eq!(length(beats, seven), written);
        }
    }

    #[test]
    fn a_time_signature_is_read_as_it_is_written() {
        for text in ["4/4", "7/8", "99/32", "1/1"] {
            assert_eq!(signature(read_signature(text).unwrap()), text);
        }
        assert_eq!(read_signature(" 3 / 4 "), Meter::new(3, 4));
        for text in ["", "4", "4/3", "0/4", "100/4", "4/4/4", "a/4", "-3/4"] {
            assert_eq!(read_signature(text), None, "{text}");
        }
    }
}
