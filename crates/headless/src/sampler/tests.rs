use super::{Keyboard, Payload, Sampler};
use sound::Sound;
use touch::{Tuning, Velocity};

fn keys(data: Vec<[f32; 2]>, gain: f32) -> Sampler {
    let n = data.len();
    let file = Sound::new(48_000, data);
    let keyboard = Keyboard::prepare(&file, 0..n, false).expect("selection");
    Sampler::new(keyboard.into(), 48_000, (1, 1), gain)
}

fn set(setting: u32, value: f64) -> Payload {
    Payload::Set { setting, value }
}

#[test]
fn gate_releases_exactly_once_and_a_key_that_was_never_heard_makes_no_tail() {
    let mut s = keys(vec![[1., -1.]; 256], 1.);
    s.event(Payload::on(60));
    s.event(Payload::off(60));
    assert_eq!(s.frame(), [0.; 2]);
    s.event(Payload::on(60));
    assert_eq!(s.frame(), [1., -1.]);
    s.event(Payload::off(61));
    assert_eq!(s.frame(), [1., -1.]);
    s.event(Payload::off(60));
    for left in (0_u8..64).rev() {
        s.event(Payload::off(60));
        let gain = f32::from(left) / 64.;
        assert_eq!(s.frame(), [gain, -gain]);
    }
    assert_eq!(s.tails.len(), 0);
    assert_eq!(s.frame(), [0.; 2]);
}

#[test]
fn one_shot_ignores_release_and_rings_under_the_next_gate() {
    let mut s = keys((1_u16..=256).map(|x| [f32::from(x); 2]).collect(), 1.);
    s.event(set(2, 1.));
    s.event(Payload::on(60));
    assert_eq!(s.frame(), [1.; 2]);
    s.event(set(2, 0.));
    s.event(Payload::off(60));
    s.event(Payload::on(60));
    assert_eq!(s.frame(), [3.; 2]);
    s.event(set(2, 1.));
    s.event(Payload::off(60));
    for left in (0_u8..64).rev() {
        let next = 2. + f32::from(63 - left);
        let expected = next + 1. + next * (f32::from(left) / 64.);
        assert_eq!(s.frame(), [expected; 2]);
    }
    for n in 67_u16..=256 {
        assert_eq!(s.frame(), [f32::from(n); 2]);
    }
    assert_eq!(s.held.len(), 0);
    assert_eq!(s.frame(), [0.; 2]);
}

#[test]
fn a_second_gate_on_the_key_starts_again_while_the_first_fades() {
    let mut s = keys(vec![[0.75, -0.25]; 64], 1.);
    s.event(Payload::on(60));
    assert_eq!(s.frame(), [0.75, -0.25]);
    s.event(Payload::on(60));
    assert_eq!(s.frame(), [0.75 * 127. / 64., -0.25 * 127. / 64.]);
    s.event(Payload::off(60));
    assert_eq!(s.frame(), [0.75 * 125. / 64., -0.25 * 125. / 64.]);
}

#[test]
fn one_strike_keeps_its_key_tuning_and_level_through_three_turns() {
    let mut s = keys(vec![[-0., 0.], [-0.5, 0.25], [1., -1.]], 0.5);
    s.event(set(0, 57.49));
    s.event(set(1, -250.));
    s.event(Payload::NoteOn {
        key: 59,
        velocity: Velocity::new(0x6666),
        tuning: Tuning::new(1 << 24),
    });
    // +2 semitones + half a semitone - 250 cents, half velocity.
    let first = s.frame();
    assert_eq!(first.map(f32::to_bits), [0x8000_0000, 0]);
    s.event(set(0, 48.));
    s.event(set(1, 450.));
    s.event(set(2, 1.));
    assert_eq!(s.frame(), [-0.0625, 0.03125]);
    assert_eq!(s.frame(), [0.125, -0.125]);
    assert_eq!(s.frame(), [0.; 2]);
}

#[test]
fn the_ninth_strike_moves_the_oldest_one_and_the_seventeenth_retires_it() {
    let mut s = keys((1_u16..=512).map(|x| [f32::from(x); 2]).collect(), 1.);
    s.event(set(2, 1.));
    for age in 1_u16..=64 {
        s.event(Payload::on(60));
        let n = age.min(8);
        let t = (age - n).min(8);
        let mut expected = f32::from(n * (n + 1) / 2);
        // Oldest to newest, a new 9th press has age 9, gain 63/64.
        for i in 1..=t {
            expected += f32::from((8 + i) * (64 - i)) / 64.;
        }
        assert_eq!(s.frame(), [expected; 2], "{age}");
        assert_eq!(s.held.len(), usize::from(n));
        assert_eq!(s.tails.len(), usize::from(t));
    }
}

#[test]
fn addition_is_in_release_order_then_strike_order() {
    let mut s = keys(vec![[1.; 2]; 128], 1.);
    // Control the sample amplitudes without using the production sum.
    for i in 0..4 {
        s.event(set(0, f64::from(60 + i)));
        s.event(Payload::on(60 + i));
    }
    assert_eq!(s.frame(), [4.; 2]);
    for (key, level) in [(60, 0.5), (61, 1.0e12), (62, 1.), (63, -1.0e12)] {
        s.held.iter_mut().find(|v| v.key == key).unwrap().level = level;
    }
    for key in [61, 63, 62] {
        s.event(Payload::off(key));
    }
    assert_eq!(s.frame(), [0.5 + 63. / 64.; 2]);
}

#[test]
fn a_release_a_restrike_and_a_steal_share_a_frame() {
    let mut s = keys((1_u16..=128).map(|n| [f32::from(n); 2]).collect(), 1.);
    // Every pitch still advances by one sample.
    for key in 60..68 {
        s.event(set(0, f64::from(key)));
        s.event(Payload::on(key));
        s.frame();
    }
    s.event(Payload::off(63));
    s.event(set(0, 63.));
    s.event(Payload::on(63));
    s.event(set(0, 41.));
    s.event(Payload::on(41));
    // Key 63 would read 6 next, and the oldest would read 9.
    assert_eq!(
        s.frame(),
        [2. + (2. + 3. + 4. + 5. + 7. + 8.) + (6. + 9.) * 63. / 64.; 2]
    );
    assert_eq!(s.tails.iter().map(|x| x.key).collect::<Vec<_>>(), [63, 60]);
    assert_eq!(s.held.len(), 8);
}
