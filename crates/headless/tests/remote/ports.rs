//! Every port has a different sound. The observed order has gaps,
//! and is different from the order in which we save the connections.

use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, Mutex},
    time::Duration,
};

use headless::{
    AudioPort, AudioPorts, Built, Frame, Outside, Piece, Remote, Session, Setup, Told, Which,
    build_with, export,
};
use project::{Device, Format, Port, PortEdit, Project, Track};
use timing::Latency;

use crate::{HUM, LIVE, RATE, Rack, project, q};

fn port(number: u32) -> Port {
    Port {
        number,
        name: format!("Bus {number}"),
        channels: 2,
        auxiliary: true,
    }
}

fn panel() -> AudioPorts {
    let make = |number: u32| AudioPort {
        number,
        name: format!("Bus {number}"),
        channels: 2,
        auxiliary: true,
        connected: number != 2,
        stays_on: false,
    };
    AudioPorts::new(
        vec![make(2), make(3), make(1)],
        vec![make(3), make(2), make(1)],
    )
    .expect("two keys and outputs")
}

type Three = [Frame; 3];

#[derive(Debug, Default)]
struct State {
    sent: Vec<Three>,
    queue: VecDeque<Three>,
    pending: HashMap<u32, Vec<Three>>,
}

#[derive(Debug)]
struct Split {
    ports: AudioPorts,
    state: Mutex<State>,
}

impl Split {
    fn reply(&self, ticket: u32, out: &mut [Frame], pair: usize) -> bool {
        let mut state = self.state.lock().expect("a running device");
        let data = &state.pending[&ticket];
        assert_eq!(out.len(), data.len());
        for (frame, answer) in out.iter_mut().zip(data) {
            *frame = answer[pair];
        }
        if pair == 2 {
            state.pending.remove(&ticket);
        }
        true
    }
}

impl Remote for Split {
    fn ports(&self) -> &AudioPorts {
        &self.ports
    }
    fn latency(&self) -> Latency {
        Latency::new(256)
    }
    fn ask(&self, _: &Piece, _: &[Frame], _: &[Told]) -> Option<u32> {
        None
    }
    fn ask_all(&self, piece: &Piece, heard: &[&[Frame]], _: &[Told]) -> Option<u32> {
        let mut state = self.state.lock().ok()?;
        if piece.starts_over {
            assert_eq!(state.sent.len(), 0);
            state.queue = vec![[[0.0; 2]; 3]; 256].into();
        }
        assert_eq!(piece.steady, state.sent.len() as u64, "once per piece");
        let mut result = Vec::new();
        let [main, after, before] = heard else {
            return None;
        };
        assert_eq!(main.len(), after.len());
        assert_eq!(main.len(), before.len());
        for i in 0..main.len() {
            state.sent.push([main[i], after[i], before[i]]);
            // Main carries the bass on the left and the key on the right.
            state.queue.push_back([
                [main[i][0], after[i][0]],
                after[i],
                before[i].map(|s| s * 2.0),
            ]);
            result.push(state.queue.pop_front()?);
        }
        let ticket = u32::try_from(state.sent.len()).ok()?;
        assert!(state.pending.insert(ticket, result).is_none());
        Some(ticket)
    }
    fn answer(&self, ticket: u32, out: &mut [Frame], _: Duration) -> bool {
        self.reply(ticket, out, 0)
    }
    fn extra(&self, ticket: u32, index: usize, out: &mut [Frame]) -> bool {
        self.reply(ticket, out, index + 1)
    }
}

struct Band {
    players: Rack,
    split: Arc<Split>,
    outside: Arc<Outside>,
}

impl Band {
    fn new(ports: AudioPorts) -> Self {
        let split = Arc::new(Split {
            ports,
            state: Mutex::default(),
        });
        let outside = Arc::new(Outside::new(Arc::clone(&split) as _, 1 << 16));
        Self {
            players: Rack::new(&[(1, 100), (2, 300), (3, 50)]),
            split,
            outside,
        }
    }

    fn build(&self, song: &Project) -> Built {
        build_with(song, RATE, &|track, slot| {
            let (_, class) = song.strip(track)?.devices[slot].identity()?;
            match class {
                "kick" => Some(Arc::clone(&self.players.0[&1].1)),
                "hat" => Some(Arc::clone(&self.players.0[&3].1)),
                "bass" => Some(Arc::clone(&self.players.0[&2].1)),
                "split" => Some(Arc::clone(&self.outside)),
                _ => None,
            }
        })
        .expect("a graph")
    }
}

fn listen(song: &Project, n: u32, source: usize) -> PortEdit {
    PortEdit::Listen {
        device: song.tracks[1].devices[1].id,
        input: port(n),
        source: Some((song.tracks[source].id, n == 3)),
    }
}

fn receive(song: &Project, n: u32, track: usize) -> PortEdit {
    PortEdit::Receive {
        device: song.tracks[1].devices[1].id,
        output: port(n),
        track: song.tracks[track].id,
        on: true,
    }
}

fn song(format: Format) -> Project {
    let kick = Device::plugin(format, "kick", "Kick", true);
    let bass = Device::plugin(format, "bass", "Bass", true);
    let split = Device::plugin(format, "split", "Split", false);
    let mut song = project(vec![kick], vec![bass, split]);
    song.speed = q(120, 1);
    for n in [1, 3] {
        song.tracks.push(Track::default());
        song.connect(&listen(&song, n, 0)).expect("a key");
        song.connect(&receive(&song, n, song.tracks.len() - 1))
            .expect("a receiver");
    }
    song
}

fn play(song: &Project, engine: Which) -> (Vec<Frame>, Vec<Three>) {
    let band = Band::new(panel());
    let built = band.build(song);
    assert_eq!(built.missing, []);
    let score = song.song(RATE).expect("a score");
    let mut session = Session::new(score, built.rig, Setup { engine, ..LIVE }).expect("ready");
    for _ in 0..32 {
        session.render(479).expect("a piece");
    }
    let from = session.wait().get() as usize;
    let heard = session.heard()[from..from + 12_000].to_vec();
    let sent = band
        .split
        .state
        .lock()
        .expect("a running device")
        .sent
        .clone();
    (heard, sent)
}

#[test]
fn kick_and_bass_meet_at_300_and_all_paths_reach_the_mix_at_556() {
    let song = song(Format::Clap);
    let rig = Band::new(panel()).build(&song).rig;
    let mut graph = rig.graph;
    let plan = engine::compile_for(&mut graph, rig.speakers).unwrap();
    let ask = rig.remotes[2].node.index();
    assert_eq!(plan.nodes[ask].input_latency, Latency::new(300));
    assert_eq!(plan.nodes[ask].pads, [Latency::ZERO; 3]);
    assert_eq!(
        plan.nodes[rig.speakers.index()].input_latency,
        Latency::new(556)
    );
    assert_eq!(graph.nodes[0].waits, Latency::new(200));
    for engine in [Which::Reference, Which::Live] {
        let (heard, sent) = play(&song, engine);
        assert_eq!(sent.iter().position(|f| f[0][0] != 0.0), Some(300));
        assert_eq!(sent.iter().position(|f| f[1][0] != 0.0), Some(300));
        assert_eq!(sent.iter().position(|f| f[2][0] != 0.0), Some(300));
        assert_eq!(sent[6299], [[HUM; 2]; 3]);
        assert_eq!(sent[6300], [[HUM; 2], [0.0; 2], [0.0; 2]]);
        assert_eq!(heard[0], [5.0 * HUM; 2]);
        assert_eq!(heard[5999], [5.0 * HUM; 2]);
        assert_eq!(heard[6000], [HUM, 0.0]);
    }
}

#[test]
fn a_soloed_compressor_hears_a_muted_key_only_before_volume() {
    let mut song = song(Format::Vst3);
    song.tracks[0].mix.pan = 0.5;
    song.tracks[1].mix.soloed = true;
    for muted in [false, true] {
        song.tracks[0].mix.muted = muted;
        let key = if muted { [0.0; 2] } else { [0.5 * HUM, HUM] };
        for engine in [Which::Reference, Which::Live] {
            let (heard, sent) = play(&song, engine);
            assert_eq!(sent[300], [[HUM; 2], key, [HUM; 2]]);
            assert_eq!(heard[0], [HUM, key[0]]);
            assert_eq!(heard[6000], [HUM, 0.0]);
        }
    }
}

#[test]
fn the_source_fader_and_the_post_fader_key_finish_their_ramps_together() {
    use project::{Address, Control, Step};
    let mut song = song(Format::Clap);
    song.controls.push(Control {
        turns: Address::new(song.tracks[0].id, "muted"),
        name: "Kick cut".into(),
        steps: vec![Step::new(q(0, 1), 0.0), Step::new(q(1, 8), 1.0)],
        ..Control::default()
    });
    let song = Project::from_text(&song.to_text()).unwrap();
    let rig = Band::new(panel()).build(&song).rig;
    let product = export(&song.song(RATE).unwrap(), rig, q(2, 1)).unwrap();
    assert_eq!(product.stems[0][2999], [HUM; 2]);
    assert_eq!(product.stems[0][4000], [0.0; 2]);
    assert_eq!(product.stems[2][4000], [2.0 * HUM; 2]);
    for at in 0..12_000 {
        let direct = product.stems[0][at];
        assert_eq!(product.stems[1][at], [HUM, direct[0]]);
        assert_eq!(product.stems[3][at], direct);
    }
    for engine in [Which::Reference, Which::Live] {
        let (heard, _) = play(&song, engine);
        assert_eq!(crate::differs(&heard, &product.mix), None);
    }
}

#[test]
fn a_lost_key_stays_connected_and_cannot_promote_the_other_key() {
    use serde_json::{Value, json};
    let song = song(Format::Clap);
    let mut file: Value = serde_json::from_str(&song.to_text()).unwrap();
    let keys = &mut file["tracks"][1]["devices"][1]["inputs"];
    assert_eq!(keys[1]["into"], 3);
    keys[1]["part"] = json!(project::Id::numbered(1001));
    let read = Project::read(&file.to_string()).unwrap();
    assert_eq!(read.mended.len(), 1);
    for engine in [Which::Reference, Which::Live] {
        let (heard, sent) = play(&read.project, engine);
        assert_eq!(sent[300], [[HUM; 2], [0.0; 2], [HUM; 2]]);
        assert_eq!(heard[0], [4.0 * HUM, 3.0 * HUM]);
    }
}

#[test]
fn changed_ports_cannot_use_an_old_plugin_or_leak_its_main_signal() {
    for format in [Format::Clap, Format::Vst3] {
        let song = song(format);
        for output in [false, true] {
            for change in 0..5 {
                let (mut inputs, mut outputs) =
                    (panel().inputs().to_vec(), panel().outputs().to_vec());
                let ports = if output { &mut outputs } else { &mut inputs };
                let pin = ports.iter_mut().find(|p| p.number == 3).unwrap();
                match change {
                    0 => pin.number = 4,
                    1 => pin.channels = 1,
                    2 => pin.auxiliary = false,
                    3 => pin.connected = false,
                    _ => pin.name = "Another".into(),
                }
                let band = Band::new(AudioPorts::new(inputs, outputs).unwrap());
                let built = band.build(&song);
                if change == 4 && format == Format::Clap {
                    assert_eq!(built.missing, []);
                } else {
                    assert_eq!(built.missing, [(1, 1)]);
                    let mut session =
                        Session::new(song.song(RATE).unwrap(), built.rig, LIVE).unwrap();
                    session.render(1024).unwrap();
                    assert_eq!(
                        session.heard()[session.wait().get() as usize],
                        [2.0 * HUM; 2]
                    );
                    assert_eq!(band.split.state.lock().unwrap().sent.len(), 0);
                }
            }
        }
    }
}

#[test]
fn capture_reopen_and_export_follow_the_saved_order_and_ignore_the_source_mute() {
    let mut song = song(Format::Vst3);
    song.tracks[0].mix.pan = -1.0;
    song.tracks[1].mix.muted = true;
    song.connect(&receive(&song, 1, 3)).unwrap();
    song.tracks[2].devices.push(crate::late(83));
    song.master.devices.push(crate::late(207));
    for engine in [Which::Reference, Which::Live] {
        let rig = Band::new(panel()).build(&song).rig;
        let mut session =
            Session::new(song.song(RATE).unwrap(), rig, Setup { engine, ..LIVE }).unwrap();
        for _ in 0..108 {
            session.render(480).unwrap();
        }
        let take = session.capture(q(2, 1)).unwrap();
        let captured = song.with_take(&take);
        let opened = Project::from_text(&captured.to_text()).unwrap();
        assert_eq!(opened.patches(), song.patches());
        let rig = Band::new(panel()).build(&opened).rig;
        let product = export(&opened.song(RATE).unwrap(), rig, q(2, 1)).unwrap();
        assert_eq!(product.stems.len(), 4);
        assert_eq!(product.stems[0][0], [HUM, 0.0]);
        assert_eq!(product.stems[1][0], [0.0; 2]);
        assert_eq!(product.stems[2][0], [2.0 * HUM; 2]);
        assert_eq!(product.stems[3][0], [3.0 * HUM, 2.0 * HUM]);
        assert_eq!(product.mix[0], [6.0 * HUM, 4.0 * HUM]);
        let from = session.wait().get() as usize;
        assert_eq!(
            crate::differs(
                &session.heard()[from..from + 48_000],
                &product.mix[..48_000]
            ),
            None
        );
    }
}

fn another_kick(song: &mut Project) {
    let hat = Device::plugin(Format::Clap, "hat", "Hat", true);
    song.tracks.push(Track {
        devices: vec![hat],
        placements: vec![project::Placement {
            length: q(16, 1),
            ..project::Placement::default()
        }],
        ..Track::default()
    });
}

#[test]
fn groups_and_returns_feed_hidden_keys_without_defeating_solo() {
    for send in [false, true] {
        let mut song = song(Format::Clap);
        song.tracks.push(Track::default());
        another_kick(&mut song);
        for child in [0, 5] {
            if send {
                song.tracks[child].sends.push(project::Send {
                    to: 4,
                    ..project::Send::default()
                });
            } else {
                song.tracks[child].into = Some(4);
            }
        }
        song.tracks[4].mix.pan = 0.5;
        for n in [1, 3] {
            song.connect(&listen(&song, n, 4)).unwrap();
        }
        song.tracks[1].mix.soloed = true;
        for engine in [Which::Live, Which::Reference] {
            song.tracks[0].mix.soloed = false;
            let (heard, sent) = play(&song, engine);
            assert_eq!(sent[300], [[HUM; 2], [HUM, 2.0 * HUM], [2.0 * HUM; 2]]);
            assert_eq!(heard[0], [HUM; 2]);
            song.tracks[0].mix.soloed = true;
            let (heard, sent) = play(&song, engine);
            assert_eq!(sent[300], [[HUM; 2], [0.5 * HUM, HUM], [HUM; 2]]);
            let mix = if send { 2.5 * HUM } else { 1.5 * HUM };
            assert_eq!(heard[0], [mix; 2]);
        }
    }
}

#[test]
fn an_instrument_receives_the_first_key_after_an_implicit_silent_main() {
    let mut song = song(Format::Clap);
    song.tracks[1].devices.remove(0);
    song.tracks[1].devices[0]
        .settings
        .insert("instrument".into(), true.into());
    song.tracks[0].mix.pan = 0.5;
    for engine in [Which::Live, Which::Reference] {
        let (heard, sent) = play(&song, engine);
        assert_eq!(sent[100], [[0.0; 2], [0.5 * HUM, HUM], [HUM; 2]]);
        assert_eq!(heard[0], [3.0 * HUM, 4.5 * HUM]);
    }
}

#[test]
fn the_key_moves_with_its_source_track_in_both_directions() {
    let mut song = song(Format::Vst3);
    song.tracks[1].mix.soloed = true;
    song.clips[0].notes[0].at = q(1, 8);
    for (offset, first) in [(-10_000, 2520), (10_000, 3480)] {
        song.tracks[0].nudge_microseconds = offset;
        for engine in [Which::Live, Which::Reference] {
            let (heard, sent) = play(&song, engine);
            assert_eq!(heard.iter().position(|f| f[1] != 0.0), Some(first));
            assert_eq!(heard[first - 1], [HUM, 0.0]);
            assert_eq!(heard[first], [HUM; 2]);
            assert_eq!(heard[first + 6000], [HUM, 0.0]);
            assert_eq!(sent.iter().filter(|f| f[1][0] != 0.0).count(), 6000);
        }
    }
}

#[test]
fn a_latency_change_keeps_all_outputs_from_one_ask_including_their_history() {
    let song = song(Format::Vst3);
    let mut moved = song.clone();
    moved.tracks[2].devices.push(crate::late(3000));
    moved.tracks[1].devices.push(crate::late(142));
    let expected = export(
        &song.song(RATE).unwrap(),
        Band::new(panel()).build(&song).rig,
        q(4, 1),
    )
    .unwrap();
    for block in [257, 512] {
        let band = Band::new(panel());
        let (mut player, mut stage) =
            headless::Player::live(song.song(RATE).unwrap(), band.build(&song).rig, LIVE).unwrap();
        let changes = vec![
            (14000, band.build(&moved).rig),
            (38000, band.build(&song).rig),
        ];
        let (heard, landed) = crate::play((&mut player, &mut stage), changes, || block, 60_000);
        assert_eq!(landed.len(), 2);
        assert_eq!(crate::differs(&heard, &expected.mix[..60_000]), None);
    }
}

#[test]
fn switching_one_key_smooths_only_that_input() {
    let mut song = song(Format::Clap);
    song.tracks.push(Track::default());
    song.clips[0].notes.truncate(1);
    song.clips[0].notes[0].length = q(4, 1);
    let mut moved = song.clone();
    moved.connect(&listen(&song, 3, 4)).unwrap();
    let band = Band::new(panel());
    let (mut player, mut stage) =
        headless::Player::live(song.song(RATE).unwrap(), band.build(&song).rig, LIVE).unwrap();
    let changes = vec![(8_000, band.build(&moved).rig)];
    let (heard, landed) = crate::play((&mut player, &mut stage), changes, || 239, 24_000);
    assert_eq!(landed.len(), 1);
    assert_eq!(heard[0], [5.0 * HUM; 2]);
    assert_eq!(heard[23000], [4.0 * HUM, 3.0 * HUM]);
    let frames = &band.split.state.lock().unwrap().sent;
    let at = frames.iter().skip(300).position(|f| f[1][0] < HUM).unwrap() + 300;
    assert!((8000..22000).contains(&at));
    for step in 0_u16..256 {
        let level = HUM * f32::from(255 - step) / 256.0;
        assert_eq!(
            frames[at + usize::from(step)],
            [[HUM; 2], [level; 2], [HUM; 2]]
        );
    }
}

#[test]
fn all_outputs_repeat_on_the_same_frame_when_a_loop_turns_inside_a_piece() {
    let mut song = song(Format::Clap);
    song.speed = q(240, 1);
    song.clips[0].notes.truncate(1);
    song.clips[0].notes[0].length = q(1, 2);
    song.region = project::Region {
        at: q(0, 1),
        length: q(1, 1),
        on: true,
    };
    song.tracks[0].mix.pan = 1.0;
    for engine in [Which::Reference, Which::Live] {
        let band = Band::new(panel());
        let setup = Setup {
            engine,
            looping: song.looping(),
            ..LIVE
        };
        assert!(setup.looping.is_some());
        let mut session =
            Session::new(song.song(RATE).unwrap(), band.build(&song).rig, setup).unwrap();
        for _ in 0..108 {
            session.render(483).unwrap();
        }
        let from = session.wait().get() as usize;
        let heard = session.heard();
        for at in 0..48_000 {
            let expected = if at % 12_000 < 6_000 {
                [3.0 * HUM, 4.0 * HUM]
            } else {
                [HUM, 0.0]
            };
            assert_eq!(heard[from + at], expected, "song frame {at}");
        }
        let take = session.capture(q(4, 1)).unwrap();
        let saved = Project::from_text(&song.with_take(&take).to_text()).unwrap();
        let rig = Band::new(panel()).build(&saved).rig;
        let product = export(&saved.song(RATE).unwrap(), rig, q(4, 1)).unwrap();
        assert_eq!(
            crate::differs(&heard[from..from + 48_000], &product.mix[..48_000]),
            None
        );
    }
}
