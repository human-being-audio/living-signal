//! Pitch-linked playback, through the actual track and printed outputs.

use super::{Band, Dice, Frame, RATE, Which, assert_same, between, build_for, lasts, q};
use model::Speed;
use project::{Exact, Id, Project, Reading};
use sound::Sound;

fn interval(sound: Id, from: u32, backwards: bool) -> Reading {
    Reading {
        speed: Speed::new(1, 2).expect("half speed"),
        backwards,
        ..between(sound, from, from + 2002)
    }
}

fn two_windows(reverse: bool) -> (Band, Vec<Frame>) {
    let pcm = Dice(49)
        .noise(4096)
        .whole()
        .expect("it is in memory")
        .to_vec();
    let original = Sound::new(96_000, pcm.clone());
    // The converted file is deliberately silent. At half speed every
    // output is one original frame. The old boundaries coincide.
    let view = Sound::new(RATE, vec![[0.0; 2]; 2048]).with_original(original);
    let mut b = Band::new(1, vec![view]);
    b.project.sounds[0].rate = 96_000;
    b.project.sounds[0].frames = 4096;
    let mut expected = vec![[0.0; 2]; 48000];
    let sound = b.sounds[0].0;
    for (bar, from) in [(0, 11), (1, 12)] {
        let clip = b.clip(0, 1);
        b.project.clips[clip as usize].sounds[0].reading = interval(sound, from, reverse);
        b.place(0, clip, q(bar, 1), q(1, 1));
        let start = usize::try_from(bar * 24_000).expect("two beats");
        let left = from as usize;
        for i in 0..2002 {
            expected[start + i] = pcm[left + if reverse { 2001 - i } else { i }];
        }
    }
    b.project = Project::from_text(&b.project.to_text()).expect("saved speed");
    (b, expected)
}

#[test]
fn both_engines_mix_and_stem_read_two_distinct_original_selections() {
    for reverse in [false, true] {
        let (band, expected) = two_windows(reverse);
        for which in [Which::Reference, Which::Live] {
            assert_same(&band.heard(which, None, expected.len()), &expected);
        }
        let file =
            headless::export(&band.project.song(RATE).unwrap(), band.rig(), q(2, 1)).unwrap();
        assert_same(&file.mix[..48_000], &expected);
        assert_same(&file.stems[0][..48_000], &expected);
    }
}

#[test]
fn supplying_the_wrong_buffer_cannot_silently_play_the_wrong_speed_or_extent() {
    let (mut band, _) = two_windows(true);
    for file in [
        Sound::new(RATE, vec![[0.5; 2]; 2048]),
        Sound::new(RATE, vec![[0.5; 2]; 2048])
            .with_original(Sound::new(96_000, vec![[1.0; 2]; 2013])),
        Sound::new(RATE, vec![[0.5; 2]; 2048])
            .with_original(Sound::new(96_000, vec![[f32::INFINITY; 2]; 4096])),
    ] {
        let built = build_for(
            &band.project,
            RATE,
            None,
            (&|_, _| None, &|_| Some(file.clone())),
        );
        assert!(matches!(built,Err(e) if e.reason.contains("original")));
    }
    // A missing file has already been reported by the library.
    band.sounds.clear();
    assert_same(
        &band.heard(Which::Live, None, 48_000),
        &vec![[0.0; 2]; 48_000],
    );
}

/// The right file has 64 original frames per turn. The left is a
/// constant of different sign on each side. Neither view has any PCM.
fn tone(at: f64) -> [f64; 2] {
    let angle = at * std::f64::consts::TAU / 64.0;
    [libm::sin(angle) * 0.5, libm::cos(angle) * 0.5]
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "round the independent sinusoid to stereo PCM"
)]
fn fractional_join(reverse: bool) -> Band {
    let first = Sound::new(96_000, vec![[0.25, -0.125]; 48_000]);
    let mut pcm = vec![[0.9; 2]; 7];
    pcm.extend((0..66_150).map(|i| tone(f64::from(i)).map(|side| side as f32)));
    let second = Sound::new(44_100, pcm);
    let mut band = Band::new(
        1,
        vec![
            Sound::new(RATE, vec![[0.0; 2]; 24_000]).with_original(first),
            Sound::new(RATE, vec![[0.0; 2]; 72_008]).with_original(second),
        ],
    );
    for (n, (file, (rate, frames))) in band
        .project
        .sounds
        .iter_mut()
        .zip([(96_000, 48_000), (44_100, 66_157)])
        .enumerate()
    {
        file.rate = rate;
        file.frames = frames;
        file.file = format!("Tone{n}.wav");
        file.hash = format!("{:02x}", n + 1).repeat(32);
    }
    let clip = band.clip(0, 3);
    band.place(0, clip, q(0, 1), q(3, 1));
    let [first, second] = [0, 1].map(|sound: usize| band.sounds[sound].0);
    let old = Reading {
        speed: Speed::new(1, 2).expect("half speed"),
        backwards: !reverse,
        ..between(first, 0, 48_000)
    };
    band.project.clips[0].sounds[0].reading = old.clone();
    band.project.clips[0].sounds.push(project::Cut {
        reading: Reading {
            speed: Speed::new(3, 2).expect("one and a half"),
            advance: lasts(12_000),
            backwards: reverse,
            fade_in: lasts(8_193),
            fade_out: lasts(4_097),
            ..between(second, 7, 66_157)
        },
        at: q(1, 1),
        crossfade: Some(Box::new(project::Crossfade {
            reading: old,
            before: q(1, 1),
            unknown: serde_json::Map::new(),
        })),
        ..project::Cut::default()
    });
    band.project = Project::from_text(&band.project.to_text()).expect("a saved crossfade");
    band
}

fn check_join(song: &[Frame], reverse: bool) {
    assert_same(&song[..24_000], &vec![[0.25, -0.125]; 24_000]);
    assert_same(&song[60_000..72_000], &vec![[0.0; 2]; 12_000]);
    // Only the last physical edge is close enough for zero extension
    // to change the reference tone. The envelope still reaches zero.
    assert_eq!(song[59_999], [0.0; 2]);
    let mut worst = 0.0_f64;
    for age in 0..35_850_u32 {
        let position = (12_000.0 + f64::from(age)) * 441.0 / 320.0;
        let [a, b] = tone(if reverse {
            66_149.0 - position
        } else {
            position
        });
        let mix = f64::from(age.min(8192)) / 8192.0;
        let end = f64::from((35_999 - age).min(4096)) / 4096.0;
        let expected = [
            0.25 * (1.0 - mix) + a * mix * end,
            -0.125 * (1.0 - mix) + b * mix * end,
        ];
        let frame = song[24_000 + age as usize];
        for (sample, answer) in frame.into_iter().zip(expected) {
            worst = worst.max((f64::from(sample) - answer).abs());
        }
    }
    assert!(
        worst < 1e-6,
        "largest error in a reversed={reverse} join was {worst}"
    );
}

#[test]
fn the_crossfade_uses_both_originals_once_through_a_split_and_crop() {
    for reverse in [false, true] {
        let mut band = fractional_join(reverse);
        let heard = band.heard(Which::Live, None, 72_000);
        check_join(&heard, reverse);
        let placement = band.project.tracks[0].placements[0];
        let split = band
            .project
            .phrase(&[(0, placement)], project::Phrase::Split { at: q(7, 6) })
            .unwrap();
        band.project.apply(&split);
        band.project = Project::from_text(&band.project.to_text()).unwrap();
        for engine in [Which::Reference, Which::Live] {
            let split = band.heard(engine, None, 72_000);
            check_join(&split, reverse);
            assert_same(&split, &heard);
        }
        let file =
            headless::export(&band.project.song(RATE).unwrap(), band.rig(), q(3, 1)).unwrap();
        assert_same(&file.mix[..72_000], &heard);
        assert_same(&file.stems[0][..72_000], &heard);
        let mut cropped = fractional_join(reverse);
        let p = &mut cropped.project.tracks[0].placements[0];
        p.offset = q(7, 6);
        p.length = q(11, 6);
        let p = *p;
        let crop = cropped.project.crop(&[(0, p)]).unwrap();
        cropped.project.apply(&crop);
        cropped.project = Project::from_text(&cropped.project.to_text()).unwrap();
        let short = cropped.heard(Which::Live, None, 44_000);
        assert_same(&short[64..], &heard[28_064..]);
    }
}

#[test]
fn a_launched_join_keeps_both_speeds_when_the_slot_is_removed_and_the_take_is_saved() {
    let mut band = fractional_join(true);
    band.project.tracks[0].placements.clear();
    band.project.scenes = vec![project::Row {
        slots: vec![project::Slot::Clip(0)],
        ..project::Row::default()
    }]
    .into();
    let mut live = super::Stand::new(&band);
    live.play(1);
    let row = band.project.scene(0).unwrap();
    let launch = live
        .player
        .launch(&row, headless::Quantize::Beats(1))
        .unwrap();
    assert_eq!(launch.position, q(1, 1));
    live.play(99);
    band.project.apply(&project::Edit::RemoveScene(0));
    live.change(&band);
    live.play(260);
    let heard = &live.song()[..168_000];
    assert_same(&heard[..24_000], &vec![[0.0; 2]; 24_000]);
    for turn in heard[24_000..].as_chunks::<72_000>().0 {
        check_join(turn, true);
    }
    let end = q(7, 1);
    for song in [
        live.player.capture(end).unwrap(),
        live.player.take(end).unwrap(),
    ] {
        let kept = band
            .project
            .try_with_recorded(&song, &std::collections::HashMap::new())
            .unwrap();
        let replay = Band {
            project: Project::from_text(&kept.to_text()).unwrap(),
            sounds: band.sounds.clone(),
        };
        let file =
            headless::export(&replay.project.song(RATE).unwrap(), replay.rig(), end).unwrap();
        assert_same(&file.mix[..168_000], heard);
        assert_same(&file.stems[0][..168_000], heard);
    }
}

#[test]
fn a_withheld_original_silences_only_the_changed_speed() {
    let pcm = vec![[0.125, -0.25]; 2048];
    let converted = Sound::new(RATE, pcm.clone());
    let mut band = Band::new(1, vec![converted.playback_only()]);
    band.project.sounds[0].rate = 96_000;
    band.project.sounds[0].frames = 4096;
    let ordinary = band.clip(0, 1);
    let changed = band.clip(0, 1);
    band.project.clips[changed as usize].sounds[0].reading = interval(band.sounds[0].0, 11, false);
    band.place(0, ordinary, q(0, 1), q(1, 1));
    band.place(0, changed, q(1, 1), q(1, 1));
    let mut expected = vec![[0.0; 2]; 48_000];
    expected[..pcm.len()].copy_from_slice(&pcm);
    for engine in [Which::Reference, Which::Live] {
        assert_same(&band.heard(engine, None, expected.len()), &expected);
    }
    let rendered =
        headless::export(&band.project.song(RATE).unwrap(), band.rig(), q(2, 1)).unwrap();
    assert_same(&rendered.mix[..expected.len()], &expected);
    assert_same(&rendered.stems[0][..expected.len()], &expected);
}

#[test]
fn one_remaining_frame_can_round_away_without_muting_the_next_clip() {
    for reverse in [false, true] {
        let (mut band, mut expected) = two_windows(reverse);
        // One physical sample takes two frames at 96 kHz and one
        // at 48 kHz. A one-frame slip there rounds up to one here.
        let reading = &mut band.project.clips[0].sounds[0].reading;
        reading.to = Some(Exact::whole(12));
        reading.advance = Exact::new(1, 96_000).unwrap();
        band.project = Project::from_text(&band.project.to_text()).unwrap();
        let cut = &band.project.clips[0].sounds[0];
        let at_rate = |rate| band.project.cut(cut, rate).unwrap().window().unwrap();
        let saved = at_rate(96_000);
        assert_eq!((saved.first, saved.end), (1, 2));
        let here = at_rate(48_000);
        assert_eq!((here.first, here.end), (1, 1));
        expected[..24_000].fill([0.0; 2]);
        for which in [Which::Reference, Which::Live] {
            assert_same(&band.heard(which, None, 48_000), &expected);
        }
        let file =
            headless::export(&band.project.song(RATE).unwrap(), band.rig(), q(2, 1)).unwrap();
        assert_same(&file.mix[..48_000], &expected);
        assert_same(&file.stems[0][..48_000], &expected);
    }
}

/// Two edits share one file. The converted view remains available even
/// when the library cannot retain the original for changed speed.
#[test]
fn a_withheld_original_keeps_the_ordinary_half_of_the_same_file_join() {
    const LEVEL: Frame = [0.125, -0.25];
    for on_entry in [false, true] {
        let file = Sound::new(RATE, vec![LEVEL; 4096]).playback_only();
        let mut band = Band::new(1, vec![file]);
        band.project.sounds[0].rate = 96_000;
        band.project.sounds[0].frames = 8192;
        let clip = band.clip(0, 1);
        let id = band.sounds[0].0;
        let plain = between(id, 34, 1_058);
        let sped = Reading {
            speed: Speed::new(1, 2).unwrap(),
            backwards: true,
            ..between(id, 17, 529)
        };
        let (first, mut second) = if on_entry {
            (plain, sped)
        } else {
            (sped, plain)
        };
        second.fade_in = lasts(65);
        let cuts = &mut band.project.clips[clip as usize].sounds;
        cuts[0].reading = first.clone();
        let start = q(128, 24_000);
        cuts.push(project::Cut {
            reading: second,
            at: start,
            crossfade: Some(Box::new(project::Crossfade {
                reading: first,
                before: start,
                unknown: serde_json::Map::new(),
            })),
            ..project::Cut::default()
        });
        band.place(0, clip, q(0, 1), q(1, 1));
        let mut expected = vec![[0.0; 2]; 24_000];
        if on_entry {
            expected[..128].fill(LEVEL);
        }
        for (age, frame) in (0_u16..).zip(&mut expected[128..640]) {
            let up = f32::from(age.min(64)) / 64.0;
            let gain = if on_entry { 1.0 - up } else { up };
            if gain > 0.0 {
                *frame = LEVEL.map(|x| x * gain);
            }
        }
        for engine in [Which::Reference, Which::Live] {
            assert_same(&band.heard(engine, None, expected.len()), &expected);
        }
        let file =
            headless::export(&band.project.song(RATE).unwrap(), band.rig(), q(1, 1)).unwrap();
        assert_same(&file.mix[..expected.len()], &expected);
        assert_same(&file.stems[0][..expected.len()], &expected);
    }
}
