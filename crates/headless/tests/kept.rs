//! Devices that an edit has nothing to do with play straight on, with the settings that
//! the program uses.

use headless::{Frame, Player, Rig, Session, Setup, Stage, Which, build};
use model::NoteEvent;
use project::{Chain, Clip, Device, Edit, Note, Placement, Project, Settings, Track, What};
use timing::Quarters;

const RATE: u32 = 48_000;

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn device(kind: &str, settings: &[(&str, &str)]) -> Device {
    let settings: Settings = settings
        .iter()
        .map(|&(name, value)| {
            let number = value.parse::<u32>().map(Into::into);
            (name.to_owned(), number.unwrap_or_else(|_| value.into()))
        })
        .collect();
    Device::new(kind, settings)
}

fn track(name: &str, clip: u32, devices: Vec<Device>) -> Track {
    Track {
        name: name.into(),
        placements: vec![Placement {
            clip,
            at: q(0, 1),
            length: q(1_024, 1),
            offset: q(0, 1),
            ..Placement::default()
        }],
        devices,
        ..Track::default()
    }
}

/// A track with everything that remembers: an oscillator that never starts over, and an
/// echo.
fn band() -> Project {
    let clip = |notes: &[(i64, i64, u8)]| Clip {
        length: q(4, 1),
        notes: notes
            .iter()
            .map(|&(at, length, key)| Note {
                at: q(at, 4),
                length: q(length, 4),
                key,
                ..Note::default()
            })
            .collect(),
        ..Clip::default()
    };
    let main = vec![
        device("bass", &[]),
        device("drive", &[]),
        device("gate", &[]),
        device("echo", &[("beats", "3/4")]),
    ];
    Project {
        speed: q(174, 1),
        clips: vec![
            clip(&[(0, 5, 29), (6, 9, 34)]),
            clip(&[(0, 1, 36), (10, 3, 41)]),
        ]
        .into(),
        tracks: vec![
            track("Main", 0, main),
            track("Other", 1, vec![device("bass", &[])]),
        ]
        .into(),
        ..Project::default()
    }
}

/// As the program has it, down to how long new devices are warmed up.
fn live() -> Setup {
    Setup {
        ahead: 2_400,
        from: Quarters::ZERO,
        looping: None,
        warm_up: Some(RATE * 10),
        engine: Which::Live,
    }
}

fn rig(project: &Project) -> Rig {
    build(project, RATE).expect("it can be played").rig
}

struct Stand {
    player: Player,
    stage: Stage,
    heard: Vec<Frame>,
    wait: usize,
}

impl Stand {
    fn new(project: &Project) -> Self {
        let song = project.song(RATE).expect("it plays");
        let (player, stage) = Player::live(song, rig(project), live()).expect("it fits");
        let wait = player.wait().get() as usize;
        Self {
            player,
            stage,
            heard: vec![],
            wait,
        }
    }

    /// Nobody gets to do more for new devices than once in a buffer of 10 ms.
    fn play(&mut self, blocks: usize) {
        for _ in 0..blocks {
            self.player.keep_up().expect("nothing goes wrong");
            let mut block = [[0.0; 2]; 480];
            self.stage.play(&mut block);
            self.heard.extend(block);
        }
        assert_eq!(self.player.health(), engine::Health::default());
        assert_eq!(self.player.refused(), None);
    }

    fn change(&mut self, project: &Project) {
        self.player.mix(&project.mixed());
        let song = project.song(RATE).expect("it plays");
        self.player.edit(song).expect("it can be followed");
        self.player.change(rig(project)).expect("nothing else is");
    }

    /// Wait until the new devices have taken over.
    fn settle(&mut self) {
        let mut blocks = 0;
        while self.player.is_changing() {
            self.play(1);
            blocks += 1;
            assert!(blocks < 3_000, "they never took over");
        }
    }

    /// What was heard, from the first frame of the song on.
    fn song(&self) -> &[Frame] {
        &self.heard[self.wait..]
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

/// The first frame that differs.
fn differs(one: &[Frame], other: &[Frame]) -> Option<usize> {
    one.iter()
        .zip(other)
        .position(|(one, other)| one.map(f32::to_bits) != other.map(f32::to_bits))
}

/// Only the first track can be heard, and it is as it would be alone.
fn alone(project: &Project) -> Project {
    let mut alone = project.clone();
    while alone.tracks.len() > 1 {
        alone.apply(&Edit::RemoveTrack(1));
    }
    alone
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % sides as u64).expect("less than the sides")
    }
}

/// Every device of a track is still the same after long enough that nothing new could
/// have caught up with it.
#[test]
fn a_track_never_notices_that_another_goes() {
    let mut band = band();
    band.tracks[1].mix.muted = true;
    let mut stand = Stand::new(&band);
    stand.play(3_000);
    stand.change(&alone(&band));
    stand.settle();
    stand.play(300);
    let expected = offline(&alone(&band), stand.song().len());
    assert_eq!(differs(stand.song(), &expected), None);
    assert!(expected.iter().flatten().any(|sample| sample.abs() > 0.1));
}

/// Tracks, devices and latencies come and go around it, on tracks beside it and on the
/// mix. Not one sample is different at any time.
#[test]
fn a_track_never_notices_anything_that_is_done_around_it() {
    for seed in 1..=6 {
        let mut dice = Dice(seed);
        let mut band = band();
        band.tracks[1].mix.muted = true;
        let expected = alone(&band);
        let mut stand = Stand::new(&band);
        stand.play(1_100);
        let mut done = vec![];
        for _ in 0..14 {
            let tracks = band.tracks.len();
            let other = 1 + dice.below(tracks);
            let edit = match dice.below(6) {
                0 | 1 => Edit::AddTrack,
                2 if other < tracks => Edit::RemoveTrack(other),
                3 if other < tracks && !band.tracks[other].devices.is_empty() => Edit::Chain {
                    track: other,
                    change: Chain::Remove(band.tracks[other].devices.len() - 1),
                },
                _ => {
                    let frames = [0, 7, 300, 4_096, 9_000][dice.below(5)].to_string();
                    let late = device("lookahead", &[("frames", &frames)]);
                    Edit::Chain {
                        track: other,
                        change: Chain::Add {
                            at: 9,
                            device: late,
                            control: None,
                        },
                    }
                }
            };
            band.apply(&edit);
            for track in 1..band.tracks.len() {
                let part = band.tracks[track].id;
                band.apply(&Edit::set(part, What::VOLUME, -60.0));
            }
            done.push(edit);
            stand.change(&band);
            stand.settle();
            stand.play(dice.below(30));
        }
        let expected = offline(&expected, stand.song().len());
        let first = differs(stand.song(), &expected);
        assert_eq!(first, None, "seed {seed}: {done:?}");
    }
}

/// What a device still has to say is not lost because something in front of it goes.
#[test]
fn an_echo_rings_out_when_what_it_heard_goes() {
    let mut band = band();
    band.tracks[0].devices.truncate(2);
    band.master.devices = vec![device("echo", &[("beats", "3/2")])];
    let mut stand = Stand::new(&band);
    stand.play(1_200);
    let mut silent = band.clone();
    silent.apply(&Edit::RemoveTrack(1));
    silent.apply(&Edit::RemoveTrack(0));
    stand.change(&silent);
    stand.settle();
    let from = stand.heard.len();
    stand.play(100);
    let loud = |heard: &[Frame]| heard.iter().flatten().any(|sample| sample.abs() > 0.01);
    assert!(loud(&stand.heard[from..]), "it had more to say");
    stand.play(3_000);
    let end = stand.heard.len() - 4_800;
    assert!(!loud(&stand.heard[end..]), "and then it is over");
}

/// A key that is down stays down, and one that comes in the middle is heard once.
#[test]
fn keys_are_held_through_a_change() {
    let mut band = band();
    for track in band.tracks.iter_mut() {
        track.placements.clear();
    }
    let press = |stand: &mut Stand, event| stand.player.press(0, event, None).expect("it is there");
    let play = |changes: bool| {
        let mut stand = Stand::new(&band);
        stand.play(1_100);
        press(&mut stand, NoteEvent::on(33));
        stand.play(10);
        if changes {
            stand.change(&alone(&band));
        }
        stand.play(1);
        press(&mut stand, NoteEvent::on(40));
        stand.play(9);
        press(&mut stand, NoteEvent::off(33));
        stand.play(40);
        assert!(!stand.player.is_changing());
        press(&mut stand, NoteEvent::off(40));
        stand.play(60);
        stand.heard
    };
    let (with, without) = (play(true), play(false));
    assert_eq!(differs(&with, &without), None);
    assert!(with.iter().flatten().any(|sample| sample.abs() > 0.1));
}

/// A ducker is the same one, whatever it listens to. It goes on without a click.
#[test]
fn a_ducker_goes_on_when_what_it_listens_to_goes() {
    let mut band = band();
    band.tracks
        .push(track("Kick", 1, vec![device("kick", &[])]));
    band.tracks[2].mix.muted = true;
    band.tracks[0].devices = vec![device("bass", &[]), device("ducker", &[("by", "2")])];
    band.tracks[1].mix.muted = true;
    let mut stand = Stand::new(&band);
    stand.play(1_400);
    // The track that it listens to has another number then.
    let mut moved = band.clone();
    moved.apply(&Edit::RemoveTrack(1));
    stand.change(&moved);
    stand.settle();
    stand.play(200);
    let expected = offline(&band, stand.song().len());
    assert_eq!(differs(stand.song(), &expected), None);
    let mut free = moved.clone();
    free.apply(&Edit::RemoveTrack(1));
    let from = stand.song().len();
    stand.change(&free);
    stand.settle();
    stand.play(200);
    let steps = stand.song()[from..].windows(2);
    let step = steps
        .map(|two| (two[1][0] - two[0][0]).abs())
        .fold(0.0, f32::max);
    let usual = expected.windows(2);
    let usual = usual
        .map(|two| (two[1][0] - two[0][0]).abs())
        .fold(0.0, f32::max);
    assert!(
        step <= usual * 1.01,
        "{step} is a click, and {usual} is not"
    );
}

/// The next rig still needs its settings at the start of its replay.
/// Taking out a held bass before that handover must not queue a later
/// event ahead of them. Its neighbour must not miss a single frame.
#[test]
fn remove_a_held_track_before_the_new_devices_have_ever_run() {
    let mut song = band();
    song.tracks[1].placements.clear();
    let mut left = song.clone();
    left.apply(&Edit::RemoveTrack(1));
    for keys in [1, 128] {
        let mut stand = Stand::new(&song);
        stand.play(40);
        for key in 0..keys {
            stand.player.press(1, NoteEvent::on(key), None).unwrap();
        }
        stand.play(16);
        let mut changing = song.clone();
        changing.tracks[1]
            .devices
            .push(device("echo", &[("beats", "1/2")]));
        stand.change(&changing);
        assert!(stand.player.is_changing());
        stand.player.edit(left.song(RATE).unwrap()).unwrap();
        stand.settle();
        assert!(stand.player.changed_at().is_some());
        stand.play(40);
        let all = stand.song();
        let rest = offline(&left, all.len());
        let after = all.len() - 32 * 480;
        assert!(differs(&all[..after], &rest[..after]).is_some());
        assert!(rest[after..].iter().flatten().any(|v| *v != 0.0));
        assert_eq!(differs(&all[after..], &rest[after..]), None);
    }
}
