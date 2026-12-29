//! Two tracks, a sidechain, a scene, a stop, a return and a capture.

#![expect(
    clippy::manual_assert_eq,
    reason = "a failure would print a million samples"
)]

mod exports;
mod oversampling;

use engine::Frame;
use headless::{LaunchError, Quantize, Session, Setup, Which, jam};
use model::{Action, Clip, ClipId, Note, NoteEvent, Placement, Scene, Song, Source};
use timing::{Loop, Occurrence, ProjectFrame, Quarters, RenderFrame, Tempo, TempoMap};

use exports::bass_only;

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

/// The jam's only control.
const OVERSAMPLING: usize = 0;

const KICK: usize = 0;
const BASS: usize = 1;
const RATE: u32 = 48_000;

/// What the bass goes through before it is heard: 32 frames kept for
/// oversampling, 6,144 of lookahead and a master device of 31.
const LEAD: i64 = 6_207;

/// At 120 BPM and 48 kHz a bar is 96,000 frames.
const BAR: i64 = 96_000;

fn song(rate: u32, tempo: u32, arranged: bool) -> Song {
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
    let placed = |clip| Placement {
        rolls: timing::Rolls::default(),
        clip: ClipId::new(clip),
        at: q(0, 1),
        length: q(64, 1),
        offset: Quarters::ZERO,
    };
    let tracks = if arranged {
        vec![vec![placed(0)], vec![placed(1)]]
    } else {
        vec![vec![]; 2]
    };
    let tempo = Tempo::new(rate, tempo, 1).expect("a real tempo");
    Song::new(
        TempoMap::steady(tempo).expect("a playable tempo"),
        clips,
        tracks,
    )
    .and_then(|song| song.with_controls(vec![vec![]]))
    .expect("valid")
}

fn launch(clip: u32) -> Action {
    Action::Launch(ClipId::new(clip))
}

fn drop_scene() -> Scene {
    Scene(vec![launch(2), launch(3)])
}

fn render_to(session: &mut Session, frame: i64, block: u32) {
    while session.next().get() < frame {
        let left = u32::try_from(frame - session.next().get()).expect("a short test");
        session.render(left.min(block)).expect("nothing goes wrong");
    }
}

/// Whether there is any sound in a frame.
fn is_loud(frame: Frame) -> bool {
    frame.iter().any(|&side| side != 0.0)
}

/// Sound that is the same on both sides, as one of them.
fn mono(audio: &[Frame]) -> Vec<f32> {
    assert!(
        audio
            .iter()
            .all(|[left, right]| left.to_bits() == right.to_bits())
    );
    audio.iter().map(|&[left, _]| left).collect()
}

fn first_sound(audio: &[Frame]) -> i64 {
    let first = audio.iter().position(|&frame| is_loud(frame));
    i64::try_from(first.expect("it makes a sound")).expect("a short test")
}

#[test]
fn a_scene_in_time_lands_every_track_on_the_bar_that_was_asked_for() {
    let mut session = Session::new(song(RATE, 120, false), jam([0, 0]), Setup::default()).unwrap();
    // The last frame at which bar two is still open. It is heard 6,207 later.
    render_to(&mut session, BAR, 480);
    let launched = session.launch(&drop_scene(), Quantize::Bar).unwrap();
    assert_eq!(launched.frame, RenderFrame::new(BAR + LEAD));
    assert_eq!((launched.position, launched.held_by), (q(4, 1), None));
    render_to(&mut session, 2 * BAR, 480);
    for track in [KICK, BASS] {
        let first = session.played(track)[0];
        assert_eq!(first.0, Occurrence::new(BAR), "track {track}");
        assert!(matches!(first.1, NoteEvent::On { .. }));
    }
    assert_eq!(first_sound(&session.heard()), BAR + LEAD);
}

#[test]
fn a_scene_one_frame_too_late_waits_whole_and_says_who_held_it() {
    let mut session = Session::new(song(RATE, 120, false), jam([0, 0]), Setup::default()).unwrap();
    render_to(&mut session, BAR + 1, 481);
    let launched = session.launch(&drop_scene(), Quantize::Bar).unwrap();
    assert_eq!(launched.frame, RenderFrame::new(2 * BAR + LEAD));
    assert_eq!(launched.held_by, Some(BASS));
    let waiting = [KICK, BASS].map(|track| session.performance().queued(track).unwrap().at);
    assert_eq!(waiting, [q(8, 1); 2]);
    render_to(&mut session, 3 * BAR, 480);
    assert!(
        [KICK, BASS]
            .iter()
            .all(|&t| session.played(t)[0].0.get() == 2 * BAR)
    );
    assert_eq!(first_sound(&session.heard()), 2 * BAR + LEAD);
}

#[test]
fn notes_handed_over_early_close_the_bar_earlier() {
    let ahead = 1_000;
    let mut session = Session::new(
        song(RATE, 120, false),
        jam([0, 0]),
        Setup {
            ahead,
            ..Setup::default()
        },
    )
    .unwrap();
    render_to(&mut session, BAR - i64::from(ahead), 500);
    let mut late = Session::new(
        song(RATE, 120, false),
        jam([0, 0]),
        Setup {
            ahead,
            ..Setup::default()
        },
    )
    .unwrap();
    render_to(&mut late, BAR - i64::from(ahead) + 1, 500);
    let at = |session: &mut Session| {
        session
            .launch(&drop_scene(), Quantize::Bar)
            .unwrap()
            .position
    };
    assert_eq!(at(&mut session), q(4, 1));
    assert_eq!(at(&mut late), q(8, 1));
}

#[test]
fn a_scene_with_a_missing_clip_leaves_both_tracks_playing() {
    let mut session = Session::new(song(RATE, 120, true), jam([0, 0]), Setup::default()).unwrap();
    render_to(&mut session, 1_000, 500);
    let scene = Scene(vec![launch(2), launch(9)]);
    let refused = session.launch(&scene, Quantize::Bar).unwrap_err();
    assert_eq!(
        refused,
        LaunchError::Scene(model::SceneError::MissingClip { track: BASS })
    );
    assert_eq!(
        [KICK, BASS].map(|track| session.performance().queued(track)),
        [None; 2]
    );
}

/// A whole performance: a drop, a silent bass, and both back to the song.
fn perform(session: &mut Session, block: u32) {
    render_to(session, BAR + BAR / 2, block);
    session
        .launch(&drop_scene(), Quantize::Bar)
        .expect("a valid scene");
    render_to(session, 3 * BAR + 77, block);
    let stop = Scene(vec![Action::Leave, Action::Stop]);
    session
        .launch(&stop, Quantize::Beats(1))
        .expect("a valid scene");
    render_to(session, 4 * BAR + 12_345, block);
    let back = Scene(vec![Action::BackToArrangement; 2]);
    session.launch(&back, Quantize::Off).expect("a valid scene");
    render_to(session, 6 * BAR, block);
}

#[test]
fn a_captured_take_replays_to_the_very_same_samples() {
    let original = song(RATE, 120, true);
    let mut live = Session::new(original.clone(), jam([0, 0]), Setup::default()).unwrap();
    perform(&mut live, 480);
    assert_eq!(
        [KICK, BASS].map(|t| live.performance().playing(t)),
        [Source::Arrangement; 2]
    );
    let take = live.capture(q(24, 1)).unwrap();
    assert_ne!(take, original);
    assert_eq!(
        *live.song(),
        original,
        "the arrangement underneath is still there"
    );

    let mut replay = Session::new(take, jam([0, 0]), Setup::default()).unwrap();
    render_to(&mut replay, 6 * BAR, 1_024);
    for track in [KICK, BASS] {
        assert_eq!(live.played(track), replay.played(track), "track {track}");
    }
    assert_eq!(live.heard(), replay.heard());

    let mut untouched = Session::new(original, jam([0, 0]), Setup::default()).unwrap();
    render_to(&mut untouched, 6 * BAR, 480);
    assert_ne!(
        live.heard(),
        untouched.heard(),
        "the performance changed something"
    );
    let before = usize::try_from(2 * BAR + LEAD).unwrap();
    assert_eq!(
        live.heard()[..before],
        untouched.heard()[..before],
        "but not before the drop"
    );
}

#[test]
fn the_same_performance_sounds_the_same_whatever_the_block_size() {
    // Gestures are made on the same frames, so only the blocks differ.
    let heard = |block| {
        let mut session =
            Session::new(song(RATE, 120, true), jam([0, 0]), Setup::default()).unwrap();
        perform(&mut session, block);
        session.heard()
    };
    let steady = heard(480);
    assert!(
        [64, 333, 1_024]
            .into_iter()
            .all(|block| heard(block) == steady)
    );
}

#[test]
fn random_performances_replay_to_the_same_samples() {
    for seed in 1..=12_u64 {
        let mut dice = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut below = |sides: u64| {
            dice ^= dice << 13;
            dice ^= dice >> 7;
            dice ^= dice << 17;
            u32::try_from(dice % sides).expect("small")
        };
        // Every other song repeats a few beats, starting on any sixteenth.
        let looping = (seed % 2 == 0).then(|| {
            let start = q(below(12).into(), 4);
            Loop::new(start, start.plus(q(i64::from(8 + below(16)), 4)).unwrap()).unwrap()
        });
        let setup = Setup {
            ahead: below(3) * 200,
            from: Quarters::ZERO,
            looping,
            engine: Which::Live,
            warm_up: None,
        };
        let mut live = Session::new(song(8_000, 174, true), jam([0, 0]), setup).unwrap();
        let end = 60_000;
        while live.next().get() < end {
            let gesture = live.next().get() + i64::from(1 + below(6_000));
            render_to(&mut live, gesture.min(end), 512);
            let mut action = || match below(6) {
                0 => Action::Stop,
                1 => Action::BackToArrangement,
                2 => Action::Leave,
                _ => launch(below(4)),
            };
            let scene = Scene(vec![action(), action()]);
            let quantize = [Quantize::Off, Quantize::Beats(1), Quantize::Bar][below(3) as usize];
            live.launch(&scene, quantize).unwrap();
            if below(3) == 0 {
                let on = [0.0, 1.0][below(2) as usize];
                live.turn(OVERSAMPLING, on, quantize).unwrap();
            }
            if seed % 3 > 0 && below(3) == 0 {
                let start = q(below(30).into(), 4);
                let end = start.plus(q(i64::from(8 + below(16)), 4)).unwrap();
                let looping = Loop::new(start, end).filter(|_| below(3) > 0);
                live.change_loop(looping).unwrap();
            }
        }
        let until = live.song().tempo().quarters_at(ProjectFrame::new(end));
        // The replay runs on the other engine, so they have to agree as well.
        let setup = Setup {
            engine: Which::Reference,
            ..Setup::default()
        };
        let mut replay = Session::new(live.capture(until).unwrap(), jam([0, 0]), setup).unwrap();
        render_to(&mut replay, end, 700);
        assert!(live.heard() == replay.heard(), "seed {seed}");
        assert!(live.heard().iter().any(|&frame| is_loud(frame)));
    }
}

#[test]
fn a_scene_lands_on_the_bars_of_a_song_that_loops() {
    // Beats 4 to 10 repeat, so the bars played are 4, 8, then 10, 14, 16, 20.
    let looping = Loop::new(q(4, 1), q(10, 1));
    let landed = |beat: i64| {
        let setup = Setup {
            looping,
            ..Setup::default()
        };
        let mut session = Session::new(song(RATE, 120, true), jam([0, 0]), setup).unwrap();
        render_to(&mut session, beat * 24_000 + 1, 1_000);
        session
            .launch(&drop_scene(), Quantize::Bar)
            .unwrap()
            .position
    };
    let bars = [3, 7, 9, 10, 13, 15, 16].map(landed);
    assert_eq!(bars, [4, 8, 10, 14, 14, 16, 20].map(|beat| q(beat, 1)));
}

#[test]
fn a_looping_performance_gives_a_take_for_every_pass() {
    let setup = Setup {
        looping: Loop::new(q(0, 1), q(8, 1)),
        ..Setup::default()
    };
    let mut session = Session::new(song(RATE, 120, true), jam([0, 0]), setup).unwrap();
    render_to(&mut session, 2 * BAR + 5, 1_000);
    session.launch(&drop_scene(), Quantize::Bar).unwrap();
    render_to(&mut session, 6 * BAR, 1_000);
    let takes = session.takes(q(24, 1)).unwrap();
    assert_eq!(takes.len(), 3);
    assert_eq!(
        takes[0].song,
        *session.song(),
        "the first pass was left alone"
    );
    assert_eq!(
        takes[1].song.track(KICK)[1].at,
        q(4, 1),
        "launched on its second bar"
    );
    assert_eq!(
        takes[2].song.track(KICK)[0].clip,
        ClipId::new(2),
        "and there from the start"
    );
}

#[test]
fn a_scene_for_more_tracks_than_there_are_is_refused() {
    let mut session = Session::new(song(RATE, 120, true), jam([0, 0]), Setup::default()).unwrap();
    let refused = session
        .launch(&Scene(vec![launch(0); 3]), Quantize::Bar)
        .unwrap_err();
    assert_eq!(
        refused,
        LaunchError::Scene(model::SceneError::WrongTrackCount)
    );
    let missing = session.turn(1, 1.0, Quantize::Bar);
    assert_eq!(missing, Err(model::TurnError::NoSuchControl));
}

#[test]
fn a_session_knows_how_long_the_song_takes_to_be_heard() {
    let wait = |nudges| {
        let setup = Setup::default();
        i64::from(
            Session::new(bass_only(), jam(nudges), setup)
                .unwrap()
                .wait()
                .get(),
        )
    };
    assert_eq!([wait([0, 0]), wait([-480, 0])], [LEAD, LEAD + 480]);
}

#[test]
fn the_kick_can_still_make_the_bar_when_the_bass_cannot() {
    let mut session = Session::new(song(RATE, 120, false), jam([0, 0]), Setup::default()).unwrap();
    // The kick has only the master's 31 frames left.
    render_to(&mut session, BAR + 6_176, 480);
    let kick = Scene(vec![launch(2), Action::Leave]);
    let launched = session.launch(&kick, Quantize::Bar).unwrap();
    assert_eq!(launched.frame, RenderFrame::new(BAR + LEAD));
    assert_eq!(launched.held_by, None);
    render_to(&mut session, 2 * BAR, 480);
    assert_eq!(first_sound(&session.heard()), BAR + LEAD);
}
