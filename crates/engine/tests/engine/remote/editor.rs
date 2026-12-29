//! A processor that moves itself. The test can tell what it actually
//! received, including an event put on the schedule before the gesture.

use engine::{
    EDITS, Feedback, Frame, Gesture, Movement, Origin, Outside, Payload, Piece, Remote, Schedule,
    Told, What,
};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    time::Duration,
};
use timing::{Latency, Occurrence};

use super::{REMOTE, engine, start};
use crate::allocation::TOUCHED;

const KNOB: u32 = u32::MAX - 5;

#[derive(Debug, Default)]
struct Editor {
    count: AtomicU32,
    turns: AtomicU32,
    others: AtomicU32,
    saw_at: AtomicU32,
    refused: AtomicBool,
    flood: AtomicBool,
}

fn event(at: u32, movement: Movement) -> Gesture {
    Gesture {
        at,
        movement,
        setting: KNOB,
        origin: Origin::Process,
    }
}

impl Remote for Editor {
    fn latency(&self) -> Latency {
        Latency::ZERO
    }

    fn ask(&self, _: &Piece, _: &[Frame], told: &[Told]) -> Option<u32> {
        for &Told { at, what } in told {
            if let What::Set { setting: KNOB, .. } = what {
                self.saw_at.store(at, Relaxed);
                self.turns.fetch_add(1, Relaxed);
            } else {
                self.others.fetch_add(1, Relaxed);
            }
        }
        Some(self.count.fetch_add(1, Relaxed))
    }

    fn answer(&self, _: u32, out: &mut [Frame], _: Duration) -> bool {
        out.fill([0.0; 2]);
        !self.refused.swap(false, Relaxed)
    }

    fn gestures(&self, ticket: u32, reply: &mut Feedback) {
        if self.flood.load(Relaxed) {
            for _ in 0..EDITS {
                reply.push(event(0, Movement::Value(0.7)));
            }
        } else if ticket == 0 {
            reply.push(event(0, Movement::Begin));
            reply.push(event(17, Movement::Value(-0.0)));
        } else if ticket == 1 {
            reply.push(event(9, Movement::Value(0.625)));
            reply.push(event(90, Movement::End));
        }
    }
}

fn lane(setting: u32) -> Payload {
    Payload::Set {
        setting,
        value: 0.125,
    }
}

#[test]
fn an_editor_wins_over_queued_messages_through_a_handover_until_the_return_frame() {
    let editor = Arc::<Editor>::default();
    let outside = Arc::new(Outside::new(editor.clone(), 4_096));
    let (mut controls, mut old, turn) = engine(&outside, &start(0, None));
    turn.begin();
    for (at, what) in [(140, lane(KNOB)), (150, lane(0)), (160, Payload::on(60))] {
        controls
            .schedule(REMOTE, Occurrence::new(at), what)
            .unwrap();
    }

    let mut out = [[0.0; 2]; 100];
    let before = TOUCHED.get();
    old.play(&mut out);
    old.play(&mut out);
    assert_eq!(TOUCHED.get(), before);
    assert_eq!(editor.turns.load(Relaxed), 0);
    assert_eq!(editor.others.load(Relaxed), 2);

    let (mut fresh, mut new, next) = engine(&outside, &start(100, None));
    for at in [110, 220, 349, 350] {
        fresh
            .schedule(REMOTE, Occurrence::new(at), lane(KNOB))
            .unwrap();
    }
    new.play(&mut out);
    next.take();
    let mut seen = vec![];
    assert!(next.collect(&mut seen));
    assert!(turn.collect(&mut seen));
    assert_eq!(seen.len(), 4);
    assert!(
        seen.iter()
            .all(|e| e.setting == KNOB && e.origin == Origin::Process)
    );
    assert_eq!(
        seen.iter().map(|e| e.frame).collect::<Vec<_>>(),
        [0, 17, 109, 190]
    );
    assert_eq!(seen[0].movement, Movement::Begin);
    assert!(matches!(seen[1].movement, Movement::Value(v) if v.to_bits() == (-0.0_f64).to_bits()));
    assert_eq!(seen[2].movement, Movement::Value(0.625));
    assert_eq!(seen[3].movement, Movement::End);
    turn.follow(seen[1], 200);
    new.play(&mut out);
    assert_eq!(editor.turns.load(Relaxed), 0, "no repair or later turn");
    next.follow(seen[2], 350);
    new.play(&mut out);
    assert_eq!(editor.turns.load(Relaxed), 1);
    assert_eq!(editor.saw_at.load(Relaxed), 50);
}

#[test]
fn a_late_reply_cannot_move_a_control_and_a_new_run_forgets_undelivered_turns() {
    let editor = Arc::<Editor>::default();
    let outside = Arc::new(Outside::new(editor.clone(), 4_096));
    let (_controls, mut sound, turn) = engine(&outside, &start(0, None));
    turn.begin();
    let mut out = [[0.0; 2]; 100];
    turn.hurry(100, std::time::Instant::now());
    editor.refused.store(true, Relaxed);
    sound.play(&mut out);
    let mut seen = vec![];
    assert!(turn.collect(&mut seen));
    assert_eq!(seen, []);
    sound.play(&mut out);
    assert_eq!(editor.count.load(Relaxed), 2);
    let (mut controls, mut other, fresh) = engine(&outside, &start(0, None));
    // The next player can already be preparing the song before
    // the audio thread accepts the switch.
    assert!(fresh.collect(&mut seen));
    assert_eq!(seen, []);
    fresh.begin();
    assert!(fresh.collect(&mut seen));
    assert_eq!(seen, []);
    controls
        .schedule(REMOTE, Occurrence::new(20), lane(KNOB))
        .unwrap();
    other.play(&mut out);
    assert_eq!(editor.turns.load(Relaxed), 1);
}

#[test]
fn losing_part_of_a_gesture_releases_the_setting_and_reports_the_gap_once() {
    let editor = Arc::<Editor>::default();
    let outside = Arc::new(Outside::new(editor.clone(), 4_096));
    let (mut controls, mut sound, turn) = engine(&outside, &start(0, None));
    turn.begin();
    editor.flood.store(true, Relaxed);
    let mut out = [[0.0; 2]; 100];
    let before = TOUCHED.get();
    for _ in 0..9 {
        sound.play(&mut out);
    }
    assert_eq!(TOUCHED.get(), before);
    editor.flood.store(false, Relaxed);
    let mut seen = vec![];
    assert!(!turn.collect(&mut seen));
    assert!(turn.collect(&mut seen));
    assert_eq!(seen, []);
    controls
        .schedule(REMOTE, Occurrence::new(941), lane(KNOB))
        .unwrap();
    sound.play(&mut out);
    assert_eq!(editor.turns.load(Relaxed), 1);
}

#[test]
fn even_one_missing_piece_can_hide_the_only_lift() {
    let editor = Arc::<Editor>::default();
    let outside = Arc::new(Outside::new(editor.clone(), 4_096));
    let (mut controls, mut sound, turn) = engine(&outside, &start(0, None));
    turn.begin();
    let mut out = [[0.0; 2]; 100];
    sound.play(&mut out);
    let mut seen = vec![];
    assert!(turn.collect(&mut seen));
    assert_eq!(seen.len(), 2);
    // The player caught up. The physical gesture is still open.
    turn.follow(seen[1], 100);
    editor.refused.store(true, Relaxed);
    sound.play(&mut out);
    assert!(!turn.collect(&mut seen));
    assert!(turn.collect(&mut seen));
    controls
        .schedule(REMOTE, Occurrence::new(200), lane(KNOB))
        .unwrap();
    sound.play(&mut out);
    assert_eq!(editor.turns.load(Relaxed), 1);
}
