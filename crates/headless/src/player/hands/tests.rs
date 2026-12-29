//! A key is played by everything that is heard and that will be, or by nothing.

use engine::{Controls, Payload, Schedule, ScheduleError};
use project::{Device, Project, Settings, Track};
use timing::{NodeId, RenderFrame};

use super::*;
use crate::{Rig, Setup, Stage, build, part::Part};

const RATE: u32 = 48_000;

/// How many frames the sound card asks for.
const BUFFER: usize = 480;

fn device(kind: &str) -> Device {
    Device::new(kind, Settings::new())
}

/// Two tracks that say nothing by themselves.
fn band() -> Project {
    let track = |kind| Track {
        devices: vec![device(kind)],
        ..Track::default()
    };
    Project {
        tracks: vec![track("kick"), track("bass")].into(),
        ..Project::default()
    }
}

fn rig(project: &Project) -> Rig {
    build(project, RATE).expect("it can be played").rig
}

struct Stand {
    band: Project,
    player: Player,
    stage: Stage,
    heard: Vec<Frame>,
}

impl Stand {
    /// With the settings that the program uses, and something played already.
    fn new() -> Self {
        let band = band();
        let song = band.song(RATE).expect("it plays");
        let setup = Setup {
            ahead: 2_400,
            warm_up: Some(RATE * 10),
            ..Setup::default()
        };
        let (player, stage) = Player::live(song, rig(&band), setup).expect("it fits");
        let mut stand = Self {
            band,
            player,
            stage,
            heard: vec![],
        };
        stand.play(20);
        stand
    }

    fn play(&mut self, buffers: usize) {
        for _ in 0..buffers {
            self.player.keep_up().expect("nothing goes wrong");
            self.sound(BUFFER);
        }
    }

    fn sound(&mut self, frames: usize) {
        let mut block = vec![[0.0; 2]; frames];
        self.stage.play(&mut block);
        self.heard.extend(block);
    }

    /// Get other devices as far as they come before they are heard. The bass is the same
    /// one in both, or another.
    fn change(&mut self, is_kept: bool) {
        self.band.tracks[0].devices.push(device("drive"));
        if !is_kept {
            self.band.tracks[1].devices = vec![device("bass")];
        }
        self.player
            .change(rig(&self.band))
            .expect("nothing else is");
        for _ in 0..10_000 {
            self.player.keep_up().expect("nothing goes wrong");
            let coming = self.player.coming.as_ref().expect("nothing was played");
            if coming.sound.is_none() {
                return;
            }
            // Those that are kept have to be listened to for a while.
            self.sound(1);
        }
        panic!("it never got there");
    }

    fn coming(&mut self) -> &mut Part<Controls> {
        &mut self.player.coming.as_mut().expect("not over yet").part
    }

    fn press(&mut self, event: NoteEvent) -> Result<(), SessionError> {
        self.player.press(1, event, None)
    }

    /// The keys in the take, with how many beats each was down.
    fn taken(&self) -> Vec<(u8, Quarters)> {
        let until = Quarters::whole(64);
        let take = self.player.take(until).expect("it fits");
        let clips = take.track(1).iter().map(|placement| placement.clip);
        let notes = clips.flat_map(|clip| take.clip(clip).expect("it is there").notes());
        notes.map(|note| (note.key, note.length)).collect()
    }
}

/// Leave no room for anything else. It does nothing itself, and there is one of it on
/// every frame.
fn fill(part: &mut Part<Controls>) {
    let next = part.engine.next().get();
    for index in 0..=1 << 16 {
        let at = RenderFrame::new(next + index);
        if part.engine.play_now(NodeId::new(0), at, Payload::off(1)) == Err(ScheduleError::Full) {
            return;
        }
    }
    panic!("there is always more room");
}

fn is_loud(sound: &[Frame]) -> bool {
    sound.iter().flatten().any(|side| side.abs() > 0.001)
}

const FULL: Result<(), SessionError> = Err(SessionError::Schedule(ScheduleError::Full));

#[test]
fn a_key_that_only_one_of_two_has_room_for_is_not_pressed_at_all() {
    for (is_kept, is_next_full) in [(false, false), (false, true), (true, false), (true, true)] {
        let case = format!("kept: {is_kept}, the next one full: {is_next_full}");
        let mut stand = Stand::new();
        stand.change(is_kept);
        if is_next_full {
            fill(stand.coming());
        } else {
            fill(&mut stand.player.now);
        }
        let before = [
            stand.player.now.performance.clone(),
            stand.coming().performance.clone(),
        ];
        assert_eq!(stand.press(NoteEvent::on(45)), FULL, "{case}");
        assert_eq!(stand.player.now.performance, before[0], "{case}");
        assert_eq!(stand.coming().performance, before[1], "{case}");
        stand.play(300);
        assert!(!stand.player.is_changing());
        assert!(!is_loud(&stand.heard), "it is heard, {case}");
        assert_eq!(stand.taken(), [], "{case}");
    }
}

/// A key that goes down where only its own place is left would come up too late.
#[test]
fn a_key_needs_room_to_come_up_again() {
    let mut stand = Stand::new();
    fill(&mut stand.player.now);
    // Every frame makes room for one more.
    stand.sound(1);
    let before = stand.player.performance().clone();
    assert_eq!(stand.press(NoteEvent::on(45)), FULL);
    assert_eq!(stand.player.performance(), &before);
    stand.sound(1);
    assert_eq!(stand.press(NoteEvent::on(45)), Ok(()));
    assert_eq!(stand.press(NoteEvent::off(45)), Ok(()));
    assert_eq!(stand.player.now.owed, []);
}

#[test]
fn a_key_always_comes_up_in_both() {
    for is_kept in [false, true] {
        let mut stand = Stand::new();
        assert_eq!(stand.press(NoteEvent::on(45)), Ok(()));
        stand.play(10);
        stand.change(is_kept);
        fill(stand.coming());
        fill(&mut stand.player.now);
        assert_eq!(stand.press(NoteEvent::off(45)), Ok(()));
        let length = stand.taken()[0].1;
        stand.play(300);
        assert!(!stand.player.is_changing());
        assert_eq!(stand.player.now.owed, []);
        let (sung, rest) = stand.heard.split_at(stand.heard.len() - 4_800);
        assert!(is_loud(sung) && !is_loud(rest), "kept: {is_kept}");
        assert_eq!(stand.taken(), [(45, length)]);
        assert!(length < Quarters::whole(1), "it is short in the take");
    }
}

/// What could not be said about the first comes before anything about the second.
#[test]
fn a_key_that_is_struck_again_is_not_ended_by_the_note_before() {
    let mut stand = Stand::new();
    assert_eq!(stand.press(NoteEvent::on(45)), Ok(()));
    stand.play(10);
    fill(&mut stand.player.now);
    assert_eq!(stand.press(NoteEvent::off(45)), Ok(()));
    stand.sound(BUFFER);
    assert_eq!(stand.press(NoteEvent::on(45)), Ok(()));
    stand.play(50);
    let end = stand.heard.len() - 4_800;
    assert!(is_loud(&stand.heard[end..]), "it is still down");
    assert_eq!(stand.press(NoteEvent::off(45)), Ok(()));
    stand.play(100);
    let end = stand.heard.len() - 4_800;
    assert!(!is_loud(&stand.heard[end..]), "and then it isn't");
    assert_eq!(stand.taken().len(), 2);
}

/// Every key goes down a little after it was pressed, so that all of them are equally
/// late. It may not come up before that.
#[test]
fn a_tap_that_there_is_no_room_to_end_does_not_hang() {
    let mut stand = Stand::new();
    let sound = i64::try_from(stand.heard.len()).expect("it is short");
    let tap = |stand: &mut Stand, event, margin| {
        let moment = Some(Moment { sound, margin });
        stand.player.press(1, event, moment)
    };
    assert_eq!(tap(&mut stand, NoteEvent::on(45), 1_000), Ok(()));
    fill(&mut stand.player.now);
    assert_eq!(tap(&mut stand, NoteEvent::off(45), 1_100), Ok(()));
    assert_eq!(stand.player.now.owed.len(), 1);
    stand.sound(BUFFER);
    stand.play(200);
    let end = stand.heard.len() - 4_800;
    assert!(is_loud(&stand.heard[..end]), "it is heard");
    assert!(!is_loud(&stand.heard[end..]), "it hangs");
    assert_eq!(stand.taken().len(), 1);
}

/// A release can be waiting to go in with the song when the shared queue fills.
#[test]
fn a_release_waiting_for_handover_is_retried_too() {
    let mut stand = Stand::new();
    stand.press(NoteEvent::on(45)).unwrap();
    stand.play(10);
    // Four callbacks since the last handover leave 480 frames already sent.
    // At one buffer plus 2 ms the release is for the next handover.
    for _ in 0..3 {
        stand.sound(BUFFER);
    }
    let sound = i64::try_from(stand.heard.len()).unwrap();
    let moment = Moment { sound, margin: 576 };
    stand
        .player
        .press(1, NoteEvent::off(45), Some(moment))
        .unwrap();
    fill(&mut stand.player.now);
    stand.player.keep_up().unwrap();
    assert_eq!(stand.player.now.owed.len(), 1);
    stand.sound(BUFFER);
    stand.play(200);
    assert_eq!(stand.player.now.owed, []);
    let end = stand.heard.len() - 4_800;
    assert!(is_loud(&stand.heard[..end]));
    assert!(!is_loud(&stand.heard[end..]));
}
