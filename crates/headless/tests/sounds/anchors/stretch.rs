//! Reference pitches and attacks are properties of the source, not
//! of the implementation. Check hand-made and measured guides.

use std::sync::Arc;

use super::{
    Band, Dice, Frame, PAGE, Pages, RATE, Sound, Stand, Which, across_return, ages, assert_same,
    band, long, q, ramp, replay, split, verify,
};
use project::Stretch;

fn keep(track: &mut Band, lag: u32, marks: &[u32]) {
    let periods: Vec<_> = std::iter::once(0)
        .chain(marks.iter().copied())
        .map(|at| [at, lag])
        .collect();
    let guide = Stretch::periods(120_000, periods.clone(), periods);
    track.project.maps[0].stretch = Some(Arc::new(guide));
}

fn tone(i: usize) -> Frame {
    let t = i16::try_from(i % 128).expect("one cycle");
    let v = f32::from((t - 64).abs() - 32) / 64.0;
    [v, if v == 0.0 { 0.0 } else { -v }]
}

#[test]
fn a_375_hz_tone_keeps_every_period_at_174_and_90_beats_a_minute() {
    let file = Sound::new(RATE, (0..120_000).map(tone).collect());
    let mut track = band(file, RATE, 48_000);
    keep(&mut track, 640, &[]);
    for (bpm, frames) in [(174, 66_207), (90, 128_000)] {
        track.project.speed = q(bpm, 1);
        let expected: Vec<_> = (0..frames).map(tone).collect();
        verify(&track, &expected);
    }
}

#[test]
fn each_attack_keeps_its_delayed_channel_and_comes_only_once() {
    let mut original = vec![[0.0; 2]; 120_000];
    for i in 0..4 {
        original[24_000 * i][0] = 0.75;
        original[24_000 * i + 7][1] = 0.5;
    }
    let mut track = band(Sound::new(RATE, original), RATE, 48_000);
    keep(&mut track, 640, &[24_000, 48_000, 72_000, 96_000]);
    for (bpm, frames, hits) in [
        (174, 66_207, [0, 16_552, 33_104, 49_656]),
        (90, 128_000, [0, 32_000, 64_000, 96_000]),
    ] {
        track.project.speed = q(bpm, 1);
        let mut expected = vec![[0.0; 2]; frames];
        for i in hits {
            expected[i][0] = 0.75;
            expected[i + 7][1] = 0.5;
        }
        verify(&track, &expected);
    }
}

#[test]
fn an_aligned_reading_stays_exact_right_through_each_attack() {
    let noise = Dice(715).noise(120_000);
    let mut track = band(noise.clone(), RATE, 48_000);
    keep(&mut track, 641, &[15_139, 48_000, 55_003, 96_000]);
    let pcm = &noise.whole().unwrap()[..96_000];
    verify(&track, pcm);
    track.project.clips[0].sounds[0].reading.backwards = true;
    let back: Vec<_> = pcm.iter().rev().copied().collect();
    verify(&track, &back);
}

#[test]
fn a_split_on_a_ramp_keeps_both_heads_on_disk_in_either_direction() {
    let noise = Dice(33).noise(120_000);
    for reverse in [false, true] {
        let song = |file| {
            let mut track = band(file, RATE, 49_693);
            ramp(&mut track);
            keep(&mut track, 783, &[13_227, 42_113, 65_536, 70_100]);
            track.project.clips[0].sounds[0].reading.backwards = reverse;
            track
        };
        let memory = song(noise.clone());
        let expected = memory.heard(Which::Reference, None, 96_000);
        assert!(expected.iter().any(|p| p[0] != 0.0));
        let pages = Pages::new(80 * PAGE * size_of::<Frame>());
        let mut file = song(long::on_disk(RATE, noise.whole().unwrap(), &pages));
        split(&mut file);
        for engine in [Which::Live, Which::Reference] {
            assert_same(&file.heard(engine, None, 96_000), &expected);
        }
        assert_eq!(file.sounds[0].1.missed(), 0);
        let mut live = Stand::new(&memory);
        live.play(200);
        assert_same(&live.song()[..96_000], &expected);
    }
}

#[test]
fn a_captured_return_remembers_the_age_of_the_current_attack_even_without_a_fade() {
    for join in [false, true] {
        for launch in [true, false] {
            let mut track = across_return(true, true, launch);
            if !join {
                let cut = &mut track.project.clips[0].sounds[0];
                cut.crossfade = None;
                cut.reading.fade_in = project::Exact::ZERO;
            }
            keep(&mut track, 731, &[29_000, 74_000]);
            let (player, live) = ages::play(&track, 660, launch);
            if !join {
                first_64(
                    track.sounds[0].1.whole().unwrap(),
                    &live[96_000..96_064],
                    launch,
                );
            }
            let full = player.capture(q(5, 1)).unwrap();
            let whole = replay(&track, &full, false);
            assert_same(&whole.mix[..168_000], &live[..168_000]);
            let pass = player.take(q(5, 1)).unwrap();
            let single = replay(&track, &pass, true);
            let mut expected = live[96_000..168_000].to_vec();
            if launch {
                for (n, sample) in (1..=64_u8).zip(&mut expected) {
                    *sample = sample.map(|v| v * (f32::from(n) / 64.0));
                }
            }
            if !launch {
                // Live returns from the end of a different bar and
                // has its safety transition. A single Arrangement
                // pass enters beat 1 straight from beat 0, exactly
                // as it did on the first pass, including all 64 frames.
                assert_same(&live[96_064..168_000], &live[24_064..96_000]);
                expected.copy_from_slice(&live[24_000..96_000]);
            }
            for side in [&single.mix, &single.stems[0]] {
                assert_same(&side[24_000..96_000], &expected);
            }
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "round one reference overlap to a sample"
)]
fn first_64(pcm: &[Frame], heard: &[Frame], launch: bool) {
    // A launched recording has elapsed 48,000 frames at the return.
    // 33 repeats of 731 cost 24,123. The earlier head is at 23,877,
    // the other 731 frames later. An Arrangement jump also fades the
    // old pair from 71,877, which retires at the previous tempo.
    let reference = (0..64_u8)
        .map(|i| {
            let n = usize::from(i);
            let w = if launch {
                123.0
            } else {
                123.0 - f64::from(i) / 2.0
            } / 731.0;
            let g = w * w * (3.0 - 2.0 * w);
            let gain = f32::from(i + 1) / 64.0;
            let first = if launch { 23_877 } else { 71_877 };
            std::array::from_fn(|side| {
                let earlier = f64::from(pcm[first + n][side]);
                let later = f64::from(pcm[first + n + 731][side]);
                let pair = (earlier + (later - earlier) * g) as f32;
                if launch {
                    pair
                } else {
                    pcm[24_000 + n][side] * gain + pair * (1.0 - gain)
                }
            })
        })
        .collect::<Vec<_>>();
    assert_same(heard, &reference);
}

#[test]
fn a_missing_second_grain_silences_just_the_frames_that_need_it() {
    use sound::{Patience, varispeed::Follower};
    const ONE: i128 = 1 << 59;
    let source = vec![[0.75, -0.25]; 120_000];
    let pages = Pages::new(12 * PAGE * size_of::<Frame>());
    let file = long::on_disk(RATE, &source, &pages);
    pages.keep([(file.clone(), 4 * PAGE, false)]);
    pages.work();
    let reader = Follower::new(&file, false).unwrap();
    let mut out = [[0.0; 2]; 16];
    let at = |i: usize| {
        let b = 6 * i128::try_from(PAGE).ok()? - 8 + i128::try_from(i).ok()?;
        Some(((b - 600) * ONE, b * ONE, ONE, 0.25))
    };
    reader.overlap(&mut out, Patience::None, at);
    assert_same(&out[..8], &source[..8]);
    assert_same(&out[8..], &[[0.0; 2]; 8]);
    assert_eq!(file.missed(), 8);
    pages.work();
    reader.overlap(&mut out, Patience::None, at);
    assert_same(&out, &source[..16]);
    assert_eq!(file.missed(), 8);
}

/// Count upward crossings of zero in one second well inside the gates.
/// The first and last crossing can fall between frames.
fn frequency(heard: &[Frame]) -> f64 {
    let mut times = vec![];
    for (i, pair) in heard[8_000..56_000].windows(2).enumerate() {
        let (a, b) = (f64::from(pair[0][0]), f64::from(pair[1][0]));
        if a <= 0.0 && b > 0.0 {
            times.push(f64::from(u32::try_from(i).expect("one second")) - a / (b - a));
        }
    }
    assert!(times.len() > 150);
    let count = u32::try_from(times.len() - 1).expect("one second");
    48_000.0 * f64::from(count) / (times[times.len() - 1] - times[0])
}

#[test]
fn a_measured_tone_survives_a_change_of_tempo_and_a_separate_change_of_pitch() {
    // 375 times 2^(cents / 1200), evaluated in decimal arithmetic.
    let original = Sound::new(RATE, (0..120_000).map(tone).collect());
    let mut track = band(original.clone(), RATE, 48_000);
    let guide = sound::Periods::find(&[original], || false).unwrap();
    assert_eq!(guide.forward, [[0, 640]]);
    assert_eq!(guide.reverse, [[0, 640]]);
    let mut saved = Stretch::periods(120_000, guide.forward, guide.reverse);
    for (cents, hz) in [
        (-1200, 187.5),
        (-700, 250.282_472_656_88),
        (-73, 359.516_319_989_85),
        (0, 375.0),
        (73, 391.150_532_482),
        (700, 561.865_153_829),
        (1200, 750.0),
    ] {
        saved.cents = cents;
        track.project.maps[0].stretch = Some(Arc::new(saved.clone()));
        for (speed, reverse) in [(174, false), (90, true)] {
            track.project.speed = q(speed, 1);
            track.project.clips[0].sounds[0].reading.backwards = reverse;
            let frames = track.heard(Which::Live, None, 56_000);
            let measured = frequency(&frames);
            assert!(
                (measured - hz).abs() < 0.02,
                "{speed} BPM {cents} cents {measured} Hz"
            );
            assert!(frames.iter().all(|p| p[0] + p[1] == 0.0));
            if cents == 0 && !reverse {
                let expected: Vec<_> = (0..56_000).map(tone).collect();
                assert_same(&frames, &expected);
            }
        }
    }
}

#[test]
fn a_matched_pair_cancels_on_a_ramp_and_each_stem_is_the_solo() {
    let near = Dice(700).noise(96_000);
    let inverse = near
        .whole()
        .unwrap()
        .iter()
        .map(|p| [-p[0], -p[1]])
        .collect();
    let sources = [near, Sound::new(RATE, inverse)];
    let choices = sound::Periods::find(&sources, || false).unwrap();
    let mut two = Band::new(2, Vec::from(sources));
    for i in 0..2 {
        let clip = two.clip(i, 4);
        two.place(i, clip, q(0, 1), q(4, 1));
    }
    let mut draft = two.project.beat_anchors(0, 0).unwrap();
    draft.link(&[0, 1]).unwrap();
    draft.keep_pitch(Some(-405)).unwrap();
    let ids = draft.pitch_originals().unwrap();
    assert_eq!(ids.len(), 2);
    draft
        .periods(ids, choices.forward, choices.reverse)
        .unwrap();
    two.project.apply(&draft.edit().unwrap());
    ramp(&mut two);
    let song = two.project.song(RATE).unwrap();
    let out = headless::export(&song, two.rig(), q(4, 1)).unwrap();
    assert!(out.mix.iter().flatten().all(|&v| v == 0.0));
    for (i, stem) in out.stems.iter().enumerate() {
        assert!(stem.iter().any(|s| s[0].abs() > 0.3));
        two.project.tracks[i].mix.soloed = true;
        let solo = two.heard(Which::Live, None, stem.len());
        assert_same(&solo, stem);
        two.project.tracks[i].mix.soloed = false;
        two.project.tracks[1 - i].mix.muted = true;
        let muted = two.heard(Which::Reference, None, stem.len());
        assert_same(&muted, stem);
        two.project.tracks[1 - i].mix.muted = false;
    }
}

#[test]
fn a_tuning_edit_and_seek_find_the_same_grains_as_a_whole_play() {
    use super::{Session, Setup, bits};
    for reverse in [false, true] {
        let mut track = band(Dice(550).noise(120_000), RATE, 50_000);
        track.project.clips[0].sounds[0].reading.backwards = reverse;
        ramp(&mut track);
        keep(&mut track, 811, &[11_109, 49_883, 86_509, 100_333]);
        let before = track.heard(Which::Reference, None, 96_000);
        let mut live = Stand::new(&track);
        live.play(43);
        let at = 21_120;
        let mut draft = track.project.beat_anchors(0, 0).unwrap();
        draft.keep_pitch(Some(514)).unwrap();
        track.project.apply(&draft.edit().unwrap());
        let after = track.heard(Which::Reference, None, 96_000);
        assert_ne!(bits(&before[at..=at]), bits(&after[at..=at]));
        live.player.edit(track.project.song(RATE).unwrap()).unwrap();
        live.play(165);
        assert_same(&live.song()[..at], &before[..at]);
        assert_same(&live.song()[at..96_000], &after[at..96_000]);
        for engine in [Which::Reference, Which::Live] {
            let song = track.project.song(RATE).unwrap();
            let setup = Setup {
                from: q(3, 1),
                engine,
                ..Setup::default()
            };
            let first = usize::try_from(song.tempo().frame_at(q(3, 1)).unwrap().get()).unwrap();
            let mut playing = Session::new(song, track.rig(), setup).unwrap();
            let wait = playing.wait().get() as usize;
            for _ in 0..20 {
                playing.render(256).unwrap();
            }
            assert_same(
                &playing.heard()[wait + 64..wait + 1024],
                &after[first + 64..first + 1024],
            );
        }
    }
}

#[test]
fn one_frame_before_an_attack_plays_only_once_at_half_the_output_rate() {
    let source = Sound::new(24_000, vec![[0.25; 2]; 120_000]);
    let mut track = band(source, 24_000, 48_000);
    track.project.speed = q(60, 1);
    let guide = vec![[0, 0], [1, 640]];
    track.project.maps[0].stretch = Some(Arc::new(Stretch::periods(120_000, guide.clone(), guide)));
    for engine in [Which::Reference, Which::Live] {
        let out = track.heard(engine, None, 8);
        assert!(out[0][0] > 0.0);
        assert_same(&out[1..2], &[[0.0; 2]]);
        assert!(out[2][0] > 0.0);
    }
}
