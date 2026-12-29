//! A sound card which hears an input at one end of a buffer and plays the song at
//! the other. The two clocks agree to a nanosecond.

use std::{collections::BTreeMap, sync::Arc};

use headless::{
    Callback, Frame, Monitor, Player, Rig, Session, Setup, Stage, build, build_monitored,
};
use project::{Device, Project, Settings, Track};
use tape::{Ear, Inlet, Shape, ear};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

fn late(frames: u32) -> Device {
    Device::new(
        "lookahead",
        Settings::from_iter([("frames".to_owned(), frames.into())]),
    )
}

fn band() -> Project {
    let guitar = Track {
        devices: vec![Device::new("bass", Settings::new()), late(17)],
        ..Track::default()
    };
    let other = Track {
        devices: vec![late(6_192)],
        ..Track::default()
    };
    Project {
        tracks: vec![guitar, other].into(),
        ..Project::default()
    }
}

fn setup() -> Setup {
    Setup {
        ahead: 2_400,
        warm_up: Some(RATE * 10),
        ..Setup::default()
    }
}

struct Card {
    ear: Ear,
    _inlet: Inlet,
    input: Monitor,
    callback: Arc<Callback>,
    next: u64,
}

fn nanos(at: u64) -> u64 {
    at * 1_000_000_000 / u64::from(RATE)
}

impl Card {
    fn new() -> Self {
        let (ear, inlet) = ear(Shape {
            rate: RATE,
            channels: 1,
        });
        let callback = Arc::default();
        let input = Monitor::new(inlet.live(), 0, false, RATE, Arc::clone(&callback));
        Self {
            ear,
            _inlet: inlet,
            input,
            callback,
            next: 0,
        }
    }

    fn rig(&self, project: &Project) -> Rig {
        let inputs = BTreeMap::from([(project.tracks[0].id.get(), self.input.clone())]);
        build_monitored(project, RATE, None, (&|_, _| None, &|_| None), &inputs)
            .expect("a playable project")
            .rig
    }

    fn tell(&mut self, samples: &[f32]) {
        self.ear.hear(samples, nanos(self.next));
        self.next += u64::try_from(samples.len()).expect("small buffers");
        self.callback.tell(nanos(self.next), samples.len());
    }

    fn play(&mut self, player: &mut Player, stage: &mut Stage, count: usize) -> Vec<Frame> {
        let mut heard = vec![[0.0; 2]; count * BLOCK];
        for part in heard.as_chunks_mut::<BLOCK>().0 {
            player.keep_up().expect("the player stays ahead");
            self.tell(&[0.125; BLOCK]);
            stage.play(part);
        }
        assert_eq!(player.health(), engine::Health::default());
        heard
    }
}

#[test]
fn after_the_instrument_through_the_effect_without_waiting_for_the_other_track() {
    let mut card = Card::new();
    let project = band();
    let song = project.song(RATE).expect("a song");
    let (mut player, mut stage) = Player::live(song, card.rig(&project), setup()).expect("it fits");
    assert_eq!(player.wait().get(), 6192);
    assert_eq!(card.input.path(), (17, Some(("Lookahead".to_owned(), 17))));
    card.play(&mut player, &mut stage, 48);
    let mut pulse = [0.125; BLOCK];
    pulse[100] = -0.1875;
    player.keep_up().expect("the player stays ahead");
    card.tell(&pulse);
    let mut heard = [[0.0; 2]; BLOCK];
    stage.play(&mut heard);
    // 32 frames for the reader and another 17 for the track.
    let mut expected = [[0.125; 2]; BLOCK];
    expected[149] = [-0.1875; 2];
    assert_eq!(heard, expected);
}

#[test]
fn an_input_stays_awake_in_silence_and_a_stop_fades() {
    let mut card = Card::new();
    let project = band();
    let song = project.song(RATE).expect("a song");
    let (mut player, mut stage) =
        Player::at_rest(&song, card.rig(&project), setup()).expect("it fits");
    for block in 0..600 {
        if block == 200 {
            player
                .change(card.rig(&project))
                .expect("a new engine can take over");
        }
        player.keep_up().expect("the player stays ahead");
        card.tell(&[0.0; BLOCK]);
        let mut heard = [[1.0; 2]; BLOCK];
        stage.play(&mut heard);
        assert_eq!(heard, [[0.0; 2]; BLOCK]);
        if block > 0 {
            // No delay disappears or doubles at a handover, even with no signal.
            // 256 + 32 frames at 48 kHz. Each timestamp can be a ns off.
            let delay = card.input.delay().expect("the input has reached the track");
            assert!((delay - 6.0).abs() <= 0.000_002, "at {block}: {delay} ms");
            assert!(!card.input.tripped());
        }
    }
    assert!(!player.is_changing());
    assert!(player.changed_at().is_some());
    assert!(!stage.is_asleep());
    let heard = card.play(&mut player, &mut stage, 2);
    assert_eq!(heard.last(), Some(&[0.125; 2]));
    card.input.stop();
    let fade = card.play(&mut player, &mut stage, 2);
    assert_eq!(fade[0], [0.125; 2]);
    assert_eq!(fade.last(), Some(&[0.0; 2]));
    assert!(
        fade.windows(2)
            .all(|two| (two[0][0] - two[1][0]).abs() <= 0.003)
    );
}

#[test]
fn a_second_engine_can_share_the_input_without_asking_twice_or_playing_its_past() {
    let mut card = Card::new();
    let mut project = band();
    let song = project.song(RATE).expect("a song");
    let (mut player, mut stage) = Player::live(song, card.rig(&project), setup()).expect("it fits");
    card.play(&mut player, &mut stage, 80);
    project.tracks[1].devices.push(late(5248));
    player.change(card.rig(&project)).expect("the edit fits");
    let through = card.play(&mut player, &mut stage, 200);
    assert!(!player.is_changing());
    assert_eq!(player.refused(), None);
    for frame in through {
        assert_eq!(frame, [0.125; 2]);
    }
}

#[test]
fn a_new_input_never_guesses_what_was_played_before_it_was_opened() {
    let mut card = Card::new();
    let project = Project {
        tracks: vec![Track::default()].into(),
        ..Project::default()
    };
    let song = project.song(RATE).expect("a song");
    let rig = build(&project, RATE).expect("a project").rig;
    let (mut player, mut stage) = Player::live(song.clone(), rig, setup()).expect("it fits");
    card.play(&mut player, &mut stage, 200);
    player.change(card.rig(&project)).expect("the edit fits");
    player.keep_up().expect("it can warm up");
    assert_eq!(card.input.delay(), None);
    assert_eq!(
        card.play(&mut player, &mut stage, 30).last(),
        Some(&[0.125; 2])
    );
    let mut offline = Session::new(song, card.rig(&project), setup()).expect("it fits");
    offline
        .render(u32::try_from(BLOCK).expect("a small buffer"))
        .expect("it plays");
    assert_eq!(offline.heard(), vec![[0.0; 2]; BLOCK]);
}

#[test]
fn a_slow_send_and_the_master_count_as_part_of_the_delay() {
    let card = Card::new();
    let mut project = band();
    project.tracks[0].sends.push(project::Send {
        id: project::Id::new(),
        to: 1,
        volume: -6.0,
        before_volume: true,
    });
    project.master.devices.push(late(781));
    let _rig = card.rig(&project);
    // The effect on the track, then the return, then the master.
    assert_eq!(
        card.input.path(),
        (6990, Some(("Lookahead".to_owned(), 6192)))
    );
}

#[test]
fn a_longer_way_through_the_monitored_track_does_not_lose_the_input() {
    let mut card = Card::new();
    let mut project = band();
    let song = project.song(RATE).expect("a song");
    let (mut player, mut stage) = Player::live(song, card.rig(&project), setup()).expect("it fits");
    card.play(&mut player, &mut stage, 100);
    project.tracks[0].devices.push(late(8192));
    player.change(card.rig(&project)).expect("the edit fits");
    let through = card.play(&mut player, &mut stage, 400);
    assert!(!player.is_changing());
    assert_eq!(player.refused(), None);
    assert_eq!(card.input.path().0, 8209);
    assert_eq!(through.last(), Some(&[0.125; 2]));
    assert!(
        through
            .windows(2)
            .all(|two| (two[0][0] - two[1][0]).abs() <= 0.003)
    );
}

/// The input hears exactly the output, after a seed tone has had time to go
/// around the room. The probe has to last for both sound card and effect.
#[test]
fn a_slow_device_and_a_large_buffer_cannot_fool_the_feedback_check() {
    for (buffers, device) in [(1, 6144), (16, 0), (16, 6144)] {
        let mut card = Card::new();
        let project = Project {
            tracks: vec![Track {
                devices: vec![late(device)],
                ..Track::default()
            }]
            .into(),
            ..Project::default()
        };
        let song = project.song(RATE).expect("a song");
        let (mut player, mut stage) =
            Player::at_rest(&song, card.rig(&project), setup()).expect("it fits");
        let tone = std::array::from_fn::<_, BLOCK, _>(|i| if i % 64 < 32 { 0.5 } else { -0.5 });
        let mut room = vec![tone; buffers];
        for block in 0..150 {
            player.keep_up().expect("the player stays ahead");
            let air = &mut room[block % buffers];
            let input = if block < buffers + device as usize / BLOCK {
                &tone
            } else {
                &*air
            };
            card.ear.hear(input, nanos(card.next));
            card.callback
                .tell(nanos(card.next + (buffers * BLOCK) as u64), BLOCK);
            card.next += BLOCK as u64;
            let mut out = [[0.0; 2]; BLOCK];
            stage.play(&mut out);
            *air = out.map(|frame| frame[0]);
        }
        assert!(
            card.input.tripped(),
            "{buffers} buffers and {device} frames"
        );
        for block in room {
            assert_eq!(block, [0.0; BLOCK]);
        }
    }
}
