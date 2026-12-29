//! Devices that work somewhere else, while the ones around them change.

#![expect(
    clippy::manual_assert_eq,
    reason = "a failure would print a million samples"
)]

mod addresses;
mod density;
mod editor;
mod jumps;
mod lanes;
mod lift;
mod order;
mod ports;
mod racks;
mod slow;

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};

use engine::{Piece, RenderError, Told, What};
use headless::{
    FADE, Find, Frame, Outside, Player, Remote, Rig, Session, SessionError, Setup, Stage,
    build_with,
};
use model::NoteEvent;
use project::{Address, Clip, Control, Device, Id, Note, Placement, Project, Track};
use serde_json::{Value, json};
use timing::{Latency, NodeId, Quarters};

const RATE: u32 = 48_000;

/// Lets everything through some frames later, and hums a little for every key
/// that is down. It panics if a frame is ever skipped or given twice.
#[derive(Debug)]
struct Fake {
    latency: u32,
    now: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    held: VecDeque<Frame>,
    next: u64,
    starts: usize,
    keys: u128,
    level: Option<f32>,
    /// What it was told, and on which of its frames.
    told: Vec<(u64, What)>,
    ready: HashMap<u32, Vec<Frame>>,
    tickets: u32,
    edits: HashMap<u32, Vec<engine::Gesture>>,
    is_dead: bool,
    waits: Vec<Duration>,
}

const HUM: f32 = 1.0 / 64.0;

impl Remote for Fake {
    fn gestures(&self, ticket: u32, reply: &mut engine::Feedback) {
        let mut now = self.now.lock().expect("nobody panics");
        if let Some(turns) = now.edits.remove(&ticket) {
            for event in turns {
                reply.push(event);
            }
        }
    }

    fn latency(&self) -> Latency {
        Latency::new(self.latency)
    }

    fn ask(&self, piece: &Piece, heard: &[Frame], told: &[Told]) -> Option<u32> {
        let mut now = self.now.lock().expect("nobody panics");
        if piece.starts_over {
            now.held = vec![[0.0; 2]; self.latency as usize].into();
            (now.next, now.keys) = (0, 0);
            now.starts += 1;
        }
        assert_eq!(piece.steady, now.next, "every frame once");
        let mut told = told.iter().peekable();
        let mut said = vec![];
        for (at, &[left, right]) in (0..).zip(heard) {
            while let Some(told) = told.next_if(|told| told.at == at) {
                match told.what {
                    What::NoteOn { key, .. } => {
                        assert_eq!(now.keys >> key & 1, 0, "{key} was down already");
                        now.keys |= 1 << key;
                    }
                    What::NoteOff { key, .. } => {
                        assert_eq!(now.keys >> key & 1, 1, "{key} was not down");
                        now.keys &= !(1 << key);
                    }
                    What::Set { .. } => {}
                }
                let next = now.next;
                now.told.push((next, told.what));
            }
            let hum = f32::from(u8::try_from(now.keys.count_ones()).expect("128 keys"))
                * now.level.unwrap_or(HUM);
            now.held.push_back([left + hum, right + hum]);
            said.extend(now.held.pop_front());
            now.next += 1;
        }
        assert_eq!(told.next(), None, "it is all in time order, and inside");
        now.tickets += 1;
        let ticket = now.tickets;
        now.ready.insert(ticket, said);
        Some(ticket)
    }

    fn answer(&self, ticket: u32, out: &mut [Frame], patience: Duration) -> bool {
        let mut now = self.now.lock().expect("nobody panics");
        now.waits.push(patience);
        let said = now.ready.remove(&ticket).expect("it was asked for");
        if now.is_dead {
            return false;
        }
        out.copy_from_slice(&said);
        true
    }
}

/// The plugins that are running, by a number that their devices have.
#[derive(Default)]
struct Rack(HashMap<u64, (Arc<Fake>, Arc<Outside>)>);

impl Rack {
    fn new(plugins: &[(u64, u32)]) -> Self {
        let plugin = |&(number, latency)| {
            let fake = Arc::new(Fake {
                latency,
                now: Mutex::default(),
            });
            let outside = Arc::new(Outside::new(Arc::clone(&fake) as _, 1 << 18));
            (number, (fake, outside))
        };
        Self(plugins.iter().map(plugin).collect())
    }

    fn rig(&self, project: &Project) -> Rig {
        let find = |track: usize, device: usize| {
            let device = &project.tracks[track].devices[device];
            // This stand-in has a stable test slot across saves.
            // A real worker number must never survive Open.
            let number = device
                .plugged()
                .or_else(|| device.settings.get("test slot").and_then(Value::as_u64))?;
            Some(Arc::clone(&self.0.get(&number)?.1))
        };
        let find: &Find<'_> = &find;
        build_with(project, RATE, find)
            .expect("it can be played")
            .rig
    }

    fn told(&self, number: u64) -> Vec<(u64, What)> {
        self.state(number).told.clone()
    }

    /// Where one of its settings was put, and on which of its frames.
    fn turned(&self, number: u64, wanted: u32) -> Vec<(u64, f64)> {
        let told = self.told(number).into_iter();
        let turned = told.filter_map(|(at, what)| match what {
            What::Set { setting, value } if setting == wanted => Some((at, value)),
            _ => None,
        });
        turned.collect()
    }

    fn state(&self, number: u64) -> std::sync::MutexGuard<'_, State> {
        self.0[&number].0.now.lock().expect("nobody panics")
    }
}

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn device(kind: &str, settings: &Value) -> Device {
    Device::new(kind, settings.as_object().cloned().unwrap_or_default())
}

fn late(frames: u32) -> Device {
    device("lookahead", &json!({ "frames": frames }))
}

fn effect(number: u64) -> Device {
    device("plugin", &json!({ "test slot": number }))
}

fn synth(number: u64) -> Device {
    device("plugin", &json!({"test slot": number, "instrument": true}))
}

/// The same tracks in every version of the song.
static TRACKS: LazyLock<[Id; 2]> = LazyLock::new(|| [Id::new(), Id::new()]);

/// Two tracks. The second has long notes, so that some always sound.
fn project(first: Vec<Device>, second: Vec<Device>) -> Project {
    let clip = |length, notes: &[(i64, i64, u8)]| Clip {
        length: q(length, 1),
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
    let track = |clip: u32, devices| Track {
        id: TRACKS[clip as usize],
        placements: vec![Placement {
            clip,
            at: q(0, 1),
            length: q(64, 1),
            offset: q(0, 1),
            ..Placement::default()
        }],
        devices,
        ..Track::default()
    };
    Project {
        speed: q(174, 1),
        clips: vec![
            clip(4, &[(0, 1, 36), (3, 2, 40), (10, 1, 36)]),
            clip(8, &[(0, 6, 29), (6, 8, 32), (16, 14, 27)]),
        ]
        .into(),
        tracks: vec![track(0, first), track(1, second)].into(),
        ..Project::default()
    }
}

const LIVE: Setup = Setup {
    ahead: 2_400,
    from: Quarters::ZERO,
    looping: None,
    warm_up: None,
    engine: headless::Which::Live,
};

const END: usize = 200_000;

/// What a project sounds like when it is played offline, with plugins of its
/// own. It starts with what is heard first.
fn offline(project: &Project, plugins: &[(u64, u32)], end: usize) -> Vec<Frame> {
    let (rack, setup) = (Rack::new(plugins), Setup::default());
    let song = project.song(RATE).expect("a valid song");
    let mut session = Session::new(song, rack.rig(project), setup).expect("it fits");
    let wait = session.wait().get() as usize;
    for _ in 0..(end + wait).div_ceil(1_000) {
        session.render(1_000).expect("nothing goes wrong");
    }
    session.heard()[wait..end + wait].to_vec()
}

fn live(project: &Project, rack: &Rack) -> (Player, Stage) {
    let song = project.song(RATE).expect("a valid song");
    Player::live(song, rack.rig(project), LIVE).expect("it fits")
}

/// Play on, changing the devices when their time comes, a callback at a time.
/// Returns what was heard and when each change was.
fn play(
    (player, stage): (&mut Player, &mut Stage),
    changes: Vec<(usize, Rig)>,
    mut callbacks: impl FnMut() -> usize,
    end: usize,
) -> (Vec<Frame>, Vec<usize>) {
    let (mut heard, mut at) = (vec![], vec![]);
    let mut changes = changes.into_iter().peekable();
    let wait = player.wait().get() as usize;
    while heard.len() < end + wait {
        if changes.peek().is_some_and(|&(at, _)| heard.len() >= at) && !player.is_changing() {
            let (_, rig) = changes.next().expect("it is there");
            player.change(rig).expect("it fits");
        }
        let was_changing = player.is_changing();
        // Each call only takes so long, and some computers are slow.
        for _ in 0..if was_changing { 50 } else { 1 } {
            player.keep_up().expect("nothing goes wrong");
        }
        if was_changing && !player.is_changing() {
            let landed = player.changed_at().expect("just now").get();
            at.push(usize::try_from(landed).expect("after the start"));
        }
        let mut block = vec![[0.0; 2]; callbacks()];
        stage.play(&mut block);
        heard.extend(block);
    }
    assert_eq!(player.health(), engine::Health::default());
    assert!(changes.next().is_none(), "there was no time for it");
    (heard.split_off(wait), at)
}

/// The first frame that isn't the same to the last bit.
fn differs(heard: &[Frame], expected: &[Frame]) -> Option<usize> {
    let bits = |frame: &Frame| frame.map(f32::to_bits);
    let mut pairs = heard.iter().zip(expected);
    pairs.position(|(heard, expected)| bits(heard) != bits(expected))
}

/// Sizes of callbacks that a sound card might ask for, all mixed up.
fn sizes(seed: u32) -> impl FnMut() -> usize {
    let mut dice = seed;
    move || {
        dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let sizes = [64, 480, 37, 512, 1_024, 256, 1, 2_100];
        sizes[(dice >> 16) as usize % sizes.len()]
    }
}

/// Devices that only delay can't be heard at all, because everything else waits
/// for them. So any gap, and any frame out of place, would show.
#[test]
fn a_plugin_plays_on_while_latency_comes_and_goes_around_it() {
    for callback in [480, 64, 512, 1_024] {
        latency_comes_and_goes(|| callback);
    }
}

#[test]
fn a_plugin_plays_on_like_that_however_much_the_sound_card_asks_for() {
    for seed in 4..8 {
        latency_comes_and_goes(sizes(seed));
    }
}

fn latency_comes_and_goes(callbacks: impl FnMut() -> usize) {
    let plugins = [(1, 100), (2, 0), (3, 64)];
    let first = |after: Vec<Device>| [vec![synth(1)], after].concat();
    let second = |before: Vec<Device>, after: Vec<Device>| {
        let bass = vec![device("bass", &json!({}))];
        [bass, before, vec![effect(2), effect(3)], after].concat()
    };
    let plain = project(first(vec![]), second(vec![], vec![]));
    let steps = [
        // Every plugin has to get ahead, and then back.
        project(first(vec![]), second(vec![], vec![late(3_000)])),
        project(first(vec![]), second(vec![], vec![])),
        project(first(vec![late(5_000)]), second(vec![], vec![])),
        // It goes in front of the plugins now, which stay behind.
        project(first(vec![late(5_000)]), second(vec![late(4_000)], vec![])),
        project(first(vec![late(5_000)]), second(vec![], vec![late(4_000)])),
        // One track gets ahead, and the other falls back, by a lot or a little.
        project(first(vec![late(100)]), second(vec![], vec![])),
        project(first(vec![late(100)]), second(vec![late(1_500)], vec![])),
        project(first(vec![late(100)]), second(vec![], vec![])),
        project(first(vec![]), second(vec![late(1)], vec![])),
        project(first(vec![late(3)]), second(vec![late(2_000)], vec![])),
        project(first(vec![late(5)]), second(vec![], vec![])),
        plain.clone(),
    ];
    let expected = offline(&plain, &plugins, END);
    assert!(expected.iter().filter(|frame| frame[0] != 0.0).count() > END / 2);
    let rack = Rack::new(&plugins);
    let (mut player, mut stage) = live(&plain, &rack);
    let changes = (1..).zip(&steps);
    let changes = changes.map(|(n, project)| (n * 13_000, rack.rig(project)));
    let live = (&mut player, &mut stage);
    let (heard, landed) = play(live, changes.collect(), callbacks, END);
    assert_eq!(landed.len(), steps.len());
    let wrong = differs(&heard, &expected);
    let after = wrong.map(|at| landed.iter().filter(|&&change| change <= at).count());
    assert_eq!(wrong.zip(after), None, "changes {landed:?}");
    for number in 1..=3 {
        assert_eq!(rack.state(number).starts, 1, "it never noticed");
    }
}

/// A new plugin has caught up before anyone hears it, whatever it remembers.
#[test]
fn plugins_come_and_go_while_the_song_plays() {
    let bass = |plugins: &[u64]| {
        let plugins = plugins.iter().map(|&number| effect(number));
        let bass = device("bass", &json!({}));
        project(vec![], [bass].into_iter().chain(plugins).collect())
    };
    let plugins = [(1, 40), (2, 700), (3, 0)];
    let steps: [&[u64]; 5] = [&[1], &[2, 1], &[2, 1, 3], &[1, 2], &[]];
    let expected = offline(&bass(&[]), &[], END);
    for seed in 0..4 {
        let rack = Rack::new(&plugins);
        let (mut player, mut stage) = live(&bass(&[]), &rack);
        let changes = (1..).zip(steps);
        let changes = changes.map(|(n, numbers)| (n * 25_000, rack.rig(&bass(numbers))));
        let live = (&mut player, &mut stage);
        let (heard, landed) = play(live, changes.collect(), sizes(seed), END);
        assert_eq!(landed.len(), steps.len());
        let wrong = differs(&heard, &expected);
        assert_eq!(wrong, None, "seed {seed}, changes {landed:?}");
    }
}

/// What a plugin hears changes too, if something is put in front of it. It only
/// slides there, because nobody can play the old sound to it as well.
#[test]
fn devices_that_can_be_heard_change_in_front_of_a_plugin_and_behind_it() {
    let plugins = [(1, 100)];
    let bass = |before: &[&str], after: &[&str]| {
        let own = |kinds: &[&str]| -> Vec<_> {
            let beats = json!({ "beats": "3/4" });
            kinds.iter().map(|kind| device(kind, &beats)).collect()
        };
        let chain = [own(&["bass"]), own(before), vec![effect(1)], own(after)];
        project(vec![device("kick", &json!({}))], chain.concat())
    };
    let steps = [
        bass(&[], &[]),
        bass(&[], &["echo"]),
        // An echo behind the plugin would go on with what that said before.
        bass(&[], &[]),
        bass(&["drive"], &[]),
        bass(&["drive", "echo"], &["drive"]),
        bass(&[], &["drive"]),
    ];
    let rack = Rack::new(&plugins);
    let (mut player, mut stage) = live(&steps[0], &rack);
    let changes = (1..).zip(&steps[1..]);
    let changes = changes.map(|(n, project)| (n * 32_000, rack.rig(project)));
    let live = (&mut player, &mut stage);
    let (heard, landed) = play(live, changes.collect(), || 480, END);
    // If the old engine is as far with the plugin as the new one, it keeps it
    // until it has faded out. What the plugin hears slides from there, and is
    // heard after the plugin itself, another drive and the master.
    let settled = 2 * FADE as usize + 100 + 32 + 31;
    let from = [0].into_iter().chain(landed.iter().map(|at| at + settled));
    // If it isn't, the new one takes it a callback before.
    let to = landed.iter().map(|at| at - 480).chain([END]);
    let offline = steps.iter().map(|project| offline(project, &plugins, END));
    let offline: Vec<_> = offline.collect();
    for (n, ((expected, from), to)) in offline.iter().zip(from).zip(to).enumerate() {
        assert!(from < to);
        assert!(heard[from..to] == expected[from..to], "step {n}");
    }
    // On the way it never jumps further than the sound before or after does.
    for (both, at) in offline.windows(2).zip(landed) {
        let steepest = |sound: &[Frame]| {
            let sound = sound[at - 480..at + settled].windows(2);
            let steps = sound.map(|pair| (pair[1][0] - pair[0][0]).abs());
            steps.fold(0.0, f32::max)
        };
        let (most, heard) = (steepest(&both[0]).max(steepest(&both[1])), steepest(&heard));
        assert!(heard < most + 0.02, "{heard} instead of {most}, at {at}");
    }
}

/// Two engines have the instrument for a while, and only one of them may play
/// each key on it.
#[test]
fn keys_played_by_hand_reach_a_plugin_once_while_devices_change() {
    let project = |frames| project(vec![synth(1), late(frames)], vec![]);
    for (from, to) in [(0, 3_000), (3_000, 0), (3_000, 3_000)] {
        for callback in [64, 480] {
            let rack = Rack::new(&[(1, 10)]);
            let (mut player, mut stage) = live(&project(from), &rack);
            let (mut presses, mut down) = (0, vec![]);
            for n in 0..40_000 / callback {
                // Keys go down and up all the time, a few frames apart or many.
                let (key, turn) = (60 + u8::try_from(n % 3).unwrap(), n % 6);
                let event = if turn < 3 {
                    presses += 1;
                    down.push(key);
                    NoteEvent::on(key)
                } else {
                    down.retain(|&held| held != key);
                    NoteEvent::off(key)
                };
                player.press(0, event, None).unwrap();
                if n == 12_000 / callback {
                    player.change(rack.rig(&project(to))).unwrap();
                }
                player.keep_up().unwrap();
                stage.play(&mut vec![[0.0; 2]; callback]);
            }
            for key in down {
                player.press(0, NoteEvent::off(key), None).unwrap();
            }
            for _ in 0..100 {
                player.keep_up().unwrap();
                stage.play(&mut [[0.0; 2]; 480]);
            }
            assert!(player.changed_at().is_some() && !player.is_changing());
            let told = rack.told(1);
            let of = |down: bool| {
                let is = |what: &What| match *what {
                    What::NoteOn { key, .. } => down && key >= 60,
                    What::NoteOff { key, .. } => !down && key >= 60,
                    What::Set { .. } => false,
                };
                told.iter().filter(|(_, what)| is(what)).count()
            };
            assert_eq!([of(true), of(false)], [presses; 2], "{from} to {to}");
        }
    }
}

/// The engine before is still on the audio thread when the next one is made.
#[test]
fn a_song_that_starts_again_starts_its_plugins_over() {
    let project = project(vec![synth(1)], vec![device("bass", &json!({})), effect(2)]);
    let plugins = [(1, 30), (2, 200)];
    let (rack, expected) = (Rack::new(&plugins), offline(&project, &plugins, 30_000));
    let (mut player, mut stage) = live(&project, &rack);
    let (heard, _) = play((&mut player, &mut stage), vec![], || 480, 20_000);
    assert!(heard[..20_000] == expected[..20_000]);
    let (mut again, mut next) = live(&project, &rack);
    let mut more = vec![[0.0; 2]; 960];
    player.keep_up().unwrap();
    stage.play(&mut more);
    let last = heard.len();
    assert!(more[..] == expected[last..last + 960], "it still plays");
    let (heard, _) = play((&mut again, &mut next), vec![], || 480, 20_000);
    assert!(heard[..20_000] == expected[..20_000]);
    assert_eq!([1, 2].map(|number| rack.state(number).starts), [2, 2]);
}

/// Nobody listens to a render, so nobody would notice.
#[test]
fn a_plugin_that_dies_stops_a_render_and_is_named() {
    let bass = device("bass", &json!({}));
    let project = project(vec![synth(1)], vec![bass, late(10), effect(2)]);
    let rack = Rack::new(&[(1, 0), (2, 0)]);
    let rig = rack.rig(&project);
    let song = project.song(RATE).unwrap();
    let mut session = Session::new(song, rig, Setup::default()).unwrap();
    session.render(1_000).unwrap();
    rack.state(2).is_dead = true;
    // The first track takes two nodes. Then come the bass, the latency, and what
    // asks the plugin.
    let node = NodeId::new(5);
    let stopped = SessionError::Render(RenderError::NotANumber { node });
    assert_eq!(session.render(1_000), Err(stopped));
}

#[test]
fn a_plugin_that_is_not_there_is_missing_and_one_in_the_wrong_place_is_refused() {
    let nothing: &Find<'_> = &|_, _| None;
    let built = build_with(&project(vec![synth(1)], vec![]), RATE, nothing).unwrap();
    assert_eq!(built.missing, [(0, 0)]);
    let refused = |devices| {
        let refused = build_with(&project(devices, vec![]), RATE, nothing);
        let refused = refused.expect_err("it can't be played");
        (refused.device, refused.reason)
    };
    let kick = device("kick", &json!({}));
    let alone = build_with(&project(vec![effect(1)], vec![]), RATE, nothing).unwrap();
    assert_eq!(
        alone.missing,
        [(0, 0)],
        "a track can do without an instrument"
    );
    let instrument = "an instrument comes first";
    assert_eq!(refused(vec![kick, synth(1)]), (1, instrument));
}

/// A plugin takes up two places in the graph. Nobody outside has to know.
#[test]
fn a_control_turns_the_same_device_when_a_plugin_is_in_front_of_it() {
    let drive = device("drive", &json!({}));
    let bass = device("bass", &json!({}));
    let turns = Address::new(drive.id, project::What::OVERSAMPLING);
    let mut project = project(vec![synth(1)], vec![bass, effect(2), effect(3), drive]);
    project.controls = vec![Control {
        turns,
        ..Control::default()
    }];
    let rig = Rack::new(&[(1, 0), (2, 0), (3, 0)]).rig(&project);
    // Two for the first track, one for the bass and two for each plugin.
    let turned: Vec<_> = rig
        .controls
        .iter()
        .map(|on| (on.node, on.setting))
        .collect();
    assert_eq!(turned, [(NodeId::new(7), 0)]);
    let tracks: Vec<_> = rig.tracks.iter().map(|on| on.node).collect();
    assert_eq!(tracks, [0, 2].map(NodeId::new));
}

/// It has one state, whatever the song does. It gets every frame once, every key
/// goes down and up once, and it never starts over in between.
#[test]
fn a_plugin_lives_through_a_stop_and_through_changes_at_rest() {
    let bass = || device("bass", &json!({}));
    let chain = |after: u32| {
        let first = vec![synth(1), late(after)];
        project(first, vec![bass(), effect(2), late(after / 2)])
    };
    for (seed, callback) in [(1, 480), (2, 64), (3, 1_000), (4, 333)] {
        // The song stops with nothing under way, or in the middle of a change.
        for changes_before in [None, Some(0), Some(1), Some(6)] {
            let rack = Rack::new(&[(1, 100), (2, 64)]);
            let (mut player, mut stage) = live(&chain(0), &rack);
            let mut go_on = |player: &mut Player, frames: usize| {
                let mut loudest = 0.0_f32;
                for _ in 0..frames / callback {
                    player.keep_up().unwrap();
                    let mut block = vec![[0.0; 2]; callback];
                    stage.play(&mut block);
                    let sides = block.iter().flatten();
                    loudest = sides.fold(loudest, |most, side| most.max(side.abs()));
                }
                loudest
            };
            go_on(&mut player, 21_000 + seed * 1_111);
            if let Some(callbacks) = changes_before {
                player.change(rack.rig(&chain(3_000))).unwrap();
                for _ in 0..200 {
                    player.keep_up().unwrap();
                }
                go_on(&mut player, callbacks * callback);
            }
            player.stop();
            go_on(&mut player, 12_000);
            assert!(!player.is_changing());
            assert_eq!([1, 2].map(|number| rack.state(number).keys), [0; 2]);

            // Hands on both tracks, while devices come and go.
            for (track, key) in [(0, 60), (1, 41)] {
                let down = NoteEvent::on(key);
                player.press(track, down, None).unwrap();
            }
            assert!(go_on(&mut player, 12_000) > 0.05);
            for after in [2_000, 0, 2_000] {
                player.change(rack.rig(&chain(after))).unwrap();
                while player.is_changing() {
                    assert!(go_on(&mut player, 2_000) > 0.05, "it goes on");
                }
                assert!(player.refused().is_none());
            }
            for (track, key) in [(0, 60), (1, 41)] {
                player.press(track, NoteEvent::off(key), None).unwrap();
            }
            go_on(&mut player, 12_000);
            assert_eq!([1, 2].map(|number| rack.state(number).keys), [0; 2]);
            assert_eq!([1, 2].map(|number| rack.state(number).starts), [1; 2]);
            let told = rack.told(1).into_iter().map(|(_, what)| what);
            let downs = told.filter(|what| *what == What::on(60));
            assert_eq!(downs.count(), 1);
        }
    }
}

#[test]
fn the_last_part_of_a_long_callback_cannot_restart_the_wait() {
    let project = jumps::sweep(q(2, 1), false);
    let rack = Rack::new(&[(1, 0)]);
    let (mut player, mut stage) = jumps::open(&project, &rack);
    let began = std::time::Instant::now()
        .checked_sub(Duration::from_millis(40))
        .unwrap();
    for frames in [1_024, 1_024, 352] {
        player.keep_up().unwrap();
        stage.play_in(&mut vec![[0.0; 2]; frames], 2_400, began);
    }
    let now = rack.state(1);
    assert_eq!(now.next, 2_400);
    assert_eq!(now.waits, [Duration::ZERO; 3]);
}
