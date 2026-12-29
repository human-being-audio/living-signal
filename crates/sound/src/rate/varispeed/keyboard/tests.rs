use super::{Keyboard, Voice};
use crate::{
    Frame, Sound,
    varispeed::{Refused, cases::tone},
};

fn played(keys: &Keyboard, voice: Voice) -> Vec<Frame> {
    (0..voice.frames())
        .map(|age| keys.frame(voice, age).expect("inside"))
        .collect()
}

#[test]
fn one_octave_down_from_twice_the_rate_has_exactly_the_selected_samples() {
    let mut data = vec![[91., -91.]; 8600];
    let selected: Vec<_> = (0_u16..257)
        .map(|n| [f32::from(n), -f32::from(n)])
        .collect();
    data[8000..8257].copy_from_slice(&selected);
    let original = Sound::new(96_000, data);
    for backwards in [false, true] {
        let keys = Keyboard::prepare(&original, 8000..8257, backwards).unwrap();
        let voice = keys.strike(48_000, (1, 1), -12.).unwrap();
        assert_eq!(voice.frames(), 257);
        assert_eq!(keys.frame(voice, 257), None);
        assert_eq!(keys.frame(voice, u64::MAX), None);
        let mut result = played(&keys, voice);
        if backwards {
            result.reverse();
        }
        assert_eq!(
            result
                .into_iter()
                .map(|f| f.map(f32::to_bits))
                .collect::<Vec<_>>(),
            selected
                .iter()
                .map(|f| f.map(f32::to_bits))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn interpolation_and_every_higher_octave_stay_inside_the_selection() {
    let mut data = vec![[1., -1.]; 4096];
    data[1207..2602].fill([0.; 2]);
    let original = Sound::new(48_000, data);
    for backwards in [true, false] {
        let keys = Keyboard::prepare(&original, 1207..2602, backwards).unwrap();
        for pitch in [-11.5, 0.25, 12., 24.5, 35., 49., 123., 203.] {
            let voice = keys.strike(44_100, (3, 2), pitch).unwrap();
            assert!(voice.frames() > 0);
            assert!(played(&keys, voice).iter().flatten().all(|v| *v == 0.));
        }
    }
}

#[test]
fn octaves_cross_on_the_exact_step_and_keep_the_last_even_sample() {
    let keys = Keyboard::prepare(&Sound::new(48_000, tone(0.01, 513)), 0..513, false).unwrap();
    // One part of a semitone from the controller on each side of every boundary.
    for octave in 0..=16 {
        let pitch = f64::from(octave) * 12.;
        let here = keys.strike(48_000, (1, 1), pitch).unwrap();
        let below = keys
            .strike(48_000, (1, 1), pitch - 1. / 33_554_432.)
            .unwrap();
        let above = keys
            .strike(48_000, (1, 1), pitch + 1. / 33_554_432.)
            .unwrap();
        assert_eq!(here.frames(), 513_u64.div_ceil(1 << octave));
        assert_eq!(here.step, 1_u64 << (32 + octave));
        assert!(below.step < here.step && here.step < above.step);
        assert_eq!(below.octave, usize::try_from((octave - 1).max(0)).unwrap());
        assert_eq!(here.octave, usize::try_from(octave).unwrap());
        assert_eq!(above.octave, here.octave);
        for key in [below, here, above] {
            assert!(keys.frame(key, key.frames() - 1).is_some());
            assert_eq!(keys.frame(key, key.frames()), None);
        }
    }
}

#[test]
fn fractional_steps_agree_with_decimal_values_and_direct_convolution() {
    let mut pcm = tone(0.175, 847);
    pcm[1] = [0.1, 0.8];
    pcm[17] = [-0.3, 0.02];
    pcm[846] = [0.25, 0.375];
    // Steps rounded separately in 75-digit decimal arithmetic.
    for (rate, out, speed, pitch, units, width) in [
        (44_100, 48_000, (3, 2), 1., 6_270_963_968, 47),
        (48_000, 44_100, (1, 1), -0.5, 4_541_712_016, 34),
        (44_100, 44_100, (1, 1), -50., 239_148_804, 32),
        (48_000, 48_000, (1, 1), 12., 8_589_934_592, 64),
    ] {
        let file = Sound::new(rate, pcm.clone());
        for reverse in [false, true] {
            let mut reference = pcm.clone();
            if reverse {
                reference.reverse();
            }
            let keys = Keyboard::prepare(&file, 0..847, reverse).unwrap();
            let voice = keys.strike(out, speed, pitch).unwrap();
            assert_eq!(voice.step, units);
            let frames = (847_u64 << 32).div_ceil(units);
            assert_eq!(voice.frames(), frames);
            for age in [0, 1, 2, 13, 21, frames / 3, frames - 1] {
                #[expect(
                    clippy::cast_precision_loss,
                    reason = "the test positions are all below 2 to the 42"
                )]
                let at = (age * units) as f64 / 4_294_967_296.0;
                let want = crate::varispeed::oracle::direct(&reference, at, f64::from(width) / 32.);
                let got = keys.frame(voice, age).unwrap();
                for (actual, target) in got.into_iter().zip(want) {
                    assert!(
                        (f64::from(actual) - target).abs() < 1.5e-6,
                        "{pitch}, {reverse}, {age}: {actual} vs {target}"
                    );
                }
            }
        }
    }
}

#[test]
fn higher_octaves_keep_low_tones_and_suppress_folded_ones() {
    // At step 8 a source tone at 1/8 would come back as DC without
    // filtering. Add 3/32 too. The full-band filter still removes a
    // tone that hits Nyquist exactly but would pass that neighbour.
    // At 1/32 we want exactly one turn every four outputs.
    let signal = tone(1. / 32., 32768);
    let folded = tone(1. / 8., 32768);
    let data = signal
        .iter()
        .zip(folded)
        .zip(tone(3. / 32., 32768))
        .map(|((low, high), near)| [low[0], high[1] + near[1]])
        .collect();
    let keys = Keyboard::prepare(&Sound::new(48_000, data), 0..32768, false).unwrap();
    let voice = keys.strike(48_000, (1, 1), 36.).unwrap();
    let heard = played(&keys, voice);
    assert_eq!(heard.len(), 4096);
    let mut energy = 0.;
    for (i, frame) in heard[512..3584].iter().enumerate() {
        let expected = [0., 1., 0., -1.][i % 4];
        assert!((frame[0] - expected).abs() < 5.0e-6, "{i}: {frame:?}");
        let high = f64::from(frame[1]);
        energy += high * high;
    }
    assert!(energy / 3072. < 1e-12);
}

#[test]
fn long_and_short_recordings_agree_through_the_last_fractional_frame() {
    use std::io::Cursor;
    let pcm = tone(0.031, 33_001);
    let bytes = crate::write(48_000, &pcm);
    let size = bytes.len() as u64;
    let pages = crate::Pages::new(1 << 20);
    let file = Sound::long(Box::new(Cursor::new(bytes)), size, 48_000, &pages).unwrap();
    let small = Sound::new(48_000, pcm);
    for reverse in [false, true] {
        let long = Keyboard::prepare(&file, 8191..24_715, reverse).unwrap();
        let short = Keyboard::prepare(&small, 8191..24_715, reverse).unwrap();
        for pitch in [-12., 0., 1.5, 24., 36.0625] {
            let voice = long.strike(48_000, (1, 1), pitch).unwrap();
            if pitch.to_bits() == 36.0625_f64.to_bits() {
                assert_eq!(voice.step, 34_484_006_065);
            }
            for age in 0..voice.frames() {
                let actual = long.frame(voice, age).unwrap();
                let expected = short.frame(voice, age).unwrap();
                assert_eq!(actual.map(f32::to_bits), expected.map(f32::to_bits));
            }
        }
    }
}

#[test]
fn preparation_bounds_are_enforced_before_the_first_strike() {
    let small = Sound::new(48_000, vec![[0., 0.]; 4]);
    for interval in [0..0, 4..4, 0..5, usize::MAX..usize::MAX] {
        assert_eq!(
            Keyboard::prepare(&small, interval, false).unwrap_err(),
            Refused::Bounds
        );
    }
    let excessive = Sound::new(48_000, vec![[f32::MAX / 512., 0.]]);
    assert_eq!(
        Keyboard::prepare(&excessive, 0..1, false).unwrap_err(),
        Refused::Pcm
    );
    let damaged = Sound::new(48_000, vec![[0., f32::NAN]]);
    assert_eq!(
        Keyboard::prepare(&damaged, 0..1, false).unwrap_err(),
        Refused::Pcm
    );
    let keys = Keyboard::prepare(&small, 0..1, false).unwrap();
    for (rate, speed, pitch) in [
        (0, (1, 1), 0.),
        (1, (1, 1), 0.),
        (48_000, (0, 1), 0.),
        (48_000, (1, 0), 0.),
        (48_000, (3, 1), 0.),
        (48_000, (1, 3), 0.),
        (48_000, (1, 1), -204.),
        (48_000, (1, 1), f64::NAN),
    ] {
        assert!(keys.strike(rate, speed, pitch).is_none());
    }
    for (pitch, step) in [(-203., 34_716), (203., 531_354_000_359_732)] {
        let voice = keys.strike(48_000, (1, 1), pitch).unwrap();
        assert_eq!(voice.step, step);
        assert_eq!(keys.frame(voice, voice.frames()), None);
        assert!(keys.frame(voice, voice.frames() - 1).is_some());
    }
}

#[test]
fn the_room_is_charged_for_the_selection_even_in_a_larger_file() {
    let largest = 1 << 20;
    let mut pcm = vec![[0.; 2]; largest + 1];
    pcm[0] = [1., 0.];
    pcm[largest] = [0., 1.];
    let file = Sound::new(48_000, pcm);
    assert_eq!(
        Keyboard::prepare(&file, 0..largest + 1, false).unwrap_err(),
        Refused::Bounds
    );
    assert_eq!(
        Keyboard::prepare(&file.playback_only(), 0..1, false).unwrap_err(),
        Refused::Pcm
    );
    let keys = Keyboard::prepare(&file, 1..largest + 1, false).unwrap();
    assert_eq!(keys.samples().len(), largest);
    assert_eq!(keys.samples().first(), Some(&[0., 0.]));
    assert_eq!(keys.samples().last(), Some(&[0., 1.]));
    assert_eq!(keys.levels.len(), 32);
    let frames = keys.levels.iter().map(Vec::len).sum::<usize>();
    assert!(frames <= largest * 2 + 31);
    let fastest = keys.strike(3, (2, 1), 203.).unwrap();
    assert_eq!(fastest.frames(), 1);
    assert_eq!(fastest.octave, 31);
    assert!(keys.frame(fastest, 0).is_some());
    let slowest = keys.strike(196_608_000, (1, 2), -203.).unwrap();
    assert_eq!(slowest.step, 4);
    assert_eq!(slowest.frames(), 1 << 50);
    assert!(keys.frame(slowest, (1 << 50) - 1).is_some());
}

#[test]
fn at_root_the_cursor_counts_the_original_frames_even_beyond_ten_seconds() {
    let clock = Voice::at_root(960_000, 48_000, 48_000, (1, 2)).unwrap();
    assert_eq!(clock.frames(), 1_920_000);
    for (at, frame) in [
        (0, 0),
        (1, 0),
        (2, 1),
        (240_000, 120_000),
        (479_999, 239_999),
        (1_919_999, 959_999),
    ] {
        assert_eq!(clock.source_frame(at), Some(frame));
    }
    assert_eq!(clock.source_frame(1_920_000), None);
    assert_eq!(clock.source_frame(u64::MAX), None);
    let clock = Voice::at_root(675, 96_000, 48_000, (3, 2)).unwrap();
    assert_eq!(clock.frames(), 225);
    assert_eq!(clock.source_frame(7), Some(21));
    assert_eq!(clock.source_frame(224), Some(672));
    for (n, src, out) in [
        (0, 1, 1),
        (1, 0, 0),
        (1, 48_000, 0),
        (1_048_577, 44_100, 44_100),
    ] {
        assert!(Voice::at_root(n, src, out, (1, 1)).is_none());
    }
}
