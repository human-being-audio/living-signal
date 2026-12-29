//! Oversampling, and what the devices do to sound.

use engine::{Frame, Inputs, Now, Outputs, Processor};
use headless::{Jam, Quantize, Session, Setup, Which, export, jam};
use model::{Action, Scene, Step};
use timing::{ProjectFrame, Quarters, Tempo};

use crate::{
    BAR, BASS, KICK, LEAD, OVERSAMPLING, RATE, drop_scene, exports::bass_only, mono, q, render_to,
    song,
};

/// Three bars, with oversampling switched on at the bar after `at`, if at all.
fn oversampled(engine: Which, lane: Vec<Step>, at: Option<i64>) -> (Vec<Frame>, Option<i64>) {
    let song = bass_only().with_controls(vec![lane]).expect("valid");
    let setup = Setup {
        engine,
        ..Setup::default()
    };
    let mut session = Session::new(song, jam([0, 0]), setup).expect("it fits");
    let heard = at.map(|at| {
        render_to(&mut session, at, 480);
        session
            .turn(OVERSAMPLING, 1.0, Quantize::Bar)
            .expect("in time")
            .frame
            .get()
    });
    render_to(&mut session, 4 * BAR, 480);
    (session.heard(), heard)
}

#[test]
fn oversampling_can_be_switched_on_while_playing_without_moving_anything() {
    for engine in [Which::Live, Which::Reference] {
        let (never, _) = oversampled(engine, vec![], None);
        let (always, _) = oversampled(engine, vec![ON], None);
        let (switched, heard) = oversampled(engine, vec![], Some(BAR + BAR / 3));
        assert_eq!(heard, Some(2 * BAR + LEAD));
        let from = usize::try_from(2 * BAR + LEAD).unwrap();
        assert!(
            switched[..from] == never[..from],
            "nothing changes before it is heard"
        );
        // It fades over for 64 frames, and is then what it would always have been.
        assert!(switched[from + 64..] == always[from + 64..]);
        assert!(
            never[from + 64..] != always[from + 64..],
            "the switch does something"
        );
        let largest = |a: &[Frame], b: &[Frame]| {
            a.iter()
                .flatten()
                .zip(b.iter().flatten())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max)
        };
        let fade = from..from + 64;
        let step = largest(&switched[fade.clone()], &never[fade.clone()]);
        assert!(
            step <= largest(&always[fade.clone()], &never[fade]),
            "it stays between the two"
        );
    }
}

#[test]
fn a_switch_that_is_too_late_waits_for_the_next_bar() {
    let landed = |at| oversampled(Which::Live, vec![], Some(at)).1;
    assert_eq!(landed(BAR), Some(BAR + LEAD));
    assert_eq!(landed(BAR + 1), Some(2 * BAR + LEAD));
}

/// The test in `docs/PRODUCT.md`, start to finish.
#[test]
fn the_design_test() {
    let song = song(RATE, 174, true);
    let mut live = Session::new(song, jam([0, 0]), Setup::default()).unwrap();
    render_to(&mut live, 100_000, 480);
    let drop = live.launch(&drop_scene(), Quantize::Bar).unwrap();
    let switch = live.turn(OVERSAMPLING, 1.0, Quantize::Bar).unwrap();
    assert_eq!(drop.frame, switch.frame, "one bar for both");
    render_to(&mut live, 300_000, 480);
    live.launch(&Scene(vec![Action::BackToArrangement; 2]), Quantize::Bar)
        .unwrap();
    live.turn(OVERSAMPLING, 0.0, Quantize::Beats(1)).unwrap();
    render_to(&mut live, 600_000, 480);

    let until = q(32, 1);
    let take = live.capture(until).unwrap();
    assert_eq!(take.control(OVERSAMPLING).len(), 2, "on, and off again");
    let setup = Setup {
        engine: Which::Reference,
        ..Setup::default()
    };
    let mut replay = Session::new(take.clone(), jam([0, 0]), setup).unwrap();
    render_to(&mut replay, 500_000, 1_024);
    let played = replay.heard();
    assert!(
        live.heard()[..played.len()] == played,
        "the take is the performance"
    );

    let exported = export(&take, jam([0, 0]), until).unwrap();
    let lead = usize::try_from(LEAD).unwrap();
    assert!(
        exported.mix[..played.len() - lead] == played[lead..],
        "and so is the export"
    );
    let stems = exported.stems[BASS].iter().zip(&exported.stems[KICK]);
    let sum = stems.map(|(bass, kick)| [0, 1].map(|side| libm::tanhf(bass[side] + kick[side])));
    assert!(sum.eq(exported.mix.iter().copied()), "and its stems");
}

/// Exercise the studio lead and the whole take at each requested block size.
/// Issue each gesture at the first block boundary on or after its cue.
#[test]
fn all_thirty_two_beats_match_the_take_and_export_with_studio_preparation() {
    const FRAMES: usize = (32 * 48_000 * 60_usize).div_ceil(174);
    assert_eq!(RATE, 48_000);
    let lead = usize::try_from(LEAD).unwrap();
    for block in [32_u32, 64, 128, 256, 512, 1_024] {
        let boundary = |cue: u32| i64::from(cue.div_ceil(block) * block);
        let setup = Setup {
            engine: Which::Live,
            ahead: RATE / 20,
            warm_up: Some(RATE * 10),
            ..Setup::default()
        };
        let mut live = Session::new(song(RATE, 174, true), jam([0, 0]), setup).unwrap();
        render_to(&mut live, boundary(100_000), block);
        let drop = live.launch(&drop_scene(), Quantize::Bar).unwrap();
        let on = live.turn(OVERSAMPLING, 1.0, Quantize::Bar).unwrap();
        assert_eq!(drop.frame, on.frame);
        render_to(&mut live, boundary(300_000), block);
        live.launch(&Scene(vec![Action::BackToArrangement; 2]), Quantize::Bar)
            .unwrap();
        live.turn(OVERSAMPLING, 0.0, Quantize::Beats(1)).unwrap();
        render_to(&mut live, boundary(600_000), block);

        let until = q(32, 1);
        let take = live.capture(until).unwrap();
        assert_eq!(take.control(OVERSAMPLING).len(), 2);
        let reference = Setup {
            engine: Which::Reference,
            ..Setup::default()
        };
        let mut replay = Session::new(take.clone(), jam([0, 0]), reference).unwrap();
        render_to(&mut replay, i64::try_from(lead + FRAMES).unwrap(), 1_024);
        let exported = export(&take, jam([0, 0]), until).unwrap();

        let live = live.heard();
        let replay = replay.heard();
        let range = lead..lead + FRAMES;
        assert!(live[range.clone()].iter().copied().any(crate::is_loud));
        let bits = |frame: Frame| frame.map(f32::to_bits);
        for (at, frame) in range.enumerate() {
            let expected = bits(live[frame]);
            assert_eq!(bits(replay[frame]), expected, "replay {block} at {at}");
            assert_eq!(bits(exported.mix[at]), expected, "export {block} at {at}");
        }
        let bass = &exported.stems[BASS];
        let kick = &exported.stems[KICK];
        assert_eq!(bass.len(), exported.mix.len());
        assert_eq!(kick.len(), exported.mix.len());
        for (at, &frame) in exported.mix.iter().enumerate() {
            let sum = [0, 1].map(|side| libm::tanhf(bass[at][side] + kick[at][side]));
            assert_eq!(bits(sum), bits(frame), "stems {block} at {at}");
        }
    }
}

/// Plays a sine that repeats every so many frames.
struct Sine {
    frames: i64,
    level: f32,
}

impl Processor for Sine {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for (frame, out) in (now.block.start().get()..).zip(outputs.audio(0)) {
            *out = [self.level * libm::sinf(turn(frame, self.frames)); 2];
        }
    }
}

pub(crate) fn turn(frame: i64, frames: i64) -> f32 {
    let at = |n: i64| f32::from(i16::try_from(n).expect("small"));
    at(frame.rem_euclid(frames)) / at(frames) * std::f32::consts::TAU
}

/// The bass stem over two bars, with a sine for a bass, before the master adds
/// anything.
fn driven(frames: i64, level: f32, lane: Vec<Step>) -> Vec<f32> {
    let mut rig = jam([0, 0]);
    rig.devices[BASS] = Box::new(Sine { frames, level });
    let song = bass_only().with_controls(vec![lane]).expect("valid");
    mono(&export(&song, rig, q(8, 1)).expect("it fits").stems[BASS])
}

const ON: Step = Step::new(Quarters::ZERO, 1.0);

/// Well inside one open sixteenth of the gate.
const OPEN: std::ops::Range<usize> = 97_600..99_200;

#[test]
fn oversampling_keeps_distortion_from_folding_back() {
    // The fifth harmonic of 9 kHz folds back to 3 kHz at this rate.
    let folded = |lane| {
        let bass = driven(16, 1.0, lane).split_off(OPEN.start);
        let at = |n| turn(n, 16);
        let sum = |part: fn(f32) -> f32| -> f32 {
            (0..)
                .zip(&bass[..OPEN.len()])
                .map(|(n, sample)| sample * part(at(n)))
                .sum()
        };
        libm::hypotf(sum(libm::cosf), sum(libm::sinf))
    };
    // Three turns in 16 frames is 9 kHz.
    let nine = |lane: Vec<Step>| {
        let mut rig = jam([0, 0]);
        rig.devices[BASS] = Box::new(Nine);
        let song = bass_only().with_controls(vec![lane]).expect("valid");
        let bass = mono(&export(&song, rig, q(8, 1)).expect("it fits").stems[BASS]);
        let sum = |part: fn(f32) -> f32| -> f32 {
            let heard = (0..).zip(&bass[OPEN]);
            heard.map(|(n, sample)| sample * part(turn(n, 16))).sum()
        };
        libm::hypotf(sum(libm::cosf), sum(libm::sinf))
    };
    let (plain, oversampled) = (nine(vec![]), nine(vec![ON]));
    assert!(
        oversampled * 20.0 < plain,
        "{oversampled} against {plain}, at least 26 dB lower"
    );
    assert!(folded(vec![ON]) > 100.0, "3 kHz itself comes through");
}

/// Nine kilohertz at full level.
struct Nine;

impl Processor for Nine {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for (frame, out) in (now.block.start().get()..).zip(outputs.audio(0)) {
            *out = [libm::sinf(turn(frame * 3, 16)); 2];
        }
    }
}

/// A sine on the left and nothing on the right.
struct Left;

impl Processor for Left {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for (frame, out) in (now.block.start().get()..).zip(outputs.audio(0)) {
            *out = [libm::sinf(turn(frame, 96)), 0.0];
        }
    }
}

#[test]
fn what_is_on_one_side_stays_there_through_every_device() {
    for lane in [vec![], vec![ON]] {
        let mut rig = Jam {
            echo: Some(9_000),
            ..Jam::default()
        }
        .rig();
        rig.devices[BASS] = Box::new(Left);
        let song = bass_only().with_controls(vec![lane]).expect("valid");
        let exported = export(&song, rig, q(8, 1)).expect("it fits");
        for sound in [&exported.stems[BASS], &exported.mix] {
            assert!(sound.iter().any(|frame| frame[0].abs() > 0.1));
            assert!(sound.iter().all(|frame| frame[1] == 0.0));
        }
    }
}

#[test]
fn oversampling_leaves_sound_that_does_not_fold_alone() {
    // 500 Hz, quiet and then loud. Neither has harmonics that reach the top.
    for level in [0.02, 0.4] {
        let (plain, oversampled) = (driven(96, level, vec![]), driven(96, level, vec![ON]));
        let loudest = plain[OPEN].iter().fold(0.0_f32, |a, b| a.max(b.abs()));
        assert!(loudest > level, "the drive makes it louder: {loudest}");
        for (plain, oversampled) in plain[OPEN].iter().zip(&oversampled[OPEN]) {
            let apart = (plain - oversampled).abs();
            assert!(
                apart < loudest * 0.005,
                "{apart} apart at a level of {loudest}"
            );
        }
    }
}

#[test]
fn switching_fades_evenly_both_ways() {
    // On at beat 4, and off again 800 frames later.
    let at = usize::try_from(BAR).unwrap() + 1_600;
    let beat = |frame: usize| {
        let tempo = Tempo::new(RATE, 120, 1).unwrap();
        tempo.quarters_at(ProjectFrame::new(i64::try_from(frame).unwrap()))
    };
    let lane = vec![Step { at: beat(at), ..ON }, Step::new(beat(at + 800), 0.0)];
    let [never, always, switched] = [vec![], vec![ON], lane].map(|lane| driven(16, 1.0, lane));
    for (n, amount) in (0..1_600).map(|n| {
        let part = |n: usize| f32::from(u8::try_from(n.min(64)).unwrap()) / 64.0;
        (
            n,
            if n < 800 {
                part(n + 1)
            } else {
                1.0 - part(n - 800 + 1)
            },
        )
    }) {
        let (never, always) = (never[at + n], always[at + n]);
        let expected = never + (always - never) * amount;
        let apart = (switched[at + n] - expected).abs();
        assert!(apart < 1e-5, "{apart} off, {n} frames after the switch");
    }
}
