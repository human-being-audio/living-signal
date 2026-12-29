//! Compare the notes to the original recording, without resampling
//! the expected output or using a second instance of the instrument.

#[path = "sampler/past.rs"]
mod past;

use std::path::Path;

use headless::{
    Built, Frame, Quantize, Session, Setup, Which, build_for, build_ready, export, sampler,
};
use project::{Clip, Device, Exact, Note, Placement, Project, Reading, Sound, Track};
use sound::Sound as Audio;
use timing::Quarters;
use touch::{Tuning, Velocity};

const RATE: u32 = 48_000;
const LIVE: Setup = Setup {
    ahead: 2400,
    from: Quarters::ZERO,
    looping: None,
    warm_up: Some(480_000),
    engine: Which::Live,
};

fn q(frame: i64) -> Quarters {
    Quarters::new(frame, 24_000).expect("at 120 bpm")
}

fn note(at: i64, length: i64, key: u8) -> Note {
    Note {
        at: q(at),
        length: q(length),
        key,
        ..Note::default()
    }
}

fn track(rate: u32, frames: u64, notes: Vec<Note>) -> Project {
    let file = Sound::new(Path::new("Bass.wav"), "ab".repeat(32), (rate, frames, 2));
    let device = Device::sampler(Reading::new(file.id, 0));
    let clip = Clip {
        length: q(24_000),
        notes,
        ..Clip::default()
    };
    let placed = Placement {
        length: q(24_000),
        ..Placement::default()
    };
    let track = Track {
        devices: vec![device],
        placements: vec![placed],
        ..Track::default()
    };
    Project {
        speed: Quarters::whole(120),
        sounds: vec![file].into(),
        clips: vec![clip].into(),
        tracks: vec![track].into(),
        ..Project::default()
    }
}

fn build(p: &Project, audio: &Audio) -> Built {
    let file = |id| (id == p.sounds[0].id.get()).then(|| audio.clone());
    let built = build_for(p, RATE, None, (&|_, _| None, &file)).expect("a playable graph");
    assert_eq!(built.missing, []);
    built
}

fn start(p: &Project, audio: &Audio, engine: Which) -> Session {
    let setup = Setup { engine, ..LIVE };
    Session::new(p.song(RATE).expect("valid"), build(p, audio).rig, setup).expect("it plays")
}

fn advance(s: &mut Session, n: usize, block: u32) {
    let mut left = u32::try_from(n).expect("a short song");
    while left > 0 {
        let now = left.min(block);
        s.render(now).expect("no gap");
        left -= now;
    }
}

fn heard(p: &Project, audio: &Audio, engine: Which, n: usize, block: u32) -> Vec<Frame> {
    let mut s = start(p, audio, engine);
    let wait = s.wait().get() as usize;
    advance(&mut s, n + wait, block);
    s.heard()[wait..].to_vec()
}

fn same(expected: &[Frame], heard: &[Frame]) {
    assert_eq!(expected.len(), heard.len());
    assert!(expected.iter().any(|s| s[0].abs() > 0.01));
    for (i, (a, b)) in expected.iter().zip(heard).enumerate() {
        assert_eq!(
            a.map(f32::to_bits),
            b.map(f32::to_bits),
            "frame {i}: {a:?} vs {b:?}"
        );
    }
}

fn compare(p: &Project, audio: &Audio, expected: &[Frame]) {
    let reopened = Project::from_text(&p.to_text()).expect("saved");
    for (engine, block) in [(Which::Reference, 37), (Which::Live, 256)] {
        same(
            expected,
            &heard(&reopened, audio, engine, expected.len(), block),
        );
    }
    let song = reopened.song(RATE).expect("score");
    let printed = export(&song, build(&reopened, audio).rig, q(24_000)).expect("export");
    same(expected, &printed.mix[..expected.len()]);
    same(expected, &printed.stems[0][..expected.len()]);
}

fn marker(n: u16) -> Frame {
    [f32::from(n + 1) / 512., -f32::from(n + 2) / 1024.]
}

#[test]
fn an_octave_down_on_a_ninety_six_kilohertz_recording_reads_the_original_backwards() {
    let mut p = track(96_000, 10000, vec![note(47, 500, 48)]);
    let r = p.tracks[0].devices[0].reading.as_mut().unwrap();
    r.from = Exact::whole(8000);
    r.to = Some(Exact::whole(8257));
    r.backwards = true;
    let mut file = vec![[1.; 2]; 10_000];
    for n in 0..257 {
        file[8000 + usize::from(n)] = marker(n);
    }
    let mut expected = vec![[0.; 2]; 800];
    for n in 0..257 {
        expected[47 + usize::from(n)] = marker(256 - n);
    }
    let view = Audio::new(48_000, vec![[-1.; 2]; 5000]);
    let audio = view.with_original(Audio::new(96_000, file));
    compare(&p, &audio, &expected);
}

#[test]
fn gate_fades_only_the_held_note_and_the_next_strike_can_ring() {
    let mut p = track(RATE, 256, vec![note(0, 33, 60), note(49, 16, 60)]);
    let key = p.tracks[0].devices[0].id;
    p.controls.push(project::Control {
        name: "One shot".into(),
        turns: project::Address::new(key, "one_shot"),
        steps: vec![
            project::Step::new(q(0), 0.),
            project::Step::new(q(49), 1.),
            project::Step::new(q(52), 0.),
        ],
        ..project::Control::default()
    });
    let mut expected = vec![[0.; 2]; 400];
    expected[..33].fill([0.25, -0.125]);
    for n in 0_u8..64 {
        let v = f32::from(63 - n) / 256.;
        expected[33 + usize::from(n)] = [v, -v * 0.5];
    }
    for frame in &mut expected[49..305] {
        frame[0] += 0.25;
        frame[1] -= 0.125;
    }
    compare(&p, &Audio::new(RATE, vec![[0.25, -0.125]; 256]), &expected);
}

#[test]
fn root_tune_transposition_speed_and_velocity_are_all_heard_once() {
    let mut hit = note(128, 600, 50);
    hit.tuning = Tuning::new(1 << 24);
    hit.velocity = Velocity::new(0x6666);
    let mut p = track(RATE, 256, vec![hit]);
    let mut sampler = p.tracks[0].devices.remove(0);
    sampler.settings.insert("root".into(), 60.into());
    sampler.settings.insert("tune".into(), (-250).into());
    sampler.reading.as_mut().unwrap().speed = model::Speed::new(1, 2).unwrap();
    let mut layer = project::Layer::new("Up");
    layer.transpose = 24;
    let low = project::Layer::new("Sound");
    let s = sampler.inside(&low);
    p.tracks[0].devices = vec![
        Device::rack(project::racks::NOTES, vec![layer]),
        Device::rack(project::racks::INSTRUMENT, vec![low]),
        s,
    ];
    // 50 + 24 - 60 + 0.5 - 2.5 = 12. Double pitch at half speed.
    let mut expected = vec![[0.; 2]; 600];
    for n in 0..256 {
        expected[128 + usize::from(n)] = marker(n).map(|v| v * 0.25);
    }
    compare(
        &p,
        &Audio::new(RATE, (0..256).map(marker).collect()),
        &expected,
    );
}

#[test]
fn a_launched_phrase_can_be_captured_reopened_and_printed_sample_for_sample() {
    let audio = Audio::new(RATE, (0..256).map(marker).collect());
    let mut p = track(
        RATE,
        256,
        vec![note(0, 500, 60), note(1000, 400, 60), note(2591, 300, 60)],
    );
    p.tracks[0].placements.clear();
    let scene = model::Scene(vec![model::Action::Launch(model::ClipId::new(0))]);
    let mut expected = vec![[0.; 2]; 12_000];
    // At frame 3000 both engines have committed 2400 more frames.
    for at in [5400, 6400, 7991] {
        for n in 0..256 {
            expected[at + usize::from(n)] = marker(n);
        }
    }
    for engine in [Which::Reference, Which::Live] {
        let mut s = start(&p, &audio, engine);
        let wait = s.wait().get() as usize;
        advance(&mut s, 3000, 256);
        let start = s.launch(&scene, Quantize::Off).unwrap();
        assert_eq!(start.position, q(5400));
        advance(&mut s, 9000 + wait, 192);
        same(&expected, &s.heard()[wait..]);
        let take = s.capture(q(12_000)).unwrap();
        let captured = p.with_take(&take);
        assert_eq!(captured.tracks[0].placements[0].at, q(5400));
        compare(&captured, &audio, &expected);
    }
}

#[test]
fn a_worker_reply_only_fits_its_file_range_and_direction() {
    let audio = Audio::new(RATE, (0..256).map(marker).collect());
    let other = Audio::new(RATE, vec![[0.5; 2]; 256]);
    let p = track(RATE, 256, vec![note(0, 500, 60)]);
    let find = |_| Some(audio.clone());
    let requests = sampler::requests(&p, &find).unwrap();
    assert_eq!(requests.len(), 1);
    let prepared = requests.values().next().unwrap().prepare().unwrap();
    let held = |p: &Project, file: &Audio| {
        build_ready(
            p,
            RATE,
            None,
            (&|_, _| None, &|_| Some(file.clone())),
            &std::collections::BTreeMap::new(),
            &|_| Some(prepared.clone()),
        )
        .unwrap()
        .missing
    };
    assert_eq!(held(&p, &audio), []);
    assert_eq!(held(&p, &other), [(0, 0)]);
    let mut changed = p.clone();
    changed.tracks[0].devices[0]
        .reading
        .as_mut()
        .unwrap()
        .backwards = true;
    assert_eq!(held(&changed, &audio), [(0, 0)]);
    let mut changed = p.clone();
    changed.tracks[0].devices[0].reading.as_mut().unwrap().from = Exact::whole(1);
    assert_eq!(held(&changed, &audio), [(0, 0)]);
    let mut changed = p.clone();
    changed.tracks[0].devices[0].reading.as_mut().unwrap().speed = model::Speed::new(2, 1).unwrap();
    assert_eq!(held(&changed, &audio), []);
}

#[test]
fn missing_truncated_resampled_and_unreadable_sources_have_no_fallback() {
    let p = track(RATE, 256, vec![note(0, 500, 60)]);
    for file in [
        None,
        Some(Audio::new(44_100, vec![[0.2; 2]; 256])),
        Some(Audio::new(RATE, vec![[0.2; 2]; 255])),
        Some(Audio::new(RATE, vec![[0.2; 2]; 257])),
        Some(Audio::new(RATE, vec![[0.2; 2]; 256]).playback_only()),
        Some(Audio::new(RATE, vec![[f32::NAN; 2]; 256])),
    ] {
        let built = build_for(&p, RATE, None, (&|_, _| None, &|_| file.clone())).unwrap();
        assert_eq!(built.missing, [(0, 0)]);
        let mut s = Session::new(p.song(RATE).unwrap(), built.rig, LIVE).unwrap();
        advance(&mut s, 5000, 256);
        assert!(
            s.heard()
                .iter()
                .all(|sample| sample.map(f32::to_bits) == [0; 2])
        );
    }
}

#[test]
fn a_long_recording_is_ready_inside_the_file_before_a_reversed_strike() {
    use sound::{PAGE, Pages, write};
    let mut file = vec![[0.75; 2]; 1_100_000];
    let mut expected = vec![[0.; 2]; 1200];
    for n in 0..512_u16 {
        file[1_072_110 + usize::from(n)] = marker(n);
        expected[511 - usize::from(n)] = marker(n);
    }
    let data = write(48_000, &file);
    let n = data.len() as u64;
    let pages = Pages::new(PAGE * 8 * 64);
    let file = Audio::long(Box::new(std::io::Cursor::new(data)), n, RATE, &pages).unwrap();
    let mut p = track(RATE, 1_100_000, vec![note(0, 600, 60)]);
    let r = p.tracks[0].devices[0].reading.as_mut().unwrap();
    r.from = Exact::whole(1_072_110);
    r.to = Some(Exact::whole(1_072_622));
    r.backwards = true;
    compare(&p, &file, &expected);
    assert_eq!(file.missed(), 0);
}

#[test]
fn a_held_sample_keeps_its_pitch_and_place_across_a_graph_change() {
    let data: Vec<_> = (1_u16..=24_000)
        .map(|n| [f32::from(n) / 32768.; 2])
        .collect();
    let audio = Audio::new(RATE, data.clone());
    let mut p = track(RATE, 24_000, vec![note(0, 23_000, 60)]);
    let (mut player, mut stage) =
        headless::Player::live(p.song(RATE).unwrap(), build(&p, &audio).rig, LIVE).unwrap();
    let wait = player.wait().get() as usize;
    let mut samples = vec![[0.; 2]; wait + 22_000];
    for (i, block) in samples.chunks_mut(256).enumerate() {
        if i == 20 {
            p.tracks[0].devices[0]
                .settings
                .insert("root".into(), 72.into());
            player.set_bases(&headless::Bases::of(&p));
            let mut delay = Device::new("lookahead", project::Settings::new());
            delay.settings.insert("frames".into(), 700.into());
            p.tracks[0].devices.push(delay);
            player.change(build(&p, &audio).rig).unwrap();
        }
        for _ in 0..if player.is_changing() { 20 } else { 1 } {
            player.keep_up().unwrap();
        }
        stage.play(block);
    }
    assert_eq!(player.health(), engine::Health::default());
    assert!(player.changed_at().is_some());
    same(&data[..22000], &samples[wait..]);
}

#[test]
fn two_chains_share_one_keyboard_but_each_starts_its_own_notes() {
    use std::{cell::Cell, collections::BTreeMap};
    let audio = Audio::new(RATE, (0..256).map(marker).collect());
    let mut p = track(RATE, 256, vec![note(0, 1, 60)]);
    let first = project::Layer::new("One");
    let second = project::Layer::new("Two");
    let mut rack = Device::rack(
        project::racks::INSTRUMENT,
        vec![first.clone(), second.clone()],
    );
    let gate = p.tracks[0].devices.remove(0).inside(&first);
    let shot = Device::sampler(Reading::new(p.sounds[0].id, 0)).inside(&second);
    let mut knob = project::Macro::new("Ring");
    knob.value = 1.;
    knob.routes
        .push(project::Push::new(shot.id, "one_shot", 0., 1.));
    rack.rack.as_mut().unwrap().macros = vec![knob];
    p.tracks[0].devices = vec![rack, gate, shot];
    let find = |_| Some(audio.clone());
    let count = Cell::new(0);
    let prepare = |request: &sampler::Request| {
        count.set(count.get() + 1);
        request.prepare().ok()
    };
    assert_eq!(sampler::requests(&p, &find).unwrap().len(), 1);
    let built = build_ready(
        &p,
        RATE,
        None,
        (&|_, _| None, &find),
        &BTreeMap::new(),
        &prepare,
    )
    .unwrap();
    assert_eq!(count.get(), 1);
    let mut expected = vec![[0.; 2]; 300];
    for n in 0..256_u16 {
        let gain = f32::from(64_u16.saturating_sub(n)) / 64.;
        expected[usize::from(n)] = marker(n).map(|v| v + v * gain);
    }
    let mut s = Session::new(p.song(RATE).unwrap(), built.rig, LIVE).unwrap();
    let wait = s.wait().get() as usize;
    advance(&mut s, 300 + wait, 256);
    same(&expected, &s.heard()[wait..]);
    compare(&p, &audio, &expected);
}

#[test]
fn replacing_a_held_sample_keeps_both_selections_on_their_own_clock() {
    let ramp: Vec<_> = (0_u16..24_000)
        .map(|i| [f32::from(i + 1) / 32768., -0.125])
        .collect();
    let audio = Audio::new(RATE, ramp.clone());
    let mut opposite = ramp.clone();
    for v in &mut opposite {
        *v = [-v[0], v[0]];
    }
    let other = Audio::new(RATE, opposite.clone());
    for swap in 0..4 {
        let mut p = track(RATE, 24_000, vec![note(0, 23_000, 60)]);
        let (mut player, mut stage) =
            headless::Player::live(p.song(RATE).unwrap(), build(&p, &audio).rig, LIVE).unwrap();
        let wait = player.wait().get() as usize;
        let mut new = ramp.clone();
        let r = p.tracks[0].devices[0].reading.as_mut().unwrap();
        let file = match swap {
            0 => {
                new.clone_from(&opposite);
                &other
            }
            1 => {
                r.backwards = true;
                new.reverse();
                &audio
            }
            2 => {
                r.from = Exact::whole(2317);
                r.to = Some(Exact::whole(19_900));
                new = ramp[2317..19_900].to_vec();
                &audio
            }
            _ => {
                r.gain = model::ClipGain::SILENT;
                new.clear();
                &audio
            }
        };
        let mut samples = vec![[0.; 2]; wait + 22_000];
        for (i, block) in samples.chunks_mut(256).enumerate() {
            if i == 20 {
                player.change(build(&p, file).rig).unwrap();
            }
            for _ in 0..if player.is_changing() { 20 } else { 1 } {
                player.keep_up().unwrap();
            }
            stage.play(block);
        }
        assert_eq!(player.health(), engine::Health::default());
        let landed = usize::try_from(player.changed_at().unwrap().get()).unwrap();
        assert!((5120..15000).contains(&landed));
        for (i, got) in samples[wait..].iter().enumerate() {
            let next = new.get(i).copied().unwrap_or_default();
            let expected = if i < landed {
                ramp[i]
            } else if i >= landed + 256 {
                next
            } else {
                let fraction = f32::from(u16::try_from(i + 1 - landed).unwrap()) / 256.;
                let old = ramp[i];
                std::array::from_fn(|side| old[side] + (next[side] - old[side]) * fraction)
            };
            assert_eq!(
                got.map(f32::to_bits),
                expected.map(f32::to_bits),
                "{swap} at {i}, lands {landed}"
            );
        }
    }
}
