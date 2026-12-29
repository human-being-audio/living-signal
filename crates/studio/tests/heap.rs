//! Whatever is put on, taken off or let go, the audio thread never touches the
//! heap. Preparing a sound off that thread has its own allocation costs.

mod common;

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::{Cell, RefCell},
    hint::black_box,
    rc::Rc,
};

use common::{jam, q};
use project::{Chain, Edit};
use studio::{Command, Gesture, Midi, Show, Sounds, Studio, Venue};

thread_local! {
    static TOUCHED: Cell<u32> = const { Cell::new(0) };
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
fn reading_a_recording_and_preparing_a_filter_each_allocate_only_the_result() {
    let file = sound::write(48_000, &[[0.5, -0.25]; 256]);
    let before = TOUCHED.get();
    let recording = sound::Recording::read(&file).expect("a stereo file");
    black_box(&recording);
    assert_eq!(TOUCHED.get(), before + 1, "only the decoded frames");
    assert_eq!(recording.frames.len(), 256);

    let before = TOUCHED.get();
    let filter = sound::Filter::new(1.0);
    black_box(&filter);
    assert_eq!(TOUCHED.get(), before + 1, "the complete filter table");
    assert_eq!(filter.reach(), 96);
}

/// Where both halves of a show go.
#[derive(Clone, Default)]
struct Hall(Rc<RefCell<Option<(Show, Sounds)>>>);

impl Venue for Hall {
    fn sample_rate(&self) -> u32 {
        48_000
    }

    fn begin(&mut self, show: Show, sounds: Sounds) {
        *self.0.borrow_mut() = Some((show, sounds));
    }
}

impl Hall {
    /// Let some buffers go by, of all sorts of lengths. Returns the loudest.
    fn play(&self, buffers: usize) -> f32 {
        let mut both = self.0.borrow_mut();
        let (show, sounds) = both.as_mut().expect("it is open");
        let mut room = [[0.0; 2]; 2_000];
        let mut loudest = 0.0_f32;
        for length in [480, 37, 1, 256, 2_000, 129]
            .into_iter()
            .cycle()
            .take(buffers)
        {
            assert!(show.step());
            let out = &mut room[..length];
            let before = TOUCHED.get();
            sounds.fill(out, 1);
            assert_eq!(TOUCHED.get(), before);
            let sides = out.iter().flatten();
            loudest = sides.fold(loudest, |loudest, side| loudest.max(side.abs()));
        }
        loudest
    }
}

#[test]
fn the_audio_thread_never_touches_the_heap() {
    let hall = Hall::default();
    let mut studio = Studio::new(jam(), Box::new(hall.clone()));
    studio.look();
    assert!(TOUCHED.get() > 0, "the counter is not counting");
    assert_eq!(hall.play(500), 0.0);
    let keys = studio.controller();
    studio.act(Command::PlayOn(Some(1)));
    for round in 0..4 {
        let key = 40 + round;
        keys.say(Midi::NoteOn {
            channel: 0,
            key,
            velocity: touch::Velocity::from_7_bits(100),
        });
        assert!(hall.play(50) > 0.05);
        // From a key that is held to a run, from that to another, and to rest. Every
        // other time with a click.
        studio.act(Command::Metronome(round % 2 == 0));
        studio.act(Command::Play);
        assert!(hall.play(50) > 0.05);
        studio.act(Command::PlayFrom(q(8, 1)));
        hall.play(usize::from(round));
        studio.act(Command::PlayFrom(q(4, 1)));
        studio.act(Command::Perform(Gesture::LaunchScene(0)));
        assert!(hall.play(50) > 0.05);
        studio.act(Command::Metronome(round % 2 == 1));
        assert!(hall.play(50) > 0.05);
        // The bass plays on while the drums go and come back, and so do its latencies.
        for edit in [
            Command::Edit(Edit::RemoveTrack(0)),
            Command::Undo,
            Command::Edit(Edit::Chain {
                track: 1,
                change: Chain::Remove(2),
            }),
            Command::Undo,
        ] {
            studio.act(edit);
            let is_changing = |studio: &Studio| studio.now().is_some_and(|now| now.changing);
            for _ in 0..100 {
                hall.play(6);
                studio.look();
                if !is_changing(&studio) {
                    break;
                }
            }
            assert!(!is_changing(&studio), "they never took over");
        }
        studio.act(Command::Stop);
        // A tempo needs other devices, and comes in while the tail rings.
        studio.act(Command::Tempo(q(100 + i64::from(round), 1)));
        hall.play(1_000);
        studio.look();
        assert!(!studio.is_sounding());
    }
    assert_eq!(studio.problem(), None);
}

#[test]
fn exchanging_heap_owned_work_neither_allocates_nor_destroys_it() {
    use headless::handover::channel;
    use std::sync::mpsc::{TryRecvError, TrySendError};
    let (mut tx, mut rx) = channel::<_, 2>();
    let mut first = vec![1_u64; 4096].into_boxed_slice();
    let mut second = vec![2_u64; 4096].into_boxed_slice();
    let mut third = vec![3_u64; 4096].into_boxed_slice();
    let before = TOUCHED.get();
    for _ in 0..10_000 {
        assert_eq!(rx.try_recv(), Err(TryRecvError::Empty));
        tx.try_send(first).unwrap();
        tx.try_send(second).unwrap();
        let Err(TrySendError::Full(back)) = tx.try_send(third) else {
            panic!("a full return must give back the work");
        };
        third = back;
        first = rx.try_recv().unwrap();
        second = rx.try_recv().unwrap();
    }
    assert_eq!(TOUCHED.get(), before);
    drop(rx);
    let before = TOUCHED.get();
    let rejected = tx.try_send(first);
    assert_eq!(TOUCHED.get(), before);
    assert!(matches!(rejected, Err(TrySendError::Disconnected(_))));
}

#[test]
fn even_a_full_or_closed_recorder_uses_no_heap_in_the_input_callback() {
    for size in [32, 256, 1024] {
        let (mut ear, inlet) = tape::ear(tape::Shape {
            rate: 48_000,
            channels: 2,
        });
        let block = vec![0.25; size * 2];
        let before = TOUCHED.get();
        for frame in (0_u64..12 * 48_000).step_by(size) {
            ear.hear(&block, frame * 1_000_000_000 / 48_000);
        }
        assert_eq!(TOUCHED.get(), before);
        drop(inlet);
        let before = TOUCHED.get();
        ear.hear(&block, 12_000_000_000);
        assert_eq!(TOUCHED.get(), before);
    }
}

#[cfg(not(target_family = "wasm"))]
#[path = "common/search.rs"]
mod search;

#[cfg(not(target_family = "wasm"))]
#[test]
fn starting_replacing_stopping_and_finishing_an_audition_never_touch_the_heap() {
    let hall = Hall::default();
    let mut studio = Studio::new(project::Project::default(), Box::new(hall.clone()));
    let (_folder, file) = search::held(&mut studio, "heap");
    search::play(&mut studio, file, 0);
    assert!((hall.play(1) - 0.125).abs() < f32::EPSILON);
    search::play(&mut studio, file, 500);
    assert!(hall.play(1) > 0.0);
    studio.act(Command::StopAudition);
    assert!(hall.play(4) > 0.0);
    studio.look();
    assert_eq!(hall.play(2), 0.0);
    search::play(&mut studio, file, 0);
    assert!(hall.play(120) > 0.0);
    studio.look();
    assert!(!studio.browsing());
}
