//! Working on the jam and playing it, with nobody listening.

mod addresses;
mod devices;
mod launching;
mod places;
mod touching;

use std::{cell::RefCell, rc::Rc};

use headless::Frame;
use model::Source;
use project::{Edit, Project, What};
use studio::{Command, Gesture, Mark, Rehearsal, Show, Sounds, Studio, Venue};

use common::{jam, q};

#[path = "../common/mod.rs"]
mod common;

fn studio() -> (Studio, Rehearsal) {
    studio_on(jam())
}

fn studio_on(song: Project) -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    (Studio::new(song, Box::new(room.clone())), room)
}

/// The loudest sample since the last time.
fn peak(room: &Rehearsal) -> f32 {
    room.heard()
        .iter()
        .flatten()
        .fold(0.0, |peak, side| peak.max(side.abs()))
}

/// Whether there is any sound in a frame.
fn is_loud(frame: Frame) -> bool {
    frame.iter().any(|&side| side != 0.0)
}

/// Let time pass, and see what became of it.
fn wait(studio: &mut Studio, room: &Rehearsal, frames: usize) {
    room.wait(frames);
    studio.look();
}

/// The same until new devices have taken over. They warm up beside the music, in
/// real time.
fn settle(studio: &mut Studio, room: &Rehearsal) {
    let is_changing = |studio: &Studio| studio.now().is_some_and(|now| now.changing);
    for waited in 0..2_000 {
        if waited > 30 && !is_changing(studio) {
            break;
        }
        wait(studio, room, 480);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(!is_changing(studio), "they never took over");
}

#[test]
fn it_plays_from_the_top_and_stops_without_a_click() {
    let (mut studio, room) = studio();
    assert!(!studio.is_playing());
    for _ in 0..2 {
        studio.act(Command::Play);
        wait(&mut studio, &room, 48_000);
        assert!(studio.is_playing());
        assert!(peak(&room) > 0.1);
        let now = studio.now().unwrap();
        // A second of sound, less the time it took to be heard.
        assert!(now.position > q(3, 2) && now.position < q(2, 1));
        let steepest = |heard: Vec<Frame>| {
            let steps = heard.windows(2);
            let steps = steps.map(|pair| (pair[1][0] - pair[0][0]).abs());
            steps.fold(0.0, f32::max)
        };
        wait(&mut studio, &room, 48_000);
        let usual = steepest(room.heard());
        studio.act(Command::Stop);
        assert!(!studio.is_playing());
        // What was played is heard to its end, and it rings out.
        wait(&mut studio, &room, 96_000);
        assert!(steepest(room.heard()) <= usual, "it doesn't click");
        wait(&mut studio, &room, 192_000);
        drop(room.heard());
        wait(&mut studio, &room, 9_600);
        assert!(room.heard().iter().all(|&frame| !is_loud(frame)));
        assert!(room.is_on(), "the next key is heard as well");
    }
    assert_eq!(studio.problem(), None);
}

#[test]
fn a_scene_is_queued_and_then_it_plays() {
    let (mut studio, room) = studio();
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    assert_eq!(studio.mark(0, 0), Mark::Ready);
    assert_eq!(studio.mark(1, 1), Mark::Ready);
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    wait(&mut studio, &room, 480);
    for track in 0..2 {
        let queued = Mark::Queued {
            at: q(4, 1),
            held: false,
        };
        assert_eq!(studio.mark(track, 0), queued);
    }
    wait(&mut studio, &room, 96_000);
    let now = studio.now().unwrap();
    assert!(matches!(now.tracks[0].source, Source::Launcher(_)));
    assert_eq!(studio.mark(1, 0), Mark::Playing);
    let progress = studio.progress(1).unwrap();
    let expected = now.position.minus(q(4, 1)).unwrap().ratio();
    #[expect(clippy::cast_precision_loss, reason = "a rough comparison")]
    let expected = expected.0 as f32 / expected.1 as f32 / 4.0;
    assert!((progress - expected).abs() < 1e-3, "{progress} {expected}");

    studio.act(Command::Perform(Gesture::LaunchScene(1)));
    wait(&mut studio, &room, 480);
    let stopping = Mark::Stopping {
        at: q(8, 1),
        held: false,
    };
    assert_eq!(studio.mark(1, 0), stopping, "the clip is on its way out");
    assert_eq!(studio.mark(1, 1), stopping, "because of this slot");
    assert_eq!(studio.mark(0, 0), Mark::Playing);
    assert_eq!(studio.mark(0, 1), Mark::Empty);
}

#[test]
fn a_launch_that_comes_too_late_says_what_held_it() {
    let (mut studio, room) = studio();
    studio.act(Command::Play);
    // 100 ms before bar 2 is heard. The drums could still make it.
    while studio.now().is_none_or(|now| now.position < q(19, 5)) {
        wait(&mut studio, &room, 480);
    }
    let lands = studio.now().unwrap().lands.clone();
    assert_eq!(lands[0], Some(q(8, 1)), "known before it is launched");
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    wait(&mut studio, &room, 480);
    let queued = Mark::Queued {
        at: q(8, 1),
        held: true,
    };
    assert_eq!([studio.mark(0, 0), studio.mark(1, 0)], [queued; 2]);
    assert_eq!(studio.point(q(8, 1), true), "3 · Lookahead 128 ms");
    assert_eq!(studio.held().as_deref(), Some("3 · Lookahead 128 ms"));
    wait(&mut studio, &room, 144_000);
    assert_eq!(studio.held(), None, "it is playing now");
    assert_eq!(studio.point(q(8, 1), false), "3");
}

#[test]
fn only_the_row_that_was_launched_plays() {
    let mut twice = jam();
    twice.scenes.push(twice.scenes[0].clone());
    let room = Rehearsal::default();
    let mut studio = Studio::new(twice, Box::new(room.clone()));
    studio.act(Command::Perform(Gesture::LaunchScene(2)));
    wait(&mut studio, &room, 48_000);
    assert_eq!(studio.mark(0, 2), Mark::Playing);
    assert_eq!(studio.mark(0, 0), Mark::Ready);
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    wait(&mut studio, &room, 480);
    assert!(matches!(studio.mark(0, 0), Mark::Queued { .. }));
    assert_eq!(studio.mark(0, 2), Mark::Playing);
    studio.act(Command::Perform(Gesture::StopTrack(0)));
    wait(&mut studio, &room, 480);
    assert_eq!(studio.mark(0, 0), Mark::Ready, "the stop replaced it");
    assert!(matches!(studio.mark(0, 2), Mark::Stopping { .. }));
}

#[test]
fn launching_while_stopped_starts_with_that_scene() {
    let (mut studio, room) = studio();
    studio.act(Command::Perform(Gesture::LaunchSlot { track: 1, row: 0 }));
    assert!(studio.is_playing());
    wait(&mut studio, &room, 9_600);
    let now = studio.now().unwrap();
    assert!(matches!(now.tracks[1].source, Source::Launcher(_)));
    assert_eq!(now.tracks[1].since, Some(q(0, 1)));
    assert_eq!(now.tracks[0].source, Source::Arrangement);
    // An empty slot is not a button.
    studio.act(Command::Perform(Gesture::LaunchSlot { track: 0, row: 1 }));
    wait(&mut studio, &room, 480);
    assert_eq!(studio.now().unwrap().tracks[0].next, None);
}

#[test]
fn tracks_are_stopped_and_handed_back() {
    let (mut studio, room) = studio();
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    wait(&mut studio, &room, 48_000);
    let next = |studio: &Studio| -> Vec<_> {
        let tracks = &studio.now().unwrap().tracks;
        tracks
            .iter()
            .map(|on| on.next.map(|next| next.to))
            .collect()
    };
    studio.act(Command::Perform(Gesture::StopTrack(1)));
    wait(&mut studio, &room, 480);
    assert_eq!(next(&studio), [None, Some(Source::Stopped)]);
    studio.act(Command::Perform(Gesture::StopAll));
    wait(&mut studio, &room, 480);
    assert_eq!(next(&studio), [Some(Source::Stopped); 2]);
    studio.act(Command::Perform(Gesture::BackToArrangement(Some(0))));
    wait(&mut studio, &room, 480);
    assert_eq!(
        next(&studio),
        [Some(Source::Arrangement), Some(Source::Stopped)]
    );
    studio.act(Command::Perform(Gesture::BackToArrangement(None)));
    wait(&mut studio, &room, 480);
    assert_eq!(next(&studio), [Some(Source::Arrangement); 2]);
}

#[test]
fn what_was_played_is_captured_as_one_step() {
    let (mut studio, room) = studio();
    let written = |studio: &Studio| studio.project().tracks[1].placements.clone();
    let before = written(&studio);
    assert!(!studio.can_capture());
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    assert!(!studio.can_capture(), "nothing has been played by hand");
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    wait(&mut studio, &room, 144_000);
    assert!(studio.can_capture());
    studio.act(Command::Capture);
    wait(&mut studio, &room, 480);
    let taken = written(&studio);
    assert_eq!((taken[1].clip, taken[1].at), (3, q(4, 1)));
    assert_eq!(studio.undo_name(), Some("Capture"));
    assert!(studio.is_unsaved());
    studio.act(Command::Undo);
    assert_eq!(written(&studio), before);
    assert!(!studio.is_unsaved());
    studio.act(Command::Redo);
    assert_eq!(written(&studio), taken);
    wait(&mut studio, &room, 4_800);
    assert!(studio.is_playing());
    assert_eq!(studio.problem(), None);
}

#[test]
fn what_was_played_can_still_be_captured_after_stopping() {
    let (mut studio, room) = studio();
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    wait(&mut studio, &room, 96_000);
    studio.act(Command::Stop);
    wait(&mut studio, &room, 9_600);
    assert!(studio.can_capture());
    studio.act(Command::Capture);
    let bass = &studio.project().tracks[1].placements;
    assert_eq!((bass[0].clip, bass[0].at), (3, q(0, 1)));
    assert!(!studio.can_capture(), "it is in the Arrangement now");
}

#[test]
fn turning_a_control_is_part_of_the_performance() {
    let (mut studio, room) = studio();
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    let turn = Command::Perform(Gesture::Turn {
        control: 0,
        value: 1.0,
    });
    studio.act(turn);
    wait(&mut studio, &room, 96_000);
    studio.act(Command::Capture);
    wait(&mut studio, &room, 480);
    let steps = &studio.project().controls[0].steps;
    assert_eq!(steps[0].value, 1.0);
}

#[test]
fn nudging_a_track_is_heard_without_stopping() {
    let (mut studio, room) = studio();
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    let nudge = |microseconds| Command::Nudge {
        track: 1,
        microseconds,
    };
    // The others come before the first has taken over, and only the last counts.
    studio.act(nudge(-5_000));
    wait(&mut studio, &room, 480);
    studio.act(nudge(-7_000));
    studio.act(nudge(-10_000));
    for _ in 0..200 {
        // The warm-up runs beside the music, in real time.
        wait(&mut studio, &room, 480);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(studio.project().tracks[1].nudge_microseconds, -10_000);
    assert!(!studio.now().unwrap().changing);
    assert_eq!(studio.now().unwrap().changes, 2);
    assert_eq!(studio.problem(), None);
}

#[test]
fn what_needs_a_stop_says_so_and_changes_nothing() {
    let (mut studio, room) = studio();
    let faster = Command::Tempo(q(130, 1));
    studio.act(faster.clone());
    studio.act(Command::Play);
    wait(&mut studio, &room, 4_800);
    studio.act(Command::Undo);
    assert_eq!(studio.project().speed, q(130, 1));
    assert_eq!(
        studio.problem(),
        Some("The tempo can only change while the song is stopped")
    );
    studio.act(Command::Dismiss);
    assert_eq!(studio.problem(), None);
    studio.act(Command::Stop);
    studio.act(Command::Undo);
    assert_eq!(studio.project().speed, q(120, 1));
}

/// `WebAssembly` has no files to try this on.
#[cfg(not(target_family = "wasm"))]
#[test]
fn songs_are_saved_and_opened() {
    let folder = std::env::temp_dir().join(format!("studio-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("jam.song");
    let (mut studio, _room) = studio();
    assert!(studio.path().is_none());
    studio.act(Command::Tempo(q(130, 1)));
    // Unsaved work is never thrown away by opening something else.
    studio.act(Command::Open(path.clone()));
    assert_eq!(studio.problem(), Some("Save or undo your changes first"));
    studio.act(Command::SaveAs(path.clone()));
    assert_eq!(studio.problem(), None);
    assert!(!studio.is_unsaved());
    assert_eq!(studio.path(), Some(path.as_path()));
    assert_eq!(
        Some(studio.name().as_str()),
        path.file_stem().unwrap().to_str()
    );
    studio.act(Command::Tempo(q(140, 1)));
    studio.act(Command::Save);
    assert_eq!(project::open(&path).unwrap().project.speed, q(140, 1));

    let other = folder.join("other.song");
    std::fs::write(&other, "a shopping list").unwrap();
    studio.act(Command::Open(other.clone()));
    assert_eq!(studio.problem(), Some("other.song: this is not a song"));
    assert_eq!(studio.path(), Some(path.as_path()), "the song stays open");
    studio.act(Command::Tempo(q(150, 1)));
    studio.act(Command::SaveAs(other.clone()));
    assert!(studio.is_unsaved(), "{:?}", studio.problem());
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "a shopping list");
    studio.act(Command::Undo);
    studio.act(Command::Open(path));
    assert_eq!(studio.undo_name(), None, "a new song starts afresh");
    std::fs::remove_dir_all(&folder).unwrap();
}

/// Nobody is locked out of their song because a part of it is broken.
#[cfg(not(target_family = "wasm"))]
#[test]
fn a_damaged_song_opens_and_what_is_wrong_is_said() {
    let folder = std::env::temp_dir().join(format!("damage-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let path = folder.join("jam.song");
    let mut song: serde_json::Value = serde_json::from_str(&jam().to_text()).unwrap();
    song["loop"]["length"] = "0".into();
    song["tracks"][0]["placements"][0]["clip"] = "00000000000000aa".into();
    for clip in 0..4 {
        song["clips"][clip]["notes"][0]["length"] = "-1".into();
    }
    std::fs::write(&path, song.to_string()).unwrap();
    let (mut studio, room) = studio();
    studio.act(Command::Open(path.clone()));
    let problem = studio.problem().unwrap().to_owned();
    assert_eq!(
        problem,
        "Damaged and left out or set back: a clip on Drums that isn't there, a note in Two step, \
         a note in Long and 3 more"
    );
    assert_eq!(studio.name(), "jam");
    studio.act(Command::Dismiss);
    studio.act(Command::Play);
    wait(&mut studio, &room, 9_600);
    assert!(studio.is_playing());
    assert_eq!(studio.problem(), None);
    studio.act(Command::Stop);
    // Saving mends the file, and keeps the damaged one beside it.
    studio.act(Command::Save);
    assert_eq!(studio.problem(), None);
    assert_eq!(project::open(&path).unwrap().mended, [""; 0]);
    let before = std::fs::read_to_string(folder.join("jam.song.bak")).unwrap();
    assert_eq!(before, song.to_string());
    std::fs::remove_dir_all(&folder).unwrap();
}

#[test]
fn a_song_that_cannot_play_says_why() {
    let mut broken = jam();
    broken.tracks[1].devices.swap(0, 1);
    let mut studio = Studio::new(broken, Box::new(Rehearsal::default()));
    studio.act(Command::Play);
    assert!(!studio.is_playing());
    assert_eq!(studio.problem(), Some("Bass: an instrument comes first"));
}

/// A scene that asks for a row or a track that isn't there does nothing.
#[test]
fn commands_about_nothing_do_nothing() {
    let (mut studio, room) = studio();
    let before = studio.project().clone();
    for command in [
        Command::Perform(Gesture::LaunchScene(9)),
        Command::Perform(Gesture::LaunchSlot { track: 9, row: 0 }),
        Command::Perform(Gesture::LaunchSlot { track: 0, row: 9 }),
        Command::Perform(Gesture::StopTrack(9)),
        Command::Perform(Gesture::BackToArrangement(Some(9))),
        Command::Nudge {
            track: 9,
            microseconds: 1,
        },
        Command::Perform(Gesture::Turn {
            control: 9,
            value: 1.0,
        }),
        Command::Undo,
        Command::Redo,
        Command::Capture,
        Command::Stop,
    ] {
        studio.act(command);
        wait(&mut studio, &room, 480);
    }
    assert_eq!(studio.project(), &before);
    assert!(!studio.is_playing());
    assert_eq!(studio.mark(9, 9), Mark::Empty);
}

/// A sound card that was unplugged: nobody asks for sound any more.
#[derive(Clone, Default)]
struct Unplugged(Rc<RefCell<Option<Show>>>);

impl Venue for Unplugged {
    fn sample_rate(&self) -> u32 {
        Rehearsal::SAMPLE_RATE
    }

    fn begin(&mut self, show: Show, _: Sounds) {
        *self.0.borrow_mut() = Some(show);
    }
}

#[test]
fn a_song_can_be_stopped_when_nobody_asks_for_sound() {
    let venue = Unplugged::default();
    let mut studio = Studio::new(jam(), Box::new(venue.clone()));
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    let mut show = venue.0.take().unwrap();
    for _ in 0..100 {
        assert!(show.step(), "it plays for as long as it is asked to");
    }
    studio.act(Command::Stop);
    let steps = (0..1_000).take_while(|_| show.step()).count();
    assert!((1..=60).contains(&steps), "it gave up after {steps}");
    studio.look();
    assert!(studio.can_capture(), "nothing that was played is lost");
}

#[test]
fn a_sound_card_that_fails_stops_the_song_and_says_why() {
    let venue = Unplugged::default();
    let mut studio = Studio::new(jam(), Box::new(venue.clone()));
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    let mut show = venue.0.take().unwrap();
    assert!(show.step());
    show.fail("the sound output is gone".into());
    studio.look();
    assert!(!studio.is_playing());
    assert_eq!(studio.problem(), Some("the sound output is gone"));
    assert!(studio.can_capture());
    // It can be tried again at once.
    studio.act(Command::Play);
    assert!(studio.is_playing());
    assert_eq!(studio.problem(), None);
}

#[test]
fn the_mix_is_heard_while_it_is_turned_and_is_one_step_to_undo() {
    let (mut studio, room) = studio();
    let whole = studio.project().master.id;
    let volume = |volume: f64| Edit::set(whole, What::VOLUME, volume);
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    let loud = studio.take_levels();
    assert!(loud.len() == 3 && loud[2][0] > 0.1, "{loud:?}");
    assert!(peak(&room) > 0.1);
    for quieter in [-20.0, -40.0, -60.0] {
        studio.act(Command::Try(volume(quieter)));
        wait(&mut studio, &room, 4_800);
    }
    drop(room.heard());
    drop(studio.take_levels());
    wait(&mut studio, &room, 48_000);
    // Looking again loses nothing.
    studio.look();
    let levels = studio.take_levels();
    assert_eq!(peak(&room), 0.0);
    assert!(levels[0][0] > 0.1, "the tracks go on");
    assert_eq!(levels[2], [0.0; 2], "and nothing comes out");
    assert_eq!(studio.take_levels(), [[0.0; 2]; 3], "they were taken");
    assert_eq!(studio.undo_name(), None, "it was only tried");
    studio.act(Command::Edit(volume(-60.0)));
    assert_eq!(studio.undo_name(), Some("Volume"));
    // The devices change, and the mix stays as it is.
    let nudge = Command::Nudge {
        track: 1,
        microseconds: -5_000,
    };
    studio.act(nudge);
    for _ in 0..200 {
        wait(&mut studio, &room, 480);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(studio.now().unwrap().changes, 1);
    assert_eq!(peak(&room), 0.0);
    studio.act(Command::Undo);
    studio.act(Command::Undo);
    wait(&mut studio, &room, 48_000);
    assert!(peak(&room) > 0.1);
    assert_eq!(studio.problem(), None);
}
