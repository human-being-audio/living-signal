//! The reference fixture from `docs/timing.md`, through the real engine.

use std::collections::HashMap;

use engine::{Payload, Processor, compile};
use serde_json::Value;
use timing::{Graph, Quarters};

use crate::support::{
    Click, Clip, Dice, Gate, Heard, Lag, NOTE, Song, What, beat, blocks, node, run,
};

fn case() -> Value {
    let json = include_str!("../../../../tests/reference/compensated_chain.json");
    serde_json::from_str(json).expect("valid JSON")
}

fn number(value: &Value) -> i64 {
    value.as_i64().expect("a whole number")
}

fn small(value: &Value) -> u32 {
    u32::try_from(number(value)).expect("a small number")
}

fn list(value: &Value) -> &[Value] {
    value.as_array().expect("a list")
}

/// The fixture's graph, with none of the padding it says to expect.
#[derive(Default)]
struct Built {
    graph: Graph,
    devices: Vec<Box<dyn Fn() -> Box<dyn Processor>>>,
    ids: HashMap<String, u32>,
}

impl Built {
    fn add(
        &mut self,
        inputs: &[(u32, u32, u32)],
        outputs: &[u32],
        runs: impl Fn() -> Box<dyn Processor> + 'static,
    ) -> u32 {
        self.graph.nodes.push(node(inputs, outputs));
        self.devices.push(Box::new(runs));
        u32::try_from(self.graph.nodes.len()).expect("a small graph") - 1
    }

    fn new(case: &Value, trigger_latency: u32) -> Self {
        let mut built = Self::default();
        let q = number(&case["source_occurrence"]);
        for listed in list(&case["nodes"]) {
            let id = listed["id"].as_str().expect("a name");
            let own = if id == "trigger" { trigger_latency } else { 0 };
            let payload = if id == "step" {
                Payload::Set {
                    setting: 0,
                    value: 1.0,
                }
            } else {
                NOTE
            };
            let clip = move || {
                Box::new(Clip {
                    at: vec![q],
                    own,
                    payload,
                }) as _
            };
            let hears = |built: &Self| -> Vec<_> {
                let from = list(&listed["inputs"]).iter().map(|input| &input["from"]);
                from.map(|from| (built.ids[from.as_str().expect("a name")], 0, 0))
                    .collect()
            };
            let added = match listed["kind"].as_str().expect("a kind") {
                "event" => built.add(&[], &[own], clip),
                "impulse" => {
                    let clip = built.add(&[], &[0], clip);
                    let level = if number(&listed["value"]) > 0 {
                        1.0
                    } else {
                        -1.0
                    };
                    built.add(&[(clip, 0, 0)], &[0], move || Box::new(Click(level)) as _)
                }
                "probe" => built.add(&hears(&built), &[0, 0], || Box::new(Gate(0.0)) as _),
                "delay" | "sum" => {
                    let latency = small(&listed["latency"]);
                    built.add(&hears(&built), &[latency], move || {
                        Box::new(Lag::new(&[latency])) as _
                    })
                }
                other => unreachable!("the fixture has a new kind of node: {other}"),
            };
            built.ids.insert(id.to_owned(), added);
        }
        for (ear, from, output) in [
            ("null", "null_bus", 0),
            ("gain", "control", 1),
            ("out", "master", 0),
        ] {
            let added = built.add(&[(built.ids[from], output, 0)], &[], || {
                Box::new(Lag::new(&[])) as _
            });
            built.ids.insert(ear.to_owned(), added);
        }
        built
    }
}

struct Ran {
    ids: HashMap<String, u32>,
    heard: Vec<Heard>,
}

impl Ran {
    fn at(&self, node: &str) -> Vec<Heard> {
        let node = self.ids[node] as usize;
        self.heard
            .iter()
            .copied()
            .filter(|heard| heard.node == node)
            .collect()
    }
}

const TOTAL: u32 = 54_288;

fn render(case: &Value, trigger_latency: u32, blocks: &[u32]) -> Ran {
    let Built {
        graph,
        devices,
        ids,
    } = Built::new(case, trigger_latency);
    let devices = || devices.iter().map(|device| device()).collect();
    let looping = list(&case["transport_loop"]);
    let tempo = small(&case["tempo_bpm"]);
    let song = Song {
        pre_roll: 0,
        looping: Some((
            beat(tempo, number(&looping[0])),
            beat(tempo, number(&looping[1])),
        )),
        beats_per_minute: tempo,
    };
    Ran {
        ids,
        heard: run(&graph, devices, &song, blocks),
    }
}

fn even(size: u32) -> Vec<u32> {
    blocks(TOTAL, || size)
}

fn check(case: &Value, ran: &Ran) {
    let expected = &case["expected"];
    let frame = |point: &str| number(&expected[point]["frame"]);
    let samples =
        |heard: &[Heard]| -> Vec<_> { heard.iter().map(|h| (h.input, h.frame, h.what)).collect() };
    let one = What::Sample(1.0);

    assert_eq!(samples(&ran.at("arm_a")), [(0, frame("source"), one)]);
    // Both halves of the null arrive, and then nothing comes out.
    let join = [
        (0, frame("join"), one),
        (1, frame("join"), What::Sample(-1.0)),
    ];
    assert_eq!(samples(&ran.at("null_bus")), join);
    assert_eq!(ran.at("null"), []);

    let control = ran.at("control");
    let arrivals: Vec<_> = control.iter().map(|h| (h.input, h.frame)).collect();
    assert_eq!(
        arrivals,
        [0, 1, 2, 3].map(|input| (input, frame("control")))
    );
    let phase = expected["control"]["quarter_note_phase"]
        .as_str()
        .expect("a fraction");
    let (top, bottom) = phase.split_once('/').expect("a fraction");
    let phase = Quarters::new(
        top.parse().expect("a number"),
        bottom.parse().expect("a number"),
    );
    assert!(
        control.iter().all(|h| Some(h.phase) == phase),
        "{control:?}"
    );

    // The gain is closed until its frame and fully open from it.
    let gain = samples(&ran.at("gain"));
    let open: Vec<_> = (frame("control")..TOTAL.into())
        .map(|frame| (0, frame, one))
        .collect();
    assert_eq!(gain, open);

    assert_eq!(samples(&ran.at("out")), [(0, frame("sink"), one)]);
}

#[test]
fn the_compiler_finds_the_padding_the_fixture_expects() {
    let case = case();
    let built = Built::new(&case, 0);
    let plan = compile(&built.graph).unwrap();
    for listed in list(&case["nodes"])
        .iter()
        .filter(|listed| listed["inputs"].is_array())
    {
        let id = listed["id"].as_str().unwrap();
        let expected: Vec<_> = list(&listed["inputs"])
            .iter()
            .map(|i| small(&i["pad"]))
            .collect();
        let pads = &plan.nodes[built.ids[id] as usize].pads;
        assert_eq!(
            pads.iter().map(|pad| pad.get()).collect::<Vec<_>>(),
            expected,
            "{id}"
        );
    }
}

#[test]
fn everything_meets_on_its_frame_at_every_block_size() {
    let case = case();
    for size in list(&case["block_sizes"]).iter().map(small) {
        check(&case, &render(&case, 0, &even(size)));
    }
}

#[test]
fn everything_meets_on_its_frame_however_the_blocks_fall() {
    let case = case();
    let steady = render(&case, 0, &even(128)).heard;
    let ignore_offsets = |heard: Vec<Heard>| -> Vec<_> {
        let mut heard: Vec<_> = heard
            .into_iter()
            .map(|h| Heard { offset: 0, ..h })
            .collect();
        heard.sort_by_key(|h| (h.node, h.input, h.frame));
        heard
    };
    let steady = ignore_offsets(steady);
    for seed in 1..=20 {
        let mut dice = Dice(seed);
        let ran = render(&case, 0, &blocks(TOTAL, || 1 + dice.below(1_024)));
        check(&case, &ran);
        assert_eq!(ignore_offsets(ran.heard), steady, "seed {seed}");
    }
}

#[test]
fn offsets_in_a_128_frame_callback_are_the_published_ones() {
    let case = case();
    let ran = render(&case, 0, &even(128));
    for (point, node) in [
        ("source", "arm_a"),
        ("join", "null_bus"),
        ("control", "control"),
        ("sink", "out"),
    ] {
        let expected = small(&case["expected"][point]["offset_in_128"]);
        assert!(
            ran.at(node).iter().all(|heard| heard.offset == expected),
            "{point}"
        );
    }
}

#[test]
fn a_trigger_that_reports_its_own_delay_moves_nothing() {
    let case = case();
    for variant in list(&case["trigger_variants"]) {
        let latency = small(&variant["latency"]);
        check(&case, &render(&case, latency, &even(128)));
        let built = Built::new(&case, latency);
        let plan = compile(&built.graph).unwrap();
        let pads = &plan.nodes[built.ids["control"] as usize].pads;
        assert_eq!(pads[2].get(), small(&variant["pad"]));
    }
}

#[test]
fn a_device_that_misreports_its_latency_by_one_frame_is_audible() {
    let case = case();
    let mut built = Built::new(&case, 0);
    let honest = small(&list(&case["nodes"])[5]["latency"]);
    built.devices[built.ids["arm_a"] as usize] =
        Box::new(move || Box::new(Lag::new(&[honest + 1])));
    let devices = || built.devices.iter().map(|device| device()).collect();
    let song = Song {
        pre_roll: 0,
        looping: None,
        beats_per_minute: 174,
    };
    let ran = Ran {
        heard: run(&built.graph, devices, &song, &even(128)),
        ids: built.ids,
    };
    let leaked: Vec<_> = ran.at("null").iter().map(|h| (h.frame, h.what)).collect();
    assert_eq!(
        leaked,
        [(48_270, What::Sample(-1.0)), (48_271, What::Sample(1.0))]
    );
}
