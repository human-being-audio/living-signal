//! The jam as it is played live: one side decides, and the other makes sound.

#![expect(
    clippy::manual_assert_eq,
    reason = "a failure would print a million samples"
)]

mod long;
mod racks;
mod speed;
mod touched;

use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
    iter::Peekable,
    sync::{Arc, Mutex},
};

use engine::{Event, Inputs, Now, Outputs, Payload, Processor};
use headless::{FADE, Frame, Jam, Player, Quantize, Session, SessionError, Setup, Stage, jam};
use model::{Action, Clip, ClipId, Note, NoteEvent, Placement, Scene, Song};
use timing::{Loop, NodeId, ProjectFrame, Quarters, Tempo, TempoMap};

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

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn song() -> Song {
    let clip = |length, notes: &[(i64, i64, u8)]| {
        let note = |&(at, length, key)| Note {
            at: q(at, 4),
            length: q(length, 4),
            key,
            ..Note::default()
        };
        Clip::new(q(length, 1), notes.iter().map(note).collect()).expect("a valid clip")
    };
    let clips = vec![
        clip(4, &[(0, 1, 36), (10, 1, 36)]),
        clip(8, &[(0, 6, 29), (6, 8, 32), (16, 14, 27)]),
        clip(4, &[(0, 1, 36), (4, 1, 36), (8, 1, 36), (12, 1, 36)]),
        clip(4, &[(0, 3, 41), (3, 3, 44), (6, 10, 39)]),
    ];
    let whole = |clip| {
        let (at, length) = (Quarters::ZERO, q(64, 1));
        vec![Placement {
            rolls: timing::Rolls::default(),
            clip: ClipId::new(clip),
            at,
            length,
            offset: Quarters::ZERO,
        }]
    };
    let tempo = Tempo::new(48_000, 174, 1).expect("a real tempo");
    let tempo = TempoMap::steady(tempo).expect("a playable tempo");
    let song = Song::new(tempo, clips, vec![whole(0), whole(1)]).expect("valid");
    song.with_controls(vec![vec![]]).expect("valid")
}

const END: usize = 480_000;

const LIVE: Setup = Setup {
    ahead: 2_400,
    from: Quarters::ZERO,
    looping: None,
    warm_up: None,
    engine: headless::Which::Live,
};

type Gesture = fn(&mut Player);

/// What the musician does, and the first frame at which they do it.
fn gestures() -> Vec<(i64, Gesture)> {
    vec![
        (90_000, |player| {
            let drop = [2, 3].map(|clip| Action::Launch(ClipId::new(clip)));
            player
                .launch(&Scene(drop.to_vec()), Quantize::Bar)
                .expect("a valid scene");
            player.turn(0, 1.0, Quantize::Bar).expect("a real control");
        }),
        (200_000, |player| {
            let stop = Scene(vec![Action::Leave, Action::Stop]);
            player
                .launch(&stop, Quantize::Beats(1))
                .expect("a valid scene");
        }),
        (300_000, |player| {
            let back = Scene(vec![Action::BackToArrangement; 2]);
            player.launch(&back, Quantize::Off).expect("a valid scene");
            player.turn(0, 0.0, Quantize::Off).expect("a real control");
        }),
    ]
}

/// How many frames of sound have been played.
fn played(player: &Player) -> i64 {
    let heard = player.heard().expect("small").get() - player.from().get();
    heard + i64::from(player.wait().get())
}

/// What the captured take sounds like on some devices, played offline, and how
/// long they take to be heard.
fn replayed(player: &Player, jam: Jam) -> (Vec<Frame>, usize) {
    let tempo = song().tempo().clone();
    let frame = |frame| tempo.quarters_at(ProjectFrame::new(frame));
    let end = player.from().get() + i64::try_from(END).expect("small");
    let take = player.capture(frame(end)).expect("it fits");
    let setup = Setup {
        from: frame(player.from().get()),
        ..Setup::default()
    };
    let mut replay = Session::new(take, jam.rig(), setup).expect("it fits");
    for _ in 0..END.div_ceil(1_000) {
        replay.render(1_000).expect("nothing goes wrong");
    }
    (replay.heard(), replay.wait().get() as usize)
}

/// Do whatever is due by now.
fn act(player: &mut Player, gestures: &mut Peekable<impl Iterator<Item = (i64, Gesture)>>) {
    while let Some((_, gesture)) = gestures.next_if(|&(at, _)| played(player) >= at) {
        gesture(player);
    }
}

/// Play everything on one thread, and insist that the audio side never touches
/// the heap. Returns what was heard and how far into it devices changed.
fn play_through(
    player: &mut Player,
    stage: &mut Stage,
    gestures: Vec<(i64, Gesture)>,
) -> (Vec<Frame>, Vec<usize>) {
    let mut heard = vec![[0.0; 2]; END];
    let (mut gestures, mut changes) = (gestures.into_iter().peekable(), vec![]);
    // Sound cards ask for all sorts of lengths.
    let mut lengths = [480, 512, 37, 1, 1_024, 2_000, 480, 129]
        .into_iter()
        .cycle();
    let mut left = &mut heard[..];
    while !left.is_empty() {
        act(player, &mut gestures);
        let changing = player.is_changing();
        // Each call only takes so long, and some computers are slow.
        for _ in 0..if changing { 50 } else { 1 } {
            player.keep_up().expect("nothing goes wrong");
        }
        if changing && !player.is_changing() {
            let at = player
                .changed_at()
                .map(|at| usize::try_from(at.get() - player.from().get()));
            changes.extend(at.map(|at| at.expect("nothing goes wrong")));
        }
        let length = lengths.next().expect("nothing goes wrong").min(left.len());
        let (block, rest) = left.split_at_mut(length);
        let before = TOUCHED.get();
        stage.play(block);
        assert_eq!(TOUCHED.get(), before, "at frame {}", played(player));
        left = rest;
    }
    assert_eq!(player.health(), engine::Health::default());
    (heard, changes)
}

#[test]
fn the_audio_side_never_touches_the_heap_and_plays_what_the_take_says() {
    let (mut player, mut stage) = Player::live(song(), jam([0, 0]), LIVE).unwrap();
    let (heard, changes) = play_through(&mut player, &mut stage, gestures());
    assert_eq!(changes, [] as [usize; 0]);
    assert!(heard == replayed(&player, Jam::default()).0[..END]);
}

const SHORTER: Jam = Jam {
    nudges: [0; 2],
    spectral: false,
    echo: None,
};
const ECHO: Jam = Jam {
    echo: Some(12_414),
    ..SHORTER
};

/// The same performance, with the devices changed three times on the way.
fn changes() -> Vec<(i64, Gesture)> {
    let mut all = gestures();
    all.push((60_000, |player| {
        player.change(SHORTER.rig()).expect("it fits");
    }));
    all.push((180_000, |player| {
        player.change(ECHO.rig()).expect("it fits");
    }));
    all.push((320_000, |player| {
        player.change(jam([0, 0])).expect("it fits");
    }));
    all.sort_by_key(|&(at, _)| at);
    all
}

/// Before each change it is exactly the old devices, and after a short fade it
/// is exactly the new ones, as if they had been there from the start.
fn check_changes(player: &Player, heard: &[Frame], changes: &[usize]) {
    let fade = FADE as usize;
    let wait = player.wait().get() as usize;
    let rigs = [Jam::default(), SHORTER, ECHO, Jam::default()];
    let on: Vec<_> = rigs.iter().map(|&jam| replayed(player, jam)).collect();
    // Everything is compared by its place in the song.
    let part = |n: usize, from: usize, to: usize| &on[n].0[from + on[n].1..to + on[n].1];
    let mut from = 0;
    for (n, &at) in changes.iter().chain([&(END - wait)]).enumerate() {
        assert!(
            heard[from + wait..at + wait] == *part(n, from, at),
            "devices {n}, up to {at}"
        );
        from = at + fade;
        if n < changes.len() {
            let both = part(n, at, from).iter().zip(part(n + 1, at, from));
            for ((step, (old, new)), heard) in (1_u8..=255).zip(both).zip(&heard[at + wait..]) {
                let share = f32::from(step) / 256.0;
                let near = |side: usize| {
                    let expected = old[side] + (new[side] - old[side]) * share;
                    (heard[side] - expected).abs() < 1e-6
                };
                assert!(near(0) && near(1), "{step} frames into change {n}");
            }
        }
    }
}

#[test]
fn devices_change_while_playing_without_a_jump() {
    let (mut player, mut stage) = Player::live(song(), jam([0, 0]), LIVE).unwrap();
    let (heard, changes) = play_through(&mut player, &mut stage, changes());
    assert_eq!(changes.len(), 3);
    check_changes(&player, &heard, &changes);
}

/// The clicks are the only difference, and they cost the audio side nothing that it would
/// have to wait for.
#[test]
fn a_metronome_never_touches_the_heap_and_leaves_the_song_as_it_is() {
    let play = |clicks: bool| {
        let (mut player, mut stage) = Player::live(song(), jam([0, 0]), LIVE).unwrap();
        let mut all = changes();
        if clicks {
            // On from the start, off for a while, and on when devices are changing.
            all.push((-1_000_000, |player| player.metronome(true)));
            all.push((100_000, |player| player.metronome(false)));
            all.push((180_001, |player| player.metronome(true)));
            all.sort_by_key(|&(at, _)| at);
        }
        let (heard, changes) = play_through(&mut player, &mut stage, all);
        assert_eq!(changes.len(), 3);
        (heard, changes, player.wait().get() as usize)
    };
    let ((with, changed, wait), (without, same, _)) = (play(true), play(false));
    let bits = |frame: Frame| frame.map(f32::to_bits);
    let is_even = |at: usize| bits(with[at]) == bits(without[at]);
    let begins = |at: usize| (0..at).rev().take(64).all(is_even) && !is_even(at);
    let found: Vec<_> = (0..END).filter(|&at| begins(at)).collect();
    // A beat lasts 480,000 / 29 frames. They are off for part of the time.
    let beats = (0..29).map(|beat| wait + (beat * 480_000_usize).div_ceil(29));
    let off = 100_000..182_000;
    let expected: Vec<_> = beats.filter(|at| *at < END && !off.contains(at)).collect();
    // The devices come in when they are ready, which is not always at the same frame.
    if changed == same {
        assert_eq!(found, expected);
    } else {
        assert!(expected.iter().all(|&at| !is_even(at)));
    }
}

/// The loop changes too, before, while and after the devices do. What was heard
/// is one long Arrangement in the end, whatever repeated.
#[test]
fn a_loop_changes_while_playing_and_so_do_the_devices() {
    let looping = |at, length| Loop::new(q(at, 1), q(at + length, 1));
    let from = |player: &mut Player, looping| player.change_loop(looping).expect("it fits");
    let setup = Setup {
        looping: looping(2, 3),
        ..LIVE
    };
    let mut all = changes();
    all.push((30_000, |player| {
        let looping = Loop::new(q(1, 1), q(5, 1));
        let from = player.change_loop(looping).expect("it fits");
        assert!(from >= player.performance().furthest());
        assert_eq!(player.looping(), looping);
    }));
    all.push((60_001, |player| {
        // The new devices are still on their way in.
        assert!(player.is_changing());
        player
            .change_loop(Loop::new(q(3, 1), q(9, 1)))
            .expect("it fits");
    }));
    all.push((250_000, |player| {
        player.change_loop(None).expect("it fits");
    }));
    all.push((330_000, |player| {
        player
            .change_loop(Loop::new(q(0, 1), q(1, 1)))
            .expect("it is behind");
    }));
    all.sort_by_key(|&(at, _)| at);
    let (mut player, mut stage) = Player::live(song(), jam([0, 0]), setup).unwrap();
    let (heard, changes) = play_through(&mut player, &mut stage, all);
    assert_eq!(changes.len(), 3);
    let route = player.performance().route().clone();
    let last = song().tempo().quarters_at(ProjectFrame::new(400_000));
    // From beat 9 and from beat 15. Before that it was never reached, and after
    // that nothing repeats.
    assert_eq!(route.pass_at(last), Ok(2));
    check_changes(&player, &heard, &changes);
    assert_eq!(from(&mut player, None), from(&mut player, None));
}

/// Wherever a song starts, what is done to it from there on is the same.
#[test]
fn a_song_can_be_performed_from_the_middle() {
    let from = |from| Setup { from, ..LIVE };
    // Between two frames, and in the middle of a note.
    let (mut player, mut stage) = Player::live(song(), jam([0, 0]), from(q(50, 3))).unwrap();
    let (heard, changes) = play_through(&mut player, &mut stage, changes());
    assert_eq!(changes.len(), 3);
    check_changes(&player, &heard, &changes);

    let (mut player, _stage) = Player::live(song(), jam([0, 0]), from(q(16, 1))).unwrap();
    // 48,000 frames a second at 174 BPM.
    let began = 264_828;
    let wait = i64::from(player.wait().get());
    assert_eq!(player.heard().unwrap().get(), began - wait);
    let drop = [2, 3].map(|clip| Action::Launch(ClipId::new(clip)));
    let drop = Scene(drop.to_vec());
    let launch = player.launch(&drop, Quantize::Bar).unwrap();
    assert_eq!((launch.position, launch.held_by), (q(16, 1), None));
    assert_eq!(launch.frame.get(), wait, "in the listener's own frames");
    assert_eq!(launch.earliest.unwrap().get(), wait);
    player.keep_up().unwrap();
    let launch = player.launch(&drop, Quantize::Bar).unwrap();
    assert_eq!((launch.position, launch.held_by), (q(20, 1), Some(1)));
}

/// `WebAssembly` runs these tests on a single thread.
#[cfg(not(target_family = "wasm"))]
#[test]
fn two_threads_play_the_same_thing_as_one() {
    play_on_threads(480, LIVE);
}

/// The desktop warm-up and all six hardware requests.
#[cfg(not(target_family = "wasm"))]
#[test]
fn each_buffer_size_plays_through_three_changes_on_two_threads() {
    let setup = Setup {
        warm_up: Some(480_000),
        ..LIVE
    };
    for frames in [32, 64, 128, 256, 512, 1_024] {
        play_on_threads(frames, setup);
    }
}

#[cfg(not(target_family = "wasm"))]
fn play_on_threads(frames: usize, setup: Setup) {
    use std::sync::atomic::{AtomicI64, Ordering};

    let (mut player, mut stage) = Player::live(song(), jam([0, 0]), setup).expect("it fits");
    let handed_over = AtomicI64::new(0);
    let mut at = vec![];
    let heard = std::thread::scope(|scope| {
        let audio = scope.spawn(|| {
            let mut heard = vec![[0.0; 2]; END];
            let mut at = 0;
            for block in heard.chunks_mut(frames) {
                at += i64::try_from(block.len()).expect("small");
                // As fast as it can, but a real sound card would not overtake.
                while handed_over.load(Ordering::Acquire) < at {
                    std::thread::yield_now();
                }
                let before = TOUCHED.get();
                stage.play(block);
                assert_eq!(TOUCHED.get(), before);
            }
            heard
        });
        let mut gestures = changes().into_iter().peekable();
        while !audio.is_finished() {
            act(&mut player, &mut gestures);
            let (next, changing) = (played(&player), player.is_changing());
            player.keep_up().expect("nothing goes wrong");
            // How soon new devices are warm depends on the computer. This one may
            // be busy, and the sound goes on much faster than anyone hears it.
            for _ in 0..50 {
                if player.is_changing() {
                    player.keep_up().expect("nothing goes wrong");
                }
            }
            if changing && !player.is_changing() {
                let changed = player.changed_at().expect("it has changed");
                at.push(usize::try_from(changed.get()).expect("it is early"));
            }
            // Leave out the block that may have started since.
            handed_over.store(next + i64::from(setup.ahead), Ordering::Release);
        }
        audio.join().expect("nobody panics")
    });
    assert_eq!(player.health(), engine::Health::default());
    assert_eq!(at.len(), 3);
    check_changes(&player, &heard, &at);
}

#[test]
fn a_short_warm_up_is_enough_for_devices_that_forget() {
    // With nothing but the kick, every hit starts over.
    let kick = || {
        let song = song();
        let tracks = vec![song.track(0).to_vec(), vec![]];
        Song::new(song.tempo(), song.clips().to_vec(), tracks).expect("valid")
    };
    let setup = Setup {
        warm_up: Some(60_000),
        ..LIVE
    };
    let (mut player, mut stage) = Player::live(kick(), jam([0, 0]), setup).unwrap();
    let change: Gesture = |player| player.change(SHORTER.rig()).expect("it fits");
    let (heard, changes) = play_through(&mut player, &mut stage, vec![(200_000, change)]);
    let mut replay = Session::new(kick(), SHORTER.rig(), Setup::default()).unwrap();
    (0..480).for_each(|_| replay.render(1_000).unwrap());
    let (at, waited) = (changes[0] + FADE as usize, replay.wait().get() as usize);
    let wait = player.wait().get() as usize;
    assert!(heard[at + wait..] == replay.heard()[at + waited..END - wait + waited]);
}

/// Sends more notes than anyone has room for.
struct Flood;

impl Processor for Flood {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        let at = now.block.offset(0).expect("a block is never empty");
        let note = Event {
            occurrence: now.occurrence,
            at,
            payload: Payload::on(1),
        };
        (0..5_000).for_each(|_| outputs.send(0, note));
    }
}

#[test]
fn a_repeated_binding_cannot_replace_a_track_or_a_control() {
    let (mut player, _) = Player::live(song(), jam([0, 0]), LIVE).unwrap();
    let mut tracks = SHORTER.rig();
    tracks.tracks[1].track = tracks.tracks[0].track;
    assert_eq!(player.change(tracks), Err(SessionError::WrongTracks));
    let mut controls = SHORTER.rig();
    controls.controls.push(controls.controls[0]);
    assert_eq!(player.change(controls), Err(SessionError::WrongTracks));
    assert!(!player.is_changing());
}

#[test]
fn devices_that_do_not_work_never_take_over() {
    let (mut player, mut stage) = Player::live(song(), jam([0, 0]), LIVE).unwrap();
    let mut unfit = SHORTER.rig();
    unfit.tracks.pop();
    assert_eq!(player.change(unfit), Err(SessionError::WrongTracks));
    assert!(!player.is_changing());

    let broken: Gesture = |player| {
        let mut rig = SHORTER.rig();
        rig.devices[0] = Box::new(Flood);
        player.change(rig).expect("nobody can tell yet");
        assert_eq!(player.change(SHORTER.rig()), Err(SessionError::Busy));
    };
    let (heard, changes) = play_through(&mut player, &mut stage, vec![(100_000, broken)]);
    assert_eq!(
        (changes, player.is_changing()),
        (vec![], false),
        "it was given up"
    );
    let node = NodeId::new(0);
    let lost = SessionError::Render(engine::RenderError::EventsFull { node });
    assert_eq!(player.refused(), Some(lost));
    assert_eq!(player.refused(), None, "it is said once");
    assert!(
        heard == replayed(&player, Jam::default()).0[..END],
        "nobody heard anything"
    );
}

/// Whether there is any sound in a frame.
fn is_loud(frame: Frame) -> bool {
    frame.iter().any(|&side| side != 0.0)
}

/// Play some frames, and return the loudest.
fn loudest(player: &mut Player, stage: &mut Stage, frames: usize) -> f32 {
    let mut peak = 0.0_f32;
    for _ in 0..frames.div_ceil(480) {
        player.keep_up().expect("nothing goes wrong");
        let mut block = [[0.0; 2]; 480];
        stage.play(&mut block);
        peak = block
            .iter()
            .flatten()
            .fold(peak, |peak, side| peak.max(side.abs()));
    }
    peak
}

/// The moment of the song and the place in it, wherever this device works.
type Places = Arc<Mutex<Vec<(i64, Quarters)>>>;

/// Writes down where in the song it is told that it is.
struct Where(Places);

impl Processor for Where {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, _: &mut Outputs<'_>) {
        let first = now.block.offset(0).expect("a block is never empty");
        if let Some(place) = now.position_at(first) {
            let mut places = self.0.lock().expect("nobody panics");
            places.push((now.occurrence.get(), place));
        }
    }
}

/// The devices are told where the song is by their engine. It has to be where
/// the performance says, however the loop and the devices change.
#[test]
fn devices_are_where_the_performance_is_when_the_loop_changes() {
    let places = Places::default();
    let rig = |jam: Jam| {
        let mut rig = jam.rig();
        // The first of its chain, and one that hears it late.
        for device in [0, 3] {
            rig.devices[device] = Box::new(Where(Arc::clone(&places)));
        }
        rig
    };
    let (mut player, mut stage) = Player::live(song(), rig(Jam::default()), LIVE).unwrap();
    let looping = |at: i64, length: i64| Loop::new(q(at, 1), q(at + length, 1));
    let mut checked = 0;
    for (step, looping) in [looping(1, 3), looping(0, 7), None, looping(20, 1)]
        .into_iter()
        .enumerate()
    {
        player.change_loop(looping).unwrap();
        if step == 1 {
            player.change(rig(SHORTER)).unwrap();
        }
        loudest(&mut player, &mut stage, 120_000);
        let route = player.performance().route();
        let tempo = song().tempo().clone();
        for (played, place) in places.lock().unwrap().drain(..) {
            let beat = tempo.quarters_at(ProjectFrame::new(played));
            assert_eq!(route.place(beat), Ok(place), "step {step}, {played}");
            checked += usize::from(beat != place);
        }
    }
    assert!(!player.is_changing());
    assert!(checked > 500, "only {checked} after the song came back");
}

/// Stopping, resting, falling asleep and waking up all happen on the audio
/// thread, and so do changes that are given up.
#[test]
fn the_audio_side_never_touches_the_heap_when_the_song_stops_either() {
    for changes in [false, true] {
        let (mut player, mut stage) = Player::live(song(), jam([0, 0]), LIVE).unwrap();
        let mut go_on = |player: &mut Player, frames: usize| {
            let mut block = [[0.0; 2]; 480];
            for _ in 0..frames / block.len() {
                player.keep_up().unwrap();
                let before = TOUCHED.get();
                stage.arrive(block.len());
                stage.play(&mut block);
                assert_eq!(TOUCHED.get(), before, "at frame {}", played(player));
            }
        };
        go_on(&mut player, 48_000);
        // As many keys as there are, so that all of them have to go up at once.
        for key in 0..=u8::MAX {
            player.press(1, NoteEvent::on(key), None).unwrap();
        }
        go_on(&mut player, 4_800);
        if changes {
            player.change(SHORTER.rig()).unwrap();
            for _ in 0..200 {
                player.keep_up().unwrap();
            }
            go_on(&mut player, 480);
        }
        assert_eq!(player.stop(), changes);
        go_on(&mut player, 480_000);
        assert!(player.is_asleep());
        let key = 40;
        player.press(1, NoteEvent::on(key), None).unwrap();
        player.change(ECHO.rig()).unwrap();
        go_on(&mut player, 48_000);
        assert!(!player.is_asleep() && !player.is_changing());
        player.press(1, NoteEvent::off(key), None).unwrap();
        go_on(&mut player, 960_000);
        assert!(player.is_asleep());
        assert_eq!(player.health(), engine::Health::default());
    }
}

/// Input, resampling, the feedback check and the stage all share the same
/// constraint, even on the first call and when an edit changes the graph.
#[test]
fn monitoring_between_two_rates_never_touches_the_heap() {
    let (mut ear, inlet) = tape::ear(tape::Shape {
        rate: 44_100,
        channels: 1,
    });
    let callback = Arc::default();
    let input = headless::Monitor::new(inlet.live(), 0, false, 48_000, Arc::clone(&callback));
    let project = project::Project {
        tracks: vec![project::Track::default()].into(),
        ..project::Project::default()
    };
    let monitors = [(project.tracks[0].id.get(), input)].into();
    let rig = || {
        headless::build_monitored(&project, 48_000, None, (&|_, _| None, &|_| None), &monitors)
            .expect("a playable project")
            .rig
    };
    let song = project.song(48_000).expect("a valid song");
    let (mut player, mut stage) = Player::at_rest(&song, rig(), LIVE).expect("it fits");
    let mut out = [[0.0; 2]; 480];
    for block in 0..100 {
        if block == 45 {
            player.change(rig()).expect("no other change");
        }
        player.keep_up().expect("the song keeps playing");
        let before = TOUCHED.get();
        ear.hear(&[0.5; 441], block * 10_000_000);
        callback.tell((block + 1) * 10_000_000, out.len());
        stage.play(&mut out);
        assert_eq!(TOUCHED.get(), before, "at block {block}");
    }
    assert!(out[0][0] > 0.49);
    assert!(!player.is_changing());
}
