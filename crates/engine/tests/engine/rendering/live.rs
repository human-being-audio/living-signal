//! What a live engine does with a device that breaks, and with what comes late.

use engine::{Controls, Health, RenderError, Schedule, Sound, compile, split};
use timing::{AcceptedPlan, Graph, NodeId, Occurrence, RenderFrame};

use super::{Breaks, Flood, SMALL, start};
use crate::{
    compiling::ROOMY,
    support::{Click, Devices, Lag, NOTE, is_loud, node, sides},
};

/// Two sources into a pair of speakers, as two halves.
fn halves(devices: Devices) -> (Controls, Sound) {
    let inputs = [(0, 0, 0), (1, 0, 0)];
    let nodes = vec![
        node(&[], &[0]),
        node(&[], &[0]),
        node(&inputs, &[0]),
        node(&[(2, 0, 0)], &[]),
    ];
    let graph = Graph { nodes };
    let plan = compile(&graph).expect("a valid graph");
    let plan = AcceptedPlan::check(graph, plan, ROOMY).expect("a valid plan");
    split(plan, devices, &start(None), SMALL, NodeId::new(3)).expect("it fits")
}

#[test]
fn live_a_broken_device_goes_quiet_and_the_rest_plays_on() {
    let devices: Devices = vec![
        Box::new(Breaks(100)),
        Box::new(Breaks(i64::MAX)),
        Box::new(Lag::new(&[0])),
        Box::new(Lag::new(&[])),
    ];
    let (controls, mut sound) = halves(devices);
    let mut out = [[0.0; 2]; 300];
    sound.play(&mut out);
    // Both, then nothing trusted from the block that broke, and then the other.
    assert_eq!(out[..64], [[0.5; 2]; 64]);
    assert_eq!(out[64..], [[0.25; 2]; 236]);
    let health = Health {
        silenced: Some(NodeId::new(0)),
        ..Health::default()
    };
    assert_eq!(controls.health(), health);
}

#[test]
fn live_a_late_note_is_played_at_once_and_counted() {
    let devices: Devices = vec![
        Box::new(Click(1.0)),
        Box::new(Click(1.0)),
        Box::new(Lag::new(&[0])),
        Box::new(Lag::new(&[])),
    ];
    // The instruments hear only what is scheduled for them.
    let (mut controls, mut sound) = halves(devices);
    let mut out = [[0.0; 2]; 128];
    controls
        .schedule(NodeId::new(0), Occurrence::new(130), NOTE)
        .unwrap();
    sound.play(&mut out);
    assert_eq!(controls.next(), RenderFrame::new(128));
    controls
        .schedule(NodeId::new(1), Occurrence::new(100), NOTE)
        .unwrap();
    sound.play(&mut out);
    let hits: Vec<_> = (0..)
        .zip(out)
        .filter(|&(_, frame)| is_loud(frame))
        .collect();
    assert_eq!(hits, [(0, sides(1.0)), (2, sides(1.0))]);
    assert_eq!(
        controls.health(),
        Health {
            late: 1,
            ..Health::default()
        }
    );
}

/// Hands can't be known ahead, and the song always is.
#[test]
fn live_a_hand_comes_in_before_what_is_waiting() {
    let devices: Devices = vec![
        Box::new(Click(1.0)),
        Box::new(Click(1.0)),
        Box::new(Lag::new(&[0])),
        Box::new(Lag::new(&[])),
    ];
    let (mut controls, mut sound) = halves(devices);
    let mut out = vec![[0.0; 2]; 512];
    sound.play(&mut out[..128]);
    let node = NodeId::new(0);
    controls.schedule(node, Occurrence::new(300), NOTE).unwrap();
    controls
        .play_now(node, RenderFrame::new(200), NOTE)
        .unwrap();
    // This moment has gone by, which is nobody's fault.
    controls.play_now(node, RenderFrame::new(50), NOTE).unwrap();
    // The song still goes on in time order.
    controls.schedule(node, Occurrence::new(301), NOTE).unwrap();
    sound.play(&mut out[128..]);
    let hits = (0..).zip(out).filter(|&(_, frame)| is_loud(frame));
    let hits: Vec<_> = hits.map(|(frame, _)| frame).collect();
    assert_eq!(hits, [128, 200, 300, 301]);
    assert_eq!(controls.health(), Health::default());
}

#[test]
fn live_a_lost_note_stops_everything_in_silence() {
    let devices: Devices = vec![
        Box::new(Flood(5)),
        Box::new(Breaks(i64::MAX)),
        Box::new(Lag::new(&[0])),
        Box::new(Lag::new(&[])),
    ];
    let (controls, mut sound) = halves(devices);
    let mut out = [[1.0; 2]; 200];
    sound.play(&mut out);
    assert_eq!(out, [[0.0; 2]; 200]);
    let stopped = Some(RenderError::EventsFull {
        node: NodeId::new(0),
    });
    assert_eq!(controls.health().stopped, stopped);
}
