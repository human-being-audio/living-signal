//! Tracks that come and go while a song plays, heard. What is expected is always a
//! song that was written like that from the start.

#![expect(
    clippy::manual_assert_eq,
    reason = "a failure would print a hundred thousand samples"
)]

use headless::{FADE, Frame, Player, Rig, Session, Setup, Stage, build};
use model::{Action, ClipId, NoteEvent, Scene};
use project::{Clip, Device, Edit, Note, Placement, Project, Settings, Track};
use timing::Quarters;

const RATE: u32 = 48_000;

/// Whatever is turned down is silent after so many frames, and a few more that it
/// waits for the slowest track.
const DOWN: usize = 240 + 100;

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn device(kind: &str) -> Device {
    Device::new(kind, Settings::new())
}

fn clip(notes: &[(i64, i64, u8)]) -> Clip {
    let note = |&(at, length, key)| Note {
        at: q(at, 4),
        length: q(length, 4),
        key,
        ..Note::default()
    };
    Clip {
        length: q(4, 1),
        notes: notes.iter().map(note).collect(),
        ..Clip::default()
    }
}

fn track(name: &str, clip: u32, devices: &[&str]) -> Track {
    Track {
        name: name.into(),
        placements: vec![Placement {
            clip,
            at: q(0, 1),
            length: q(256, 1),
            offset: q(0, 1),
            ..Placement::default()
        }],
        devices: devices.iter().map(|kind| device(kind)).collect(),
        ..Track::default()
    }
}

/// Two basses and a kick, all of the time.
fn band() -> Project {
    Project {
        speed: q(174, 1),
        clips: vec![
            clip(&[(0, 16, 29)]),
            clip(&[(0, 6, 36), (6, 9, 40)]),
            clip(&[(0, 1, 36), (4, 1, 36), (10, 1, 36)]),
            clip(&[(2, 12, 33)]),
        ]
        .into(),
        tracks: vec![
            track("Low", 0, &["bass"]),
            track("High", 1, &["bass", "drive"]),
            track("Kick", 2, &["kick"]),
        ]
        .into(),
        ..Project::default()
    }
}

fn without(project: &Project, track: usize) -> Project {
    let mut project = project.clone();
    project.apply(&Edit::RemoveTrack(track));
    project
}

fn rig(project: &Project) -> Rig {
    build(project, RATE).expect("it can be played").rig
}

const LIVE: Setup = Setup {
    ahead: 2_400,
    from: Quarters::ZERO,
    looping: None,
    warm_up: None,
    engine: headless::Which::Live,
};

/// A song that is played, and all that was heard of it.
struct Stand {
    player: Player,
    stage: Stage,
    /// Counted from the first beat of the song.
    heard: Vec<Frame>,
    /// How much is still to come before that.
    wait: usize,
}

impl Stand {
    fn new(project: &Project) -> Self {
        let song = project.song(RATE).expect("it plays");
        let (player, stage) = Player::live(song, rig(project), LIVE).expect("it fits");
        let wait = player.wait().get() as usize;
        Self {
            player,
            stage,
            heard: vec![],
            wait,
        }
    }

    fn play(&mut self, blocks: usize) {
        for _ in 0..blocks {
            for _ in 0..if self.player.is_changing() { 50 } else { 1 } {
                self.player.keep_up().expect("nothing goes wrong");
            }
            let mut block = [[0.0; 2]; 480];
            self.stage.play(&mut block);
            let early = self.wait.min(block.len());
            self.wait -= early;
            self.heard.extend(&block[early..]);
        }
        assert_eq!(self.player.health(), engine::Health::default());
        assert!(self.player.refused().is_none());
    }

    /// Play on with another version of the song. Returns the first frame that it can
    /// be heard on.
    fn change(&mut self, project: &Project) -> usize {
        self.player.mix(&project.mixed());
        let song = project.song(RATE).expect("it plays");
        self.player.edit(song).expect("it can be followed");
        self.player.change(rig(project)).expect("nothing else is");
        self.heard.len()
    }

    /// Wait until the new devices have taken over. Returns when that was.
    fn settle(&mut self) -> usize {
        while self.player.is_changing() {
            self.play(1);
        }
        let landed = self.player.changed_at().expect("just now").get();
        usize::try_from(landed).expect("after the start")
    }
}

fn offline(project: &Project, frames: usize) -> Vec<Frame> {
    let song = project.song(RATE).expect("it plays");
    let mut session = Session::new(song, rig(project), Setup::default()).expect("it fits");
    let wait = session.wait().get() as usize;
    for _ in 0..(frames + wait).div_ceil(1_000) {
        session.render(1_000).expect("nothing goes wrong");
    }
    session.heard()[wait..wait + frames].to_vec()
}

/// It falls silent before anything else can happen, and nothing is heard of the rest
/// but the rest.
#[test]
fn a_track_that_is_deleted_is_gone_at_once_and_nobody_else_notices() {
    let band = band();
    for gone in 0..3 {
        let left = without(&band, gone);
        let mut stand = Stand::new(&band);
        stand.play(100);
        let from = stand.change(&left) + DOWN;
        stand.play(200);
        assert!(!stand.player.is_changing());
        let frames = stand.heard.len();
        let (before, after) = (offline(&band, frames), offline(&left, frames));
        assert!(stand.heard[..from - DOWN] == before[..from - DOWN]);
        assert!(before[from..] != after[from..], "it could be heard");
        assert!(stand.heard[from..] == after[from..], "track {gone}");
    }
}

#[test]
fn a_track_that_is_added_comes_in_where_the_song_is() {
    let whole = band();
    for new in 0..3 {
        let less = without(&whole, new);
        let mut stand = Stand::new(&less);
        stand.play(100);
        stand.change(&whole);
        let landed = stand.settle();
        stand.play(100);
        let frames = stand.heard.len();
        let (before, after) = (offline(&less, frames), offline(&whole, frames));
        assert!(stand.heard[..landed] == before[..landed]);
        let from = landed + FADE as usize;
        assert!(stand.heard[from..] == after[from..], "track {new}");
    }
}

/// Undo gives back what was there: also what was launched on it, and in time.
#[test]
fn a_track_that_comes_back_goes_on_with_what_it_played() {
    let band = band();
    let left = without(&band, 0);
    let launched = |stand: &mut Stand| {
        let launch = Action::Launch(ClipId::new(3));
        let scene = Scene(vec![launch, Action::Leave, Action::Leave]);
        let quantize = headless::Quantize::Bar;
        stand.player.launch(&scene, quantize).unwrap();
    };
    // The old devices are still there, or new ones have come without it.
    for blocks in [0, 3, 200] {
        let (mut stand, mut still) = (Stand::new(&band), Stand::new(&band));
        for stand in [&mut stand, &mut still] {
            stand.play(20);
            launched(stand);
            stand.play(200);
        }
        stand.change(&left);
        stand.play(blocks);
        while stand.player.is_changing() {
            stand.play(1);
        }
        stand.change(&band);
        let from = stand.settle() + FADE as usize;
        stand.play(100);
        still.play((stand.heard.len() - still.heard.len()) / 480);
        assert!(
            stand.heard[from..] == still.heard[from..],
            "{blocks} blocks"
        );
    }
}

/// The song goes on when no track is left to say where it is.
#[test]
fn all_tracks_can_go_and_come_back() {
    let band = band();
    let mut none = band.clone();
    for _ in 0..3 {
        none.apply(&Edit::RemoveTrack(0));
    }
    assert!(none.tracks.is_empty());
    // The old devices are still there, or new ones have come without any track.
    for blocks in [3, 200] {
        let mut stand = Stand::new(&band);
        stand.play(100);
        let from = stand.change(&none) + DOWN;
        stand.play(blocks);
        let mut silence = stand.heard[from..].iter().flatten();
        assert!(silence.all(|sample| sample.abs() <= 0.0));
        assert_eq!(stand.player.is_changing(), blocks == 3);
        // They are asked for before they can be made.
        stand.player.mix(&band.mixed());
        stand.player.edit(band.song(RATE).unwrap()).unwrap();
        stand.play(2);
        stand.settle();
        stand.player.change(rig(&band)).unwrap();
        let from = stand.settle() + FADE as usize;
        stand.play(100);
        let expected = offline(&band, stand.heard.len());
        assert!(stand.heard[from..] == expected[from..], "{blocks} blocks");
    }
}

/// Tracks go into a new one while they play, and it sounds the same.
#[test]
fn tracks_are_grouped_while_they_play() {
    let band = band();
    let mut grouped = band.clone();
    grouped.apply(&Edit::Group(vec![0, 2]));
    assert_eq!(grouped.tracks.len(), 4);
    let mut stand = Stand::new(&band);
    stand.play(50);
    stand.change(&grouped);
    stand.play(200);
    assert!(!stand.player.is_changing());
    // They are added up in another order, which can round the last bit another way.
    let expected = offline(&band, stand.heard.len());
    let mut both = stand.heard.iter().flatten().zip(expected.iter().flatten());
    assert!(both.all(|(heard, expected)| (heard - expected).abs() < 1e-6));
}

/// A new track has no devices yet for a moment. A key that is held by then is heard as
/// soon as it has.
#[test]
fn a_key_on_a_new_track_waits_for_its_devices() {
    let mut whole = band();
    let mut new = track("New", 0, &["bass"]);
    new.placements.clear();
    whole.tracks.push(new);
    let less = without(&whole, 3);
    let mut stand = Stand::new(&less);
    stand.play(50);
    stand.change(&whole);
    stand.player.press(3, NoteEvent::on(45), None).unwrap();
    let landed = stand.settle();
    stand.play(50);
    let expected = offline(&less, stand.heard.len());
    assert!(stand.heard[..landed] == expected[..landed]);
    let after = landed + FADE as usize;
    assert!(stand.heard[after..after + 4_800] != expected[after..after + 4_800]);
    stand.player.press(3, NoteEvent::off(45), None).unwrap();
    stand.play(200);
    let end = stand.heard.len() - 4_800;
    let expected = offline(&less, stand.heard.len());
    assert!(stand.heard[end..] == expected[end..], "it was let go");
    // Nobody can play one that isn't there.
    assert!(stand.player.press(4, NoteEvent::on(45), None).is_err());
}

/// A meter belongs to its track, wherever that has gone.
#[test]
fn every_track_keeps_its_own_meter() {
    let band = band();
    let mut stand = Stand::new(&band);
    stand.play(100);
    let is_loud = |levels: &[Frame]| -> Vec<bool> { levels.iter().map(|on| on[0] > 0.0).collect() };
    drop(stand.player.levels());
    stand.play(100);
    assert_eq!(is_loud(&stand.player.levels()), [true; 4]);
    // The first one is muted, and then the others move up.
    let mut quiet = band.clone();
    quiet.tracks[1].mix.muted = true;
    stand.player.mix(&quiet.mixed());
    stand.play(10);
    drop(stand.player.levels());
    stand.play(50);
    assert_eq!(is_loud(&stand.player.levels()), [true, false, true, true]);
    stand.change(&without(&quiet, 0));
    stand.play(1);
    drop(stand.player.levels());
    stand.play(30);
    assert_eq!(is_loud(&stand.player.levels()), [false, true, true]);
}
