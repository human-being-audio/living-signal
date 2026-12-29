//! A prepared reading uses the physical samples of the recording.

use sound::{Patience, Sound, varispeed::Plan};

#[test]
fn a_physical_recording_must_fit_even_when_the_playback_view_would_be_small() {
    let plan = Plan::new(48_000, 48_000, (2, 1)).unwrap();
    for bad in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MAX,
        f32::MIN,
    ] {
        for at in [0, 256, 511, 512] {
            let mut pcm = vec![[0.25, 0.75]; 513];
            pcm[at][at % 2] = bad;
            let file = Sound::new(48_000, pcm);
            assert!(!file.can_resample());
            assert_eq!(
                plan.prepare(&file, 1..34, false).unwrap_err(),
                sound::varispeed::Refused::Pcm
            );
        }
    }
    assert!(!Sound::new(48_000, vec![]).can_resample());
    assert!(!Sound::new(1, vec![[0.0; 2]; 1201]).can_resample());
}

#[test]
fn slowing_the_original_by_half_bringing_a_high_tone_back_into_hearing() {
    // A 32 kHz cosine, peak 0.5. A rate conversion to 48 kHz before
    // the speed change would filter out the tone altogether.
    let cycle = [[0.5, -0.5], [-0.25, 0.25], [-0.25, 0.25]];
    let pcm = cycle.repeat(1024);
    let plan = Plan::new(96_000, 48_000, (1, 2)).unwrap();
    for reverse in [false, true] {
        let mut reading = {
            let file = Sound::new(96_000, pcm.clone());
            assert!(file.can_resample());
            plan.prepare(&file, 11..2013, reverse).unwrap()
        };
        assert_eq!(reading.duration(), 2002);
        assert_eq!(reading.frame(-1, Patience::None), None);
        assert_eq!(reading.frame(2002, Patience::None), None);
        for stride in [1, 17, 32, 64, 128, 256, 512, 1024] {
            let mut heard = [[f32::NAN; 2]; 2004];
            for (i, part) in heard.chunks_mut(stride).enumerate() {
                let start = i64::try_from(i * stride).unwrap() - 1;
                reading.render(start, part, Patience::None);
            }
            for (age, pair) in heard.iter().enumerate() {
                let want = match age {
                    0 | 2003 => [0.0; 2],
                    _ if reverse => cycle[(2013 - age) % 3],
                    _ => cycle[(10 + age) % 3],
                };
                assert_eq!(pair.map(f32::to_bits), want.map(f32::to_bits));
                if age > 0 && age < 2003 {
                    let sample = reading
                        .frame(i64::try_from(age).unwrap() - 1, Patience::None)
                        .unwrap();
                    assert_eq!(sample.map(f32::to_bits), want.map(f32::to_bits));
                }
            }
        }
    }
}
