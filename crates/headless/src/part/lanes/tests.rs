//! Check a replacement graph before the shared device can mask
//! a wrong value by hearing the next turn or the other graph.
use engine::{Engine, Payload, Renderer};
use model::Performance;
use project::{
    Address, Control, Device, Layer, Macro, Project, Push, Settings, Step, Track, racks::INSTRUMENT,
};
use timing::{Occurrence, Quarters, RenderFrame};

use super::Later;
use crate::{
    Setup, build,
    part::{Beginning, Mixer, Part, ready},
    player::keeping::Keeps,
};

fn score() -> Project {
    let layer = Layer::new("Bass");
    let on = |kind| Device::new(kind, Settings::new()).inside(&layer);
    let mut late = on("lookahead");
    late.settings.insert("frames".into(), 6144.into());
    let voice = on("bass");
    let drive = on("drive");
    let mut knob = Macro::new("Dirt");
    knob.routes = vec![
        Push::new(voice.id, "cutoff", 0.0, 600.0),
        Push::new(drive.id, "drive", 0.0, 4.0),
    ];
    let control = Control {
        turns: Address::new(knob.id, "amount"),
        steps: [(0, 0.25), (9600, 0.5), (11520, 0.75), (16000, 1.0)]
            .map(|(at, v)| Step::new(Quarters::new(at, 24_000).expect("beat"), v))
            .to_vec(),
        ..Control::default()
    };
    let mut rack = Device::rack(INSTRUMENT, vec![layer]);
    rack.rack.as_mut().expect("rack").macros.push(knob);
    Project {
        speed: Quarters::whole(120),
        tracks: vec![Track {
            devices: vec![rack, voice, late, drive],
            ..Track::default()
        }]
        .into(),
        controls: vec![control],
        ..Project::default()
    }
}

#[test]
fn both_clocks_pick_up_the_last_turn_once_and_deliver_the_rest_in_order() {
    let project = score();
    let song = project.song(48_000).unwrap();
    let rig = build(&project, 48_000).unwrap().rig;
    let early = rig.controls[0].node;
    let late = rig.macros.also[0].node;
    let began = Beginning::of(&song, Setup::default()).unwrap();
    let mut kit = ready(&song, rig, &began).unwrap();
    let first = RenderFrame::new(15_520);
    kit.start.first = first;
    let mut played = Performance::new(&song);
    played
        .play_control(&song, 0, Occurrence::new(26_000))
        .unwrap();
    let performance = kit.entries.picked_up(&played, &song, first).unwrap();
    let engine = Renderer::new(kit.plan, kit.devices, &kit.start, kit.buffers).unwrap();
    let mut part = Part::<Box<dyn Engine>> {
        engine: Box::new(engine),
        performance,
        entries: kit.entries,
        mixer: Mixer::new(kit.strips, kit.levels),
        remotes: kit.remotes,
        keeps: Keeps::new(),
        slowest: None,
        owed: vec![],
        later: Later::new(first),
    };
    let mut through = |end| {
        let mut told = vec![];
        part.lanes(
            &song,
            &|entries, entry| entries.reached(RenderFrame::new(end), entry),
            &mut told,
        )
        .unwrap();
        told
    };
    let turn = |node, at, value| {
        (
            node,
            Occurrence::new(at),
            Payload::Set {
                setting: 256,
                value,
            },
            false,
        )
    };
    assert_eq!(
        through(16544),
        [
            turn(early, 15520, 0.75),
            turn(early, 16000, 1.0),
            turn(late, 9376, 0.25),
            turn(late, 9600, 0.5),
        ]
    );
    assert_eq!(through(17_664), []);
    assert_eq!(
        through(23000),
        [turn(late, 11520, 0.75), turn(late, 16000, 1.0)]
    );
    assert_eq!(through(24000), []);
}
