//! A remote can miss whole blocks, including both ends of a retrigger.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use engine::{
    Buffers, Controls, Frame, Outside, Payload, Piece, Remote, Schedule, Sound, Told, Turn, What,
    split,
};
use timing::{Latency, Occurrence, RenderFrame};
use touch::{Tuning, Velocity};

use super::{Counter, REMOTE, SPEAKERS, devices, plan, start};
use crate::allocation::TOUCHED;

fn player(outside: &Arc<Outside>, first: i64) -> (Controls, Sound, Turn) {
    let (devices, turn) = devices(outside);
    // The live settings with 128 control lanes.
    let buffers = Buffers {
        block: 1_024,
        events: 3_200,
        passes: 256,
    };
    let (controls, sound) =
        split(plan(), devices, &start(first, None), buffers, SPEAKERS).expect("it fits");
    turn.hurry(256, Instant::now());
    (controls, sound, turn)
}

fn send(controls: &mut Controls, at: i64, what: Payload) {
    controls
        .schedule(REMOTE, Occurrence::new(at), what)
        .expect("there is room");
}

fn first(what: What) -> Told {
    Told { at: 0, what }
}

#[test]
fn the_surviving_strikes_come_back_in_order() {
    let counter = Arc::<Counter>::default();
    let outside = Arc::new(Outside::new(counter.clone(), 4_096));
    let (mut controls, mut sound, turn) = player(&outside, 0);
    turn.begin();
    let mut out = [[0.0; 2]; 256];
    send(&mut controls, 50, Payload::on(62));
    sound.play(&mut out);
    // Only the last strike of 48 survives. The key already held is untouched.
    for key in [48, 76, 48, 64] {
        send(&mut controls, 300, Payload::on(key));
    }
    counter.0.lock().unwrap().refuse_once = true;
    sound.play(&mut out);
    sound.play(&mut out);
    sound.play(&mut out);
    let log = counter.0.lock().unwrap();
    assert_eq!(log.asked[1].1.steady, 512);
    assert_eq!(log.asked[1].2, [76, 48, 64].map(What::on).map(first));
    assert_eq!(log.asked[2].2, []);
}

#[test]
fn the_key_was_struck_again_even_if_it_sounds_the_same() {
    for (velocity, tuning) in [
        (Velocity::new(20_000), Tuning::new(1 << 25)),
        (Velocity::USUAL, Tuning::NONE),
    ] {
        let counter = Arc::<Counter>::default();
        let outside = Arc::new(Outside::new(counter.clone(), 4_096));
        let (mut controls, mut sound, turn) = player(&outside, 0);
        turn.begin();
        let mut out = [[0.0; 2]; 256];
        send(&mut controls, 50, Payload::on(60));
        send(&mut controls, 51, Payload::on(66));
        send(&mut controls, 280, Payload::off(60));
        send(
            &mut controls,
            290,
            Payload::NoteOn {
                key: 60,
                velocity,
                tuning,
            },
        );
        sound.play(&mut out);
        for _ in 0..2 {
            counter.0.lock().unwrap().refuse_once = true;
            sound.play(&mut out);
        }
        sound.play(&mut out);
        sound.play(&mut out);
        let log = counter.0.lock().unwrap();
        let on = What::NoteOn {
            key: 60,
            velocity,
            tuning,
        };
        assert_eq!(log.asked[1].1.steady, 768);
        assert_eq!(log.asked[1].2, [What::off(60), on].map(first));
        assert_eq!(log.asked[2].2, []);
    }
}

#[test]
fn a_handover_picks_up_missing_notes_in_order_and_leaves_edited_held_notes_alone() {
    let counter = Arc::<Counter>::default();
    let outside = Arc::new(Outside::new(counter.clone(), 4_096));
    let (mut controls, mut old, turn) = player(&outside, 0);
    turn.begin();
    let mut out = [[0.0; 2]; 256];
    for key in [60, 77, 90] {
        send(&mut controls, 50, Payload::on(key));
    }
    old.play(&mut out);
    let (mut controls, mut new, next) = player(&outside, 0);
    let velocity = Velocity::new(0);
    let tuning = Tuning::new(i32::MIN);
    send(&mut controls, 50, Payload::on(77));
    send(
        &mut controls,
        50,
        Payload::NoteOn {
            key: 90,
            velocity,
            tuning: Tuning::NONE,
        },
    );
    send(
        &mut controls,
        50,
        Payload::NoteOn {
            key: 60,
            velocity: Velocity::USUAL,
            tuning,
        },
    );
    for key in [76, 48, 64] {
        send(&mut controls, 52, Payload::on(key));
    }
    new.play(&mut out);
    next.take();
    new.play(&mut out);
    new.play(&mut out);
    let log = counter.0.lock().unwrap();
    assert_eq!(log.asked[1].2, [76, 48, 64].map(What::on).map(first));
    assert_eq!(log.asked[2].2, []);
}

#[test]
fn a_handover_repairs_the_missed_strike_as_played_even_after_a_score_edit() {
    let counter = Arc::<Counter>::default();
    let outside = Arc::new(Outside::new(counter.clone(), 4_096));
    let (mut controls, mut old, turn) = player(&outside, 0);
    turn.begin();
    let mut out = [[0.0; 2]; 256];
    let velocity = Velocity::new(0);
    let tuning = Tuning::new(i32::MIN);
    send(&mut controls, 50, Payload::on(60));
    send(&mut controls, 51, Payload::on(77));
    send(&mut controls, 300, Payload::on(95));
    send(
        &mut controls,
        300,
        Payload::NoteOn {
            key: 60,
            velocity,
            tuning,
        },
    );
    send(&mut controls, 300, Payload::on(48));
    old.play(&mut out);
    counter.0.lock().unwrap().refuse_once = true;
    old.play(&mut out);

    // The new engine starts halfway through 77. This chord was already due
    // when the score changed its order and the velocity and tuning of 60.
    let (mut controls, mut new, next) = player(&outside, 256);
    send(&mut controls, 256, Payload::on(77));
    for key in [48, 60, 95] {
        send(&mut controls, 300, Payload::on(key));
    }
    new.play(&mut out);
    next.take();
    new.play(&mut out);
    new.play(&mut out);
    let log = counter.0.lock().unwrap();
    let on = What::NoteOn {
        key: 60,
        velocity,
        tuning,
    };
    assert_eq!(log.asked[1].1.steady, 512);
    let expected = [What::off(60), What::on(95), on, What::on(48)];
    assert_eq!(log.asked[1].2, expected.map(first));
    assert_eq!(log.asked[2].2, []);
}

/// Check the entire request without recording anything on the heap.
#[derive(Debug)]
struct Full;

impl Remote for Full {
    fn latency(&self) -> Latency {
        Latency::ZERO
    }

    fn ask(&self, piece: &Piece, _: &[Frame], told: &[Told]) -> Option<u32> {
        match piece.steady {
            0 => assert_eq!(told.len(), 128),
            256 => return None,
            at => {
                assert_eq!(at, 512);
                assert_eq!(told.len(), 128 + 256 + 4_096);
                let mut got = told.iter().copied();
                for setting in 0..128 {
                    assert_eq!(
                        got.next(),
                        Some(first(What::Set {
                            setting,
                            value: 0.75
                        }))
                    );
                }
                for key in 0..128 {
                    assert_eq!(got.next(), Some(first(What::off(key))));
                }
                for key in (0..128).rev() {
                    assert_eq!(got.next(), Some(first(What::on(key))));
                }
                let ordinary = Told {
                    at: 1,
                    what: What::off(0),
                };
                assert!(got.all(|one| one == ordinary));
            }
        }
        Some(1)
    }

    fn answer(&self, _: u32, out: &mut [Frame], _: Duration) -> bool {
        out.fill([1.0; 2]);
        true
    }
}

#[test]
fn all_keys_and_settings_can_be_repaired_beside_a_full_request_without_allocating() {
    let outside = Arc::new(Outside::new(Arc::new(Full), 4_096));
    let (mut controls, mut sound, turn) = player(&outside, 0);
    turn.begin();
    let mut out = [[0.0; 2]; 256];
    for key in 0..128 {
        send(&mut controls, 50, Payload::on(key));
    }
    sound.play(&mut out);
    for setting in 0..128 {
        send(
            &mut controls,
            280,
            Payload::Set {
                setting,
                value: 0.75,
            },
        );
    }
    for key in (0..128).rev() {
        send(&mut controls, 290, Payload::on(key));
    }
    let before = TOUCHED.get();
    sound.play(&mut out);
    assert_eq!(TOUCHED.get(), before);
    assert_eq!(out, [[0.0; 2]; 256]);
    for _ in 0..4_096 {
        controls
            .play_now(REMOTE, RenderFrame::new(513), Payload::off(0))
            .unwrap();
    }
    let before = TOUCHED.get();
    sound.play(&mut out);
    assert_eq!(TOUCHED.get(), before);
    assert_eq!(out, [[1.0; 2]; 256]);
}
