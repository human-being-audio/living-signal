//! Rendering must not touch the heap. This counts, rather than trusts.

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

use engine::{Buffers, Inputs, Kept, Now, Outputs, Payload, Processor, Start, compile, split};
use timing::{
    AcceptedPlan, Curve, Graph, Loop, NodeId, Occurrence, Pulse, Quarters, RenderFrame, TempoMap,
};

use crate::compiling::ROOMY;
use crate::support::{Click, Clip, Devices, Lag, NOTE, beat, every, node, steady};
use crate::tempos::{point, q};

thread_local! {
    pub(crate) static TOUCHED: Cell<u32> = const { Cell::new(0) };
}

struct Counting;

#[global_allocator]
static COUNTING: Counting = Counting;

#[expect(
    unsafe_code,
    reason = "a global allocator can only be written with unsafe"
)]
// SAFETY: every call is passed unchanged to the system allocator.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        TOUCHED.set(TOUCHED.get() + 1);
        // SAFETY: the caller keeps the same promises the system allocator needs.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, memory: *mut u8, layout: Layout) {
        TOUCHED.set(TOUCHED.get() + 1);
        // SAFETY: `memory` came from the system allocator with this layout.
        unsafe { System.dealloc(memory, layout) }
    }
}

#[test]
fn rendering_never_touches_the_heap() {
    let nodes = vec![
        node(&[], &[0]),
        node(&[(0, 0, 0)], &[0]),
        node(&[(1, 0, 0)], &[257, 90]),
        node(&[(2, 0, 0), (1, 0, 0), (0, 0, 0), (2, 1, 7)], &[]),
    ];
    let devices = || -> Devices {
        let at = (0..20_000).step_by(100).collect();
        vec![
            Box::new(Clip {
                at,
                own: 0,
                payload: NOTE,
            }),
            Box::new(Click(1.0)),
            Box::new(Lag::new(&[257, 90])),
            Box::new(Lag::new(&[])),
        ]
    };
    let start = Start {
        first: RenderFrame::new(0),
        pre_roll: 0,
        from: Quarters::ZERO,
        looping: Loop::new(Quarters::ZERO, beat(174, 90)),
        pulse: steady(174),
    };
    let buffers = Buffers {
        block: 128,
        events: 16,
        passes: 16,
    };
    for engine in every(&Graph { nodes }, devices, &start, buffers) {
        let mut engine = engine.unwrap();
        engine.render(128).unwrap();
        let before = TOUCHED.get();
        assert!(before > 0, "the counter is not counting");
        for q in (200..).step_by(128).take(150) {
            engine
                .schedule(NodeId::new(3), Occurrence::new(q), NOTE)
                .unwrap();
            engine.render(128).unwrap();
        }
        assert_eq!(TOUCHED.get(), before, "{engine:?}");
    }
}

/// The starts and releases heard in a block, on the left and right respectively.
struct CountKeys;

impl Processor for CountKeys {
    fn process(&mut self, _: &Now, inputs: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let count = &mut outputs.audio(0)[0];
        for event in inputs.scheduled() {
            match event.payload {
                Payload::NoteOn { .. } => count[0] += 1.0,
                Payload::NoteOff { .. } => count[1] += 1.0,
                _ => {}
            }
        }
    }
}

#[test]
fn taking_over_a_full_input_with_a_key_to_release_never_touches_the_heap() {
    let graph = Graph {
        nodes: vec![node(&[], &[0]), node(&[(0, 0, 0)], &[])],
    };
    let plan = compile(&graph).unwrap();
    let plan = AcceptedPlan::check(graph, plan, ROOMY).unwrap();
    let buffers = Buffers {
        block: 1_024,
        events: 1_024,
        passes: 256,
    };
    let player = |device, first| {
        let start = Start {
            first: RenderFrame::new(first),
            pre_roll: 0,
            from: Quarters::ZERO,
            looping: None,
            pulse: steady(120),
        };
        let devices: Devices = vec![Box::new(device), Box::new(Lag::new(&[]))];
        split(plan.clone(), devices, &start, buffers, NodeId::new(1)).unwrap()
    };
    let kept = Kept::new(Box::new(CountKeys), 0);
    let (old, turn) = kept.place(0);
    let (new, share) = kept.share(0, None, &std::sync::Arc::default());
    let (mut first, mut before) = player(old, 0);
    let (mut second, mut after) = player(new, 256);
    let source = NodeId::new(0);
    turn.begin();
    // Leave the player holding the last reference to the first history.
    drop(turn);
    share.begin(512, 0);
    first.play_now(source, RenderFrame::new(0), NOTE).unwrap();
    let mut out = [[0.0; 2]; 256];
    assert!(!share.tidy());
    let initial = TOUCHED.get();
    before.play(&mut out);
    assert_eq!(TOUCHED.get(), initial);
    assert_eq!(out[0], [1.0, 0.0]);
    let before_cleanup = TOUCHED.get();
    assert!(share.tidy());
    assert!(
        TOUCHED.get() > before_cleanup,
        "the editor frees the first history"
    );
    // A live input has room for two blocks' worth of events at once.
    for _ in 0..2_048 {
        second
            .play_now(source, RenderFrame::new(256), Payload::on(61))
            .unwrap();
    }
    share.turn.take();
    let touched = TOUCHED.get();
    after.play(&mut out);
    let changes = TOUCHED.get() - touched;
    assert_eq!(out[0], [2_048.0, 1.0]);
    assert_eq!(changes, 0);

    share.end();
    assert!(!share.tidy());
    let touched = TOUCHED.get();
    after.play(&mut out);
    assert_eq!(TOUCHED.get(), touched);
    assert!(share.tidy());
}

/// Devices let go of the tempos that they had while they play, and nobody may free
/// them there. Everyone else has forgotten them by then.
#[test]
fn a_song_that_changes_its_tempo_and_goes_round_never_touches_the_heap() {
    // Something new every 240 frames at first, and what follows is always another.
    let song = |last: i64| {
        let points = (0..80).map(|n| {
            let curve = [Curve::Hold, Curve::Ramp][usize::from(n % 3 == 1)];
            let speed = if n < 40 { 120 + n % 2 * 60 } else { last + n };
            point(q(n, 100), speed, curve)
        });
        Pulse::from(TempoMap::new(48_000, points.collect()).unwrap())
    };
    let engine = |which: usize| {
        let nodes = vec![node(&[], &[257]), node(&[(0, 0, 0)], &[])];
        let devices = || -> Devices { vec![Box::new(Lag::new(&[257])), Box::new(Lag::new(&[]))] };
        let start = Start {
            first: RenderFrame::new(0),
            pre_roll: 0,
            from: Quarters::ZERO,
            looping: Loop::new(q(1, 100), q(38, 100)),
            pulse: song(200),
        };
        let buffers = Buffers {
            block: 128,
            events: 16,
            passes: 16,
        };
        // The others would remember how they started.
        let engines = every(&Graph { nodes }, devices, &start, buffers);
        engines.into_iter().nth(which).unwrap().unwrap()
    };
    for which in 0..3 {
        let mut engine = engine(which);
        // The devices of these tests settle down first.
        engine.render(128).unwrap();
        for round in 0..150 {
            let from = Occurrence::new(engine.next().get() + 128);
            engine.change_pulse(from, &song(200 + round)).unwrap();
            let before = TOUCHED.get();
            engine.render(128).unwrap();
            assert_eq!(TOUCHED.get(), before, "{engine:?}, round {round}");
        }
    }
}

#[test]
fn sorting_a_full_block_of_live_releases_and_queued_strikes_never_touches_the_heap() {
    let graph = Graph {
        nodes: vec![node(&[], &[0]), node(&[(0, 0, 0)], &[])],
    };
    let plan = compile(&graph).unwrap();
    let plan = AcceptedPlan::check(graph, plan, ROOMY).unwrap();
    let buffers = Buffers {
        block: 1024,
        events: 1024,
        passes: 256,
    };
    let start = Start {
        first: RenderFrame::new(0),
        pre_roll: 0,
        from: Quarters::ZERO,
        looping: None,
        pulse: steady(120),
    };
    let devices: Devices = vec![Box::new(CountKeys), Box::new(Lag::new(&[]))];
    let (mut controls, mut sound) = split(plan, devices, &start, buffers, NodeId::new(1)).unwrap();
    let source = NodeId::new(0);
    let at = RenderFrame::new(0);
    for i in 0..1920_u16 {
        let key = u8::try_from(i % 128).unwrap();
        controls.play_now(source, at, Payload::on(key)).unwrap();
    }
    for key in 0..128 {
        controls
            .play_by_hand(source, at, Payload::off(key))
            .unwrap();
    }
    let mut out = [[0.0; 2]; 256];
    let before = TOUCHED.get();
    sound.play(&mut out);
    let changes = TOUCHED.get() - before;
    assert_eq!(changes, 0);
    assert_eq!(out[0], [1920.0, 128.0]);
}
