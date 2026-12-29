//! File gains act on the sample before anything else in the track.

use super::{
    BEAT, Band, Exact, Project, RATE, Reading, Sound, Which, assert_same, between, lasts, q,
};
use serde_json::{Value, json};

#[test]
fn a_quieter_copy_a_muted_copy_and_the_original_share_one_file() {
    let mut pcm = vec![[0.5, -0.25]; BEAT + 17];
    pcm[..17].fill([1.0; 2]);
    let mut band = Band::new(1, vec![Sound::new(RATE, pcm)]);
    for beat in 0..3 {
        let clip = band.clip(0, 1);
        band.project.clips[clip as usize].sounds[0].reading.from = Exact::whole(17);
        band.place(0, clip, q(beat, 1), q(1, 1));
    }
    let mut text: Value = serde_json::from_str(&band.project.to_text()).unwrap();
    text["clips"][0]["sounds"][0]["reading"]["gain_tenths"] = json!(-200);
    text["clips"][1]["sounds"][0]["reading"]["gain_tenths"] = json!(-600);
    band.project = Project::from_text(&text.to_string()).unwrap();
    let mut expected = vec![[0.05, -0.025]; BEAT];
    expected.resize(2 * BEAT, [0.0; 2]);
    expected.resize(3 * BEAT, [0.5, -0.25]);
    for engine in [Which::Reference, Which::Live] {
        assert_same(&band.heard(engine, None, expected.len()), &expected);
    }
    let printed = headless::export(&band.project.song(RATE).unwrap(), band.rig(), q(3, 1)).unwrap();
    assert_same(&printed.mix[..expected.len()], &expected);
    assert_same(&printed.stems[0][..expected.len()], &expected);
}

#[test]
fn a_gain_alone_cannot_fix_the_duration_when_the_tempo_changes() {
    let mut pcm = vec![[0.25, 0.5]; 96_000];
    pcm[47_999] = [0.75, 0.25];
    let mut band = Band::new(1, vec![Sound::new(RATE, pcm)]);
    let clip = band.clip(0, 1);
    band.place(0, clip, q(0, 1), q(1, 1));
    let mut text: Value = serde_json::from_str(&band.project.to_text()).unwrap();
    text["clips"][0]["sounds"][0]["reading"]["gain_tenths"] = json!(-200);
    band.project = Project::from_text(&text.to_string()).unwrap();
    band.project.speed = q(60, 1);
    let mut expected = vec![[0.025, 0.05]; 48_000];
    expected[47_999] = [0.075, 0.025];
    for engine in [Which::Reference, Which::Live] {
        assert_same(&band.heard(engine, None, expected.len()), &expected);
    }
}

#[test]
fn a_level_change_hands_over_without_a_dip_and_undo_restores_the_old_file_frame() {
    use model::ClipGain;
    use project::{History, SoundChange, SoundSettings};

    let mut pcm = vec![[0.5, -0.25]; 120_000];
    pcm[..1_000].fill([1.0; 2]);
    let mut band = Band::new(1, vec![Sound::new(RATE, pcm)]);
    let clip = band.clip(0, 4);
    band.project.clips[0].sounds[0].reading.from = Exact::whole(1_000);
    band.place(0, clip, q(0, 1), q(4, 1));
    let mut live = super::Stand::new(&band);
    live.play(6);
    let mut history = History::new(band.project.clone());
    let change = SoundSettings {
        gain: ClipGain::from_tenths(-200),
        ..SoundSettings::default()
    };
    let plan = band
        .project
        .edit_sound(0, None, RATE, SoundChange::Set(change))
        .unwrap();
    history.edit("Gain", |project| project.apply(&plan));
    band.project = history.now().clone();
    live.change(&band);
    live.play(9);
    let mid = live.song().len();
    assert_same(&live.song()[mid - 480..mid], &[[0.05, -0.025]; 480]);
    assert!(history.undo());
    band.project = history.now().clone();
    live.change(&band);
    live.play(12);
    let heard = live.song();
    assert_same(&heard[..480], &[[0.5, -0.25]; 480]);
    assert_same(&heard[heard.len() - 480..], &[[0.5, -0.25]; 480]);
    for frames in heard.windows(2) {
        // A linear 64-frame transition steps by 0.45 / 64.
        assert!((0.05..=0.5).contains(&frames[1][0]), "{frames:?}");
        assert!((frames[1][0] - frames[0][0]).abs() < 0.0071, "{frames:?}");
    }
}

#[test]
fn a_launch_removed_during_a_take_keeps_a_quieter_backwards_reading_in_capture() {
    use model::{ClipGain, Speed};
    use project::{Edit, Row, Slot};

    let mut pcm = vec![[1.0; 2]; 50_000];
    pcm[7..48_007].fill([0.5, 0.25]);
    pcm[48_006] = [0.75, 0.5];
    let raw = Sound::new(96_000, pcm);
    let file = Sound::new(RATE, vec![[0.0; 2]; 25_000]).with_original(raw);
    let mut band = Band::new(1, vec![file]);
    band.project.sounds[0].rate = 96_000;
    band.project.sounds[0].frames = 50_000;
    let slot = band.clip(0, 2);
    let piece = &mut band.project.clips[slot as usize].sounds[0];
    piece.reading = Reading {
        speed: Speed::new(1, 2).unwrap(),
        gain: ClipGain::from_tenths(-200).unwrap(),
        backwards: true,
        fade_out: lasts(3),
        ..between(piece.reading.sound, 7, 48_007)
    };
    band.project.scenes = vec![Row {
        slots: vec![Slot::Clip(slot)],
        ..Row::default()
    }]
    .into();
    let mut live = super::Stand::new(&band);
    live.play(1);
    let launch = live
        .player
        .launch(
            &band.project.scene(0).unwrap(),
            headless::Quantize::Beats(1),
        )
        .unwrap();
    assert_eq!(launch.position, q(1, 1));
    live.play(80);
    band.project.apply(&Edit::RemoveScene(0));
    live.change(&band);
    live.play(175);
    let end = q(5, 1);
    let mut expected = vec![[0.0; 2]; BEAT];
    for _ in 0..2 {
        expected.push([0.075, 0.05]);
        expected.extend(std::iter::repeat_n([0.05, 0.025], 47_997));
        expected.push([0.025, 0.0125]);
        expected.push([0.0; 2]);
    }
    assert_same(&live.song()[..expected.len()], &expected);
    for take in [
        live.player.capture(end).unwrap(),
        live.player.take(end).unwrap(),
    ] {
        let saved = band
            .project
            .try_with_recorded(&take, &std::collections::HashMap::new())
            .unwrap();
        let replay = Band {
            project: Project::from_text(&saved.to_text()).unwrap(),
            sounds: band.sounds.clone(),
        };
        let printed =
            headless::export(&replay.project.song(RATE).unwrap(), replay.rig(), end).unwrap();
        assert_same(&printed.mix[..expected.len()], &expected);
        assert_same(&printed.stems[0][..expected.len()], &expected);
    }
}

#[test]
fn the_loudest_setting_reaches_the_mix_and_stem_above_full_scale() {
    let mut band = Band::new(1, vec![Sound::new(RATE, vec![[1.0, -0.75]; BEAT])]);
    let clip = band.clip(0, 1);
    band.project.clips[0].sounds[0].reading.gain = model::ClipGain::LOUDEST;
    band.place(0, clip, q(0, 1), q(1, 1));
    let printed = headless::export(&band.project.song(RATE).unwrap(), band.rig(), q(1, 1)).unwrap();
    // 10^(6/20) and -3/4 of that, evaluated in decimal. The sample
    // multiplier is rounded once and the product once more.
    for output in [&printed.mix, &printed.stems[0]] {
        for &[left, right] in &output[..BEAT] {
            assert!((f64::from(left) - 1.995_262_314_968_879_5).abs() < 0.000_000_2);
            assert!((f64::from(right) + 1.496_446_736_226_659_7).abs() < 0.000_000_2);
        }
    }
}

#[test]
fn a_silent_cut_leaves_every_attack_and_release_on_the_track() {
    let mut band = Band::new(1, vec![Sound::new(RATE, vec![[0.75; 2]; BEAT])]);
    let clip = band.clip(0, 1);
    band.place(0, clip, q(0, 1), q(1, 1));
    band.project.clips[0].sounds[0].reading.gain = model::ClipGain::SILENT;
    band.project.tracks[0].devices = vec![project::Device::new("kick", project::Settings::new())];
    band.project.clips[0].notes = vec![project::Note {
        at: q(1, 4),
        length: q(1, 8),
        key: 36,
        ..project::Note::default()
    }];
    let events = band.project.song(RATE).unwrap();
    let played = model::Performance::new(&events)
        .play(&events, 0, timing::Occurrence::new(24_000))
        .unwrap();
    assert_eq!(played.notes.len(), 2);
    assert_eq!(played.notes[0].0.get(), 6_000);
    assert_eq!(played.notes[1].0.get(), 9_000);
    for engine in [Which::Reference, Which::Live] {
        let heard = band.heard(engine, None, BEAT);
        assert_same(&heard[..6_000], &vec![[0.0; 2]; 6_000]);
        assert!(heard[6_000..].iter().any(|f| f[0].abs() > 0.01));
    }
}
