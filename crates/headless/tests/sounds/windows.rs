//! A musical edit, saved, opened, played and printed.

use project::{Phrase, Project, SoundChange, TempoPoint};
use sound::{Recording, write};

use super::{Band, Dice, Exact, Frame, RATE, Reading, Which, assert_same, between, lasts, q};

fn change(band: &mut Band, change: SoundChange) {
    let place = band.project.tracks[0].placements[0];
    let plan = band
        .project
        .edit_sounds(&[(0, place)], RATE, change)
        .expect("a real edit");
    band.project.apply(&plan);
}

fn all(band: &Band, expected: &[Frame], last: u32) {
    for engine in [Which::Live, Which::Reference] {
        assert_same(&band.heard(engine, None, expected.len()), expected);
    }
    let song = band.project.song(RATE).expect("a playable song");
    let file = headless::export(&song, band.rig(), q(i64::from(last), 1)).expect("mix and stem");
    assert_same(&file.mix[..expected.len()], expected);
    assert_same(&file.stems[0][..expected.len()], expected);
}

#[test]
fn reverse_the_converted_file_through_the_last_sample_then_leave_the_rest_of_the_bar_empty() {
    let source = Dice(17).noise(12);
    let bytes = write(44_100, source.whole().unwrap());
    let converted = Recording::read(&bytes).unwrap().at(RATE).unwrap();
    assert_eq!(converted.whole().unwrap().len(), 14);
    let mut expected: Vec<_> = converted.whole().unwrap().iter().rev().copied().collect();
    expected.resize(96_000, [0.0; 2]);
    let mut band = Band::new(1, vec![converted]);
    band.project.sounds[0].rate = 44_100;
    band.project.sounds[0].frames = 12;
    let clip = band.clip(0, 4);
    band.place(0, clip, q(0, 1), q(4, 1));
    let initial = band.project.to_text();
    change(&mut band, SoundChange::Reverse);
    band.project = Project::from_text(&band.project.to_text()).unwrap();
    all(&band, &expected, 4);
    change(&mut band, SoundChange::Reverse);
    assert_eq!(band.project.to_text(), initial);
    expected[..14].reverse();
    all(&band, &expected, 4);
}

#[test]
fn the_window_and_fade_do_not_start_again_when_a_tempo_change_crosses_a_split() {
    let source = Dice(7).noise(180_000);
    // A cut beginning 12,000 frames into a sound, with an extra file offset of seven.
    // Its two musical beats take 72,000 frames, then there is a beat of silence.
    let mut expected: Vec<_> = source.whole().unwrap()[12_007..84_007]
        .iter()
        .rev()
        .copied()
        .collect();
    for (age, frame) in expected.iter_mut().enumerate() {
        let gain = if age <= 32_768 {
            f32::from(u16::try_from(age).unwrap()) / 32_768.0
        } else if age >= 71_743 {
            f32::from(u16::try_from(71_999 - age).unwrap()) / 256.0
        } else {
            1.0
        };
        *frame = frame.map(|sample| sample * gain);
    }
    expected.resize(120_000, [0.0; 2]);
    let mut band = Band::new(1, vec![source]);
    let clip = band.clip(0, 4);
    let cut = &mut band.project.clips[0].sounds[0];
    cut.reading.from = Exact::whole(7);
    cut.offset = q(1, 2);
    cut.length = Some(q(2, 1));
    band.place(0, clip, q(0, 1), q(4, 1));
    band.project.tempos.push(TempoPoint {
        at: q(1, 1),
        speed: q(60, 1),
        ramp: false,
    });
    change(&mut band, SoundChange::Reverse);
    change(&mut band, SoundChange::FadeIn(32_769));
    change(&mut band, SoundChange::FadeOut(257));
    for at in [q(1, 1), q(1, 4), q(1_999, 1_000)] {
        let selected: Vec<_> = band.project.tracks[0]
            .placements
            .iter()
            .map(|&p| (0, p))
            .collect();
        let edit = band
            .project
            .phrase(&selected, Phrase::Split { at })
            .unwrap();
        band.project.apply(&edit);
    }
    band.project = Project::from_text(&band.project.to_text()).unwrap();
    all(&band, &expected, 3);
}

#[test]
fn an_exact_trim_observes_the_safety_fade_and_a_lead_in_preserves_the_attack() {
    // One frame after a beat. Nothing in the file before the attack.
    let mut audio = vec![[0.0; 2]; 96_000];
    audio[24_001..24_097].fill([0.5, -0.25]);
    for (cut, fade) in [(24_001, true), (23_937, false)] {
        let mut band = Band::new(1, vec![sound::Sound::new(RATE, audio.clone())]);
        let clip = band.clip(0, 4);
        band.place(0, clip, q(0, 1), q(4, 1));
        let p = band.project.tracks[0].placements[0];
        let edit = band
            .project
            .phrase(&[(0, p)], Phrase::TrimTo { at: q(cut, 24_000) })
            .unwrap();
        band.project.apply(&edit);
        let mut expected = audio.clone();
        if fade {
            for i in 1_u8..=64 {
                expected[24_000 + usize::from(i)] = [f32::from(i) / 128.0, -f32::from(i) / 256.0];
            }
        }
        band.project = Project::from_text(&band.project.to_text()).unwrap();
        all(&band, &expected, 4);
    }
}

#[test]
fn cropping_the_whole_run_preserves_the_fade_through_handover_and_the_next_turn() {
    let source = Dice(89).noise(110_000);
    let mut expected = vec![[0.0; 2]; 264_000];
    // The first turn starts a quarter into the window. The next repeat
    // starts at beat three after one fast and two slow quarters.
    for (start, skipped) in [(0, 24_000), (120_000, 0)] {
        for (i, age) in (skipped..96_000).enumerate() {
            let distance = age.min(95_999 - age).min(32_768);
            let gain = f32::from(u16::try_from(distance).unwrap()) / 32_768.0;
            let safety = if start == 0 && i < 64 {
                f32::from(u16::try_from(i + 1).unwrap()) / 64.0
            } else {
                1.0
            };
            expected[start + i] =
                source.whole().unwrap()[43 + 95_999 - age].map(|sample| sample * gain * safety);
        }
    }
    let mut band = Band::new(1, vec![source]);
    let clip = band.clip(0, 4);
    let cut = &mut band.project.clips[0].sounds[0];
    cut.reading = Reading {
        backwards: true,
        fade_in: lasts(32_769),
        fade_out: lasts(32_769),
        ..between(cut.reading.sound, 43, 96_043)
    };
    band.place(0, clip, q(0, 1), q(6, 1));
    band.project.tracks[0].placements[0].offset = q(1, 1);
    band.project.tempos.push(TempoPoint {
        at: q(1, 1),
        speed: q(60, 1),
        ramp: false,
    });
    let selected = |p: &Project| {
        p.tracks[0]
            .placements
            .iter()
            .map(|&p| (0, p))
            .collect::<Vec<_>>()
    };
    for at in [q(1, 3), q(1, 1), q(7, 3), q(3, 1), q(13, 3)] {
        let edit = band
            .project
            .phrase(&selected(&band.project), Phrase::Split { at })
            .unwrap();
        band.project.apply(&edit);
    }
    all(&band, &expected, 6);
    let mut unedited = super::Stand::new(&band);
    unedited.play(560);
    let mut running = super::Stand::new(&band);
    running.play(9);
    assert!((1..8_769).contains(&running.song().len()));
    let edit = band.project.crop(&selected(&band.project)).unwrap();
    band.project.apply(&edit);
    running.change(&band);
    running.play(550);
    // The player adds each track to a silent bus. The sum of +0 and
    // -0 is +0 even where the rendered stem ends in a negative zero.
    let summed: Vec<_> = expected
        .iter()
        .map(|frame| frame.map(|value| 0.0 + value))
        .collect();
    assert_same(&unedited.song()[..264_000], &summed);
    assert_same(&running.song()[..264_000], &summed);
    band.project = Project::from_text(&band.project.to_text()).unwrap();
    all(&band, &expected, 6);
}

#[test]
fn an_engine_keeps_its_own_cut_until_the_next_engine_takes_over() {
    let mut band = Band::new(1, vec![sound::Sound::new(RATE, vec![[0.25, -0.5]; 6_000])]);
    let clip = band.clip(0, 1);
    band.project.clips[0].length = q(1, 4);
    band.place(0, clip, q(0, 1), q(16, 1));
    let mut stand = super::Stand::new(&band);
    stand.play(15);
    for edit in [SoundChange::Reverse, SoundChange::Reverse] {
        change(&mut band, edit);
        stand.player.edit(band.project.song(RATE).unwrap()).unwrap();
        // The next rig can take longer to prepare than a turn of
        // the clip. The old one stays in time until the handover.
        stand.play(40);
        stand.player.change(band.rig()).unwrap();
        stand.play(30);
        assert!(!stand.player.is_changing());
        assert_same(stand.song(), &vec![[0.25, -0.5]; stand.song().len()]);
    }
}

#[test]
fn another_edit_never_switches_back_to_the_first_reel_choice() {
    // Both directions are ready because a second clip plays the
    // reverse later. The extra fade will need a new reading.
    let mut pcm = vec![[0.25; 2]; 96_000];
    pcm[48_000..].fill([-0.5; 2]);
    let mut band = Band::new(1, vec![sound::Sound::new(RATE, pcm)]);
    let a = band.clip(0, 4);
    let b = band.clip(0, 4);
    band.place(0, a, q(0, 1), q(4, 1));
    band.place(0, b, q(4, 1), q(4, 1));
    let reverse = band
        .project
        .edit_sound(1, None, RATE, SoundChange::Reverse)
        .unwrap();
    band.project.apply(&reverse);
    let mut live = super::Stand::new(&band);
    live.play(10);
    change(&mut band, SoundChange::Reverse);
    live.player.edit(band.project.song(RATE).unwrap()).unwrap();
    live.play(10);
    assert_same(&live.song()[8_000..8_800], &[[-0.5; 2]; 800]);
    change(&mut band, SoundChange::FadeOut(3_000));
    live.player.edit(band.project.song(RATE).unwrap()).unwrap();
    live.play(20);
    assert_same(&live.song()[8_000..16_000], &vec![[-0.5; 2]; 8_000]);
}
