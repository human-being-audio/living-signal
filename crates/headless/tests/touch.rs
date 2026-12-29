//! What our own instruments make of how hard a key is played.

use std::f32::consts::TAU;

use headless::{Session, Setup, build};
use project::{Clip, Device, Note, Placement, Project, Settings, Track};
use timing::Quarters;
use touch::{Tuning, Velocity};

const RATE: u32 = 48_000;

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

/// At 120 BPM, so a beat is 24,000 frames.
fn note(at: i64, length: i64, key: u8) -> Note {
    Note {
        at: q(at, 4),
        length: q(length, 4),
        key,
        ..Note::default()
    }
}

/// What comes out if one instrument plays this for two seconds. Both sides are the
/// same.
fn heard(kind: &str, notes: Vec<Note>) -> Vec<f32> {
    let clip = Clip {
        length: q(4, 1),
        notes,
        ..Clip::default()
    };
    let instrument = Device::new(kind, Settings::new());
    let placement = Placement {
        clip: 0,
        at: q(0, 1),
        length: q(4, 1),
        offset: q(0, 1),
        ..Placement::default()
    };
    let track = Track {
        placements: vec![placement],
        devices: vec![instrument],
        ..Track::default()
    };
    let project = Project {
        clips: vec![clip].into(),
        tracks: vec![track].into(),
        ..Project::default()
    };
    let rig = build(&project, RATE).expect("it can be built").rig;
    let song = project.song(RATE).expect("it plays");
    let mut session = Session::new(song, rig, Setup::default()).expect("it fits");
    for _ in 0..96 {
        session.render(1_000).expect("nothing goes wrong");
    }
    let sound = session.heard();
    assert!(
        sound
            .iter()
            .all(|[left, right]| left.to_bits() == right.to_bits())
    );
    sound.iter().map(|frame| frame[0]).collect()
}

fn loudest(sound: &[f32]) -> f32 {
    sound
        .iter()
        .fold(0.0, |most, sample| most.max(sample.abs()))
}

#[expect(clippy::cast_precision_loss, reason = "it is a few seconds")]
fn seconds(frame: usize) -> f32 {
    frame as f32 / 48_000.0
}

/// The kick from before notes had a velocity, struck on these frames.
fn kick(hits: &[usize], frames: usize) -> Vec<f32> {
    let sample = |frame: usize| {
        let hit = hits.iter().rev().find(|&&hit| hit <= frame);
        // It lasts for a second and a frame.
        let since = hit.map(|hit| frame - hit).filter(|&since| since <= 48_001);
        let Some(t) = since.map(seconds) else {
            return 0.0;
        };
        let turns = 47.0 * t + 6.0 * (1.0 - libm::expf(-t / 0.035));
        libm::cosf(TAU * turns) * libm::expf(-t / 0.13) * 0.7
    };
    (0..frames).map(sample).collect()
}

/// The bass from before, with notes as frames from and to, and a key.
fn bass(notes: &[(usize, usize, f32)], frames: usize) -> Vec<f32> {
    let step = 1.0 / 48_000.0_f32;
    let (mut pitch, mut level) = (0.0, 0.0_f32);
    let (mut phases, mut filter) = ([0.0_f32; 2], [0.0_f32; 2]);
    let sample = |frame: usize| {
        let playing = |&&(from, to, _): &&(usize, usize, f32)| from <= frame && frame < to;
        let playing = notes.iter().find(playing);
        if let Some(&(_, _, key)) = playing {
            pitch = 440.0 * libm::exp2f((key - 69.0) / 12.0);
        }
        let target = if playing.is_some() { 1.0 } else { 0.0 };
        level += (target - level).clamp(-step / 0.004, step / 0.004);
        let mut sample = 0.0;
        for (phase, detune) in phases.iter_mut().zip([0.993, 1.007]) {
            *phase = (*phase + pitch * detune * step).fract();
            sample += (*phase - 0.5) * level * 1.8;
        }
        for stage in &mut filter {
            *stage += (sample - *stage) * (TAU * 700.0 * step).min(1.0);
            sample = *stage;
        }
        sample
    };
    (0..frames).map(sample).collect()
}

fn same(one: &[f32], other: &[f32]) -> bool {
    let bits =
        |sound: &[f32]| -> Vec<u32> { sound.iter().map(|sample| sample.to_bits()).collect() };
    bits(one) == bits(other)
}

/// Every song from before has only such notes, and sounds the same to the last bit.
#[test]
fn a_note_that_says_nothing_sounds_as_it_always_did() {
    let ours = heard("kick", vec![note(0, 1, 36), note(6, 1, 36), note(7, 1, 60)]);
    let theirs = kick(&[0, 36_000, 42_000], ours.len());
    assert!(loudest(&ours) > 0.6);
    assert!(same(&ours, &theirs));

    let ours = heard("bass", vec![note(0, 3, 29), note(3, 2, 32), note(8, 6, 69)]);
    let notes = [
        (0, 18_000, 29.0),
        (18_000, 30_000, 32.0),
        (48_000, 84_000, 69.0),
    ];
    assert!(loudest(&ours) > 0.5);
    assert!(same(&ours, &bass(&notes, ours.len())));
}

/// One note that is played with this many parts of 65,535.
fn struck(kind: &str, strength: u16) -> Vec<f32> {
    let velocity = Velocity::new(strength);
    let note = Note {
        velocity,
        ..note(0, 8, 33)
    };
    heard(kind, vec![note])
}

/// Half as hard is a quarter as loud, which is the usual rule for MIDI.
#[test]
fn a_kick_is_as_loud_as_it_is_struck() {
    for (strength, loud) in [(0, 0.0), (13_107, 0.0625), (26_214, 0.25), (39_321, 0.5625)] {
        // It starts at its loudest.
        let first = struck("kick", strength)[0];
        assert!((first - 0.7 * loud).abs() < 1e-6, "{strength}: {first}");
    }
    let hardest = struck("kick", u16::MAX)[0];
    assert!((hardest - 0.7 * 1.5625).abs() < 1e-5, "{hardest}");
}

#[test]
fn harder_is_louder_on_every_instrument() {
    for kind in ["kick", "bass"] {
        assert_eq!(loudest(&struck(kind, 0)).to_bits(), 0, "{kind}");
        let energy = |strength| -> f32 {
            let sound = struck(kind, strength);
            sound.iter().map(|sample| sample * sample).sum()
        };
        let all: Vec<_> = (1..=16).map(|n| energy(n * 4_095)).collect();
        assert!(all.is_sorted_by(|one, next| one < next), "{kind}: {all:?}");
    }
}

/// Harder is brighter too, as it is on anything that is struck or plucked.
#[test]
fn harder_is_brighter_on_every_instrument() {
    // How fast it moves, next to how loud it is.
    let bright = |kind, strength| {
        let sound = struck(kind, strength);
        let moves: f32 = sound.windows(2).map(|pair| (pair[1] - pair[0]).abs()).sum();
        let loud: f32 = sound.iter().map(|sample| sample.abs()).sum();
        moves / loud
    };
    for kind in ["kick", "bass"] {
        let all = [16_384, 32_768, 52_428, 65_535].map(|strength| bright(kind, strength));
        assert!(all.is_sorted_by(|one, next| one < next), "{kind}: {all:?}");
        assert!(all[3] > 1.05 * all[0], "{kind}: {all:?}");
    }
}

/// The next note begins before the last one has died away, and is far louder.
#[test]
fn a_bass_does_not_click_when_a_harder_note_follows_a_soft_one() {
    let soft = Note {
        velocity: Velocity::new(5_000),
        ..note(0, 4, 21)
    };
    let hard = Note {
        velocity: Velocity::FULL,
        ..note(4, 4, 21)
    };
    let steepest = |sound: &[f32]| -> f32 {
        let steps = sound.windows(2).map(|pair| (pair[1] - pair[0]).abs());
        steps.fold(0.0, f32::max)
    };
    let sound = heard("bass", vec![soft, hard]);
    let (joint, later) = (&sound[23_900..24_100], &sound[30_000..40_000]);
    assert!(steepest(joint) < steepest(later));
}

/// An octave up by tuning is the key an octave up.
#[test]
fn a_bass_is_tuned_away_from_its_key() {
    let tuned = |key, semitones: i32| {
        let tuning = Tuning::new(semitones << 25);
        heard(
            "bass",
            vec![Note {
                tuning,
                ..note(0, 8, key)
            }],
        )
    };
    let plain = tuned(45, 0);
    assert!(same(&tuned(33, 12), &plain));
    assert!(same(&tuned(52, -7), &plain));
    let quarter = Note {
        tuning: Tuning::new(1 << 24),
        ..note(0, 8, 45)
    };
    let ours = heard("bass", vec![quarter]);
    assert!(same(&ours, &bass(&[(0, 48_000, 45.5)], ours.len())));
}

#[path = "touch/groove.rs"]
mod groove;
#[path = "touch/order.rs"]
mod order;
#[path = "touch/unison.rs"]
mod unison;
