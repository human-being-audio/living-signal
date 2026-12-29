//! Two different stereo files, one track and a single ramp.

use headless::{Frame, Which, export};
use project::{Cut, Exact, Project, Reading};
use serde_json::{Value, json};
use sound::Sound;

use super::{BEAT, Band, FADE, RATE, assert_same, between, lasts, q};

const N: usize = 16_385;
const MID: usize = BEAT + 8_192;

fn files(a: Frame, b: Frame) -> Band {
    let first = Sound::new(RATE, vec![a; BEAT + N]);
    let second = Sound::new(RATE, vec![b; BEAT]);
    let mut band = Band::new(1, vec![first, second]);
    for (number, sound) in band.project.sounds.iter_mut().enumerate() {
        sound.file = format!("Source{number}.wav");
        sound.hash = format!("{:02x}", number + 1).repeat(32);
    }
    let clip = band.clip(0, 2);
    band.place(0, clip, q(0, 1), q(2, 1));
    band.project.clips[0].sounds.push(Cut {
        reading: Reading {
            fade_in: lasts(16_385),
            ..between(band.sounds[1].0, 0, 24_000)
        },
        at: q(1, 1),
        ..Cut::default()
    });
    band
}

fn joined(a: Frame, b: Frame) -> Band {
    let mut band = files(a, b);
    // Written independently of the editor.
    let mut text: Value = serde_json::from_str(&band.project.to_text()).expect("a song");
    let first = text["clips"][0]["sounds"][0]["reading"].clone();
    text["clips"][0]["sounds"][1]["join"] = json!({"reading":first, "before":"1", "tag":"left"});
    band.project = Project::from_text(&text.to_string()).expect("two sounds");
    band
}

fn stereo() -> Band {
    joined([0.25, 0.0], [0.0, 0.25])
}

fn expected() -> Vec<Frame> {
    let mut frames = vec![[0.25, 0.0]; BEAT];
    for i in 0..=16_384_u16 {
        let right = f32::from(i) / 65_536.0;
        frames.push([0.25 - right, right]);
    }
    frames.resize(2 * BEAT, [0.0, 0.25]);
    frames
}

fn all(band: &Band, from: usize, want: &[Frame]) {
    let end = from + want.len();
    for engine in [Which::Live, Which::Reference] {
        let heard = band.heard(engine, None, end);
        assert_same(&heard[from..], want);
    }
    let song = band.project.song(RATE).expect("it plays");
    let file = export(&song, band.rig(), q(2, 1)).expect("a mix and a stem");
    assert_same(&file.mix[from..end], want);
    assert_same(&file.stems[0][from..end], want);
}

#[test]
fn both_sides_of_a_crossfade_reach_the_mix_and_the_stem() {
    let band = stereo();
    all(&band, 0, &expected());
    let text = band.project.to_text();
    assert!(text.contains("\"tag\": \"left\""));
    assert_eq!(Project::from_text(&text).unwrap(), band.project);
}

#[test]
fn two_equal_takes_stay_at_unity_across_the_whole_join() {
    let same = [0.25, -0.125];
    let band = joined(same, same);
    all(&band, 0, &vec![same; 2 * BEAT]);
}

#[test]
fn a_crop_into_the_ramp_keeps_both_file_origins() {
    let mut band = stereo();
    let mut p = band.project.tracks[0].placements[0];
    p.offset = q(32_192, 24_000);
    p.length = q(15_808, 24_000);
    band.project.tracks[0].placements[0] = p;
    let edit = band.project.crop(&[(0, p)]).unwrap();
    band.project.apply(&edit);
    assert_eq!(band.project.clips[1].sounds.len(), 1);
    band.project = Project::from_text(&band.project.to_text()).unwrap();
    all(&band, FADE, &expected()[MID + FADE..]);
}

#[test]
fn one_missing_file_leaves_the_other_gain_alone() {
    for side in [0, 1] {
        let mut band = stereo();
        band.sounds.remove(side);
        let mut want = expected();
        for frame in &mut want {
            frame[side] = 0.0;
        }
        all(&band, 0, &want);
    }
}

#[test]
fn stopping_in_a_crossfade_stops_both_parts_together() {
    let mut band = stereo();
    band.project.tracks[0].placements[0].length = q(32_192, 24_000);
    let mut want = expected();
    for (frame, level) in want[MID..].iter_mut().zip((0..64_u8).rev()) {
        *frame = frame.map(|s| s * f32::from(level) / 64.0);
    }
    want[MID + FADE..].fill([0.0; 2]);
    all(&band, 0, &want);
}

#[test]
fn an_ordinary_fade_does_not_ask_the_player_to_hold_the_first_sound() {
    let band = files([0.25, 0.0], [0.0, 0.25]);
    let mut want = expected();
    for (frame, level) in want[BEAT..].iter_mut().zip((0..64_u8).rev()) {
        frame[0] = f32::from(level) / 256.0;
    }
    for frame in &mut want[BEAT + FADE..] {
        frame[0] = 0.0;
    }
    all(&band, 0, &want);
}

#[test]
fn the_incoming_window_sets_one_length_for_both_converted_files() {
    use sound::{Recording, write};
    let mut band = stereo();
    let mut samples = vec![];
    for (i, (rate, count)) in [(96_000, 80_770), (44_100, 22_050)].into_iter().enumerate() {
        let source = super::Dice(55 + count).noise(usize::try_from(count).unwrap());
        let file = Recording::read(&write(rate, source.whole().unwrap()))
            .unwrap()
            .at(RATE)
            .unwrap();
        band.project.sounds[i].rate = rate;
        band.project.sounds[i].frames = count;
        band.sounds[i].1 = file.clone();
        samples.push(file);
    }
    // 80,770 frames become 40,385. Both end exactly at the file edge.
    // 15,054 at 44,100 convert to 16,385.306... at 48,000.
    let [first, second] = [0, 1].map(|sound: usize| band.sounds[sound].0);
    let a = Reading {
        backwards: true,
        ..between(first, 0, 80_770)
    };
    let cuts = &mut band.project.clips[0].sounds;
    cuts[0].reading = a.clone();
    cuts[1].crossfade.as_mut().unwrap().reading = a;
    cuts[1].reading = Reading {
        backwards: true,
        fade_in: Exact::new(15_054, 44_100).unwrap(),
        ..between(second, 0, 22_050)
    };
    let mut want = samples[0]
        .whole()
        .unwrap()
        .iter()
        .rev()
        .take(BEAT)
        .copied()
        .collect::<Vec<_>>();
    for i in 0..24_000_u16 {
        let g = f64::from(i.min(16_384)) / 16_384.0;
        let j = usize::from(i);
        let old = samples[0].whole().unwrap()[16_384_usize.saturating_sub(j)];
        let new = samples[1].whole().unwrap()[23_999 - j];
        #[expect(clippy::cast_possible_truncation, reason = "round once at output")]
        let mixed = std::array::from_fn(|channel| {
            (g * f64::from(new[channel]) + (1.0 - g) * f64::from(old[channel])) as f32
        });
        want.push(mixed);
    }
    band.project = Project::from_text(&band.project.to_text()).unwrap();
    all(&band, 0, &want);
}

#[test]
fn splitting_inside_the_ramp_during_playback_does_not_repeat_either_sound() {
    let mut band = stereo();
    let mut stage = super::Stand::new(&band);
    stage.play(59);
    assert!((BEAT..MID).contains(&stage.song().len()));
    let p = band.project.tracks[0].placements[0];
    let edit = band
        .project
        .phrase(
            &[(0, p)],
            project::Phrase::Split {
                at: q(32_192, 24_000),
            },
        )
        .unwrap();
    band.project.apply(&edit);
    stage.change(&band);
    stage.play(50);
    let want = expected();
    assert_same(&stage.song()[..2 * BEAT], &want);
    all(&band, 0, &want);
}

#[test]
fn a_launch_keeps_the_pair_after_its_slot_is_removed() {
    let mut band = stereo();
    band.project.tracks[0].placements.clear();
    band.project.scenes.push(project::Row {
        slots: vec![project::Slot::Clip(0)],
        ..project::Row::default()
    });
    let mut stage = super::Stand::new(&band);
    stage.play(1);
    let scene = band.project.scene(0).unwrap();
    let launch = stage
        .player
        .launch(&scene, super::Quantize::Beats(1))
        .unwrap();
    assert_eq!(launch.position, q(1, 1));
    stage.play(108);
    band.project.apply(&project::Edit::RemoveScene(0));
    stage.change(&band);
    stage.play(50);
    assert_same(&stage.song()[BEAT..3 * BEAT], &expected());
}

fn separate() -> Band {
    let mut band = files([0.25, 0.0], [0.0, 0.25]);
    band.project.clips[0].sounds.truncate(1);
    band.project.tracks[0].placements[0].length = q(1, 1);
    let second = band.clip(1, 1);
    band.place(0, second, q(1, 1), q(1, 1));
    band
}

fn change(band: &mut Band, frames: u64) {
    let selected: Vec<_> = band.project.tracks[0]
        .placements
        .iter()
        .map(|&p| (0, p))
        .collect();
    let draft = band
        .project
        .crossfade(&selected, RATE)
        .expect("two adjacent files");
    band.project
        .apply(&draft.edit(frames).expect("a length that fits"));
}

#[test]
fn an_edit_during_playback_changes_only_the_shared_ramp() {
    let mut band = separate();
    let mut stage = super::Stand::new(&band);
    stage.play(17);
    change(&mut band, 16_385);
    stage.change(&band);
    stage.play(90);
    let want = expected();
    assert_same(&stage.song()[..2 * BEAT], &want);
    band.project = Project::from_text(&band.project.to_text()).unwrap();
    all(&band, 0, &want);
    change(&mut band, 2);
    let mut short = vec![[0.25, 0.0]; BEAT + 1];
    short.resize(2 * BEAT, [0.0, 0.25]);
    all(&band, 0, &short);
    change(&mut band, 0);
    let mut cut = vec![[0.25, 0.0]; BEAT];
    for i in (0..64_u8).rev() {
        cut.push([f32::from(i) / 256.0, 0.25]);
    }
    cut.resize(2 * BEAT, [0.0, 0.25]);
    all(&band, 0, &cut);
}

#[test]
fn editing_a_reversed_incoming_take_midway_preserves_both_file_positions() {
    let mut band = separate();
    let left = super::Dice(72).noise(BEAT + N);
    let right = super::Dice(73).noise(2 * BEAT);
    band.sounds[0].1 = left.clone();
    band.sounds[1].1 = right.clone();
    band.project.sounds[1].frames = 48_000;
    band.project.clips[1].length = q(2, 1);
    band.project.tracks[0].placements[1].offset = q(1, 2);
    band.project.clips[1].sounds[0].reading = Reading {
        backwards: true,
        ..between(band.sounds[1].0, 0, 48_000)
    };
    change(&mut band, 16_385);
    let mut want = left.whole().unwrap()[..BEAT].to_vec();
    for i in 0..24_000_u16 {
        let g = f64::from(i.min(16_384)) / 16_384.0;
        let j = usize::from(i);
        let old = left
            .whole()
            .unwrap()
            .get(BEAT + j)
            .copied()
            .unwrap_or_default();
        let new = right.whole().unwrap()[35_999 - j];
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the file contains single precision samples"
        )]
        let mixed = std::array::from_fn(|side| {
            (f64::from(old[side]) * (1.0 - g) + f64::from(new[side]) * g) as f32
        });
        want.push(mixed);
    }
    all(&band, 0, &want);
}

#[test]
fn gain_is_per_side_and_never_changes_the_shared_crossfade_weights() {
    for (tenths, level) in [(-400, 0.0025_f32), (-600, 0.0)] {
        let mut band = stereo();
        let mut text: Value = serde_json::from_str(&band.project.to_text()).unwrap();
        let cuts = &mut text["clips"][0]["sounds"];
        cuts[0]["reading"]["gain_tenths"] = json!(-200);
        cuts[1]["join"]["reading"]["gain_tenths"] = json!(-200);
        cuts[1]["reading"]["gain_tenths"] = json!(tenths);
        band.project = Project::from_text(&text.to_string()).unwrap();
        // Each channel contains just one side. A 20 dB cut divides
        // the sample by ten, and a 40 dB cut divides it by a hundred.
        let mut expected = vec![[0.025, 0.0]; BEAT];
        for i in 0..=16_384_u16 {
            let mix = f32::from(i) / 16_384.0;
            expected.push([0.025 * (1.0 - mix), level * mix]);
        }
        expected.resize(2 * BEAT, [0.0, level]);
        all(&band, 0, &expected);
    }
}
