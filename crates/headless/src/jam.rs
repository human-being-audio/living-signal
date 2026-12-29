use std::sync::Arc;

use engine::Processor;
use timing::{Graph, NodeId, Nudge};

use crate::{
    Instrument, Levels, Rig, Tape, Turned,
    build::CLIPPER,
    devices::{Bass, Clipper, Ducker, Kick, Lookahead, Meters, Speakers, Sum},
    drive::{self, Drive},
    rig::{add, output},
    synced::{Echo, Gate},
};

/// The chain from `docs/PRODUCT.md`: a kick, and a bass that goes through a drive
/// and 128 ms of lookahead into a beat-synced gate, ducked by the kick. Its one
/// control switches the drive's oversampling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Jam {
    /// How many frames later than the song each track plays.
    pub nudges: [i32; 2],
    /// The spectral device, which looks 4,096 frames ahead.
    pub spectral: bool,
    /// An echo after the gate, this many frames long.
    pub echo: Option<u32>,
}

impl Default for Jam {
    fn default() -> Self {
        Self {
            nudges: [0; 2],
            spectral: true,
            echo: None,
        }
    }
}

/// The whole chain, with each track nudged by some frames.
#[must_use]
pub fn jam(nudges: [i32; 2]) -> Rig {
    Jam {
        nudges,
        ..Jam::default()
    }
    .rig()
}

impl Jam {
    #[must_use]
    pub fn rig(self) -> Rig {
        let mut graph = Graph::default();
        let mut devices: Vec<Box<dyn Processor>> = vec![];
        let mut add = |nudge, hears: &[u32], latency, device: Box<dyn Processor>| {
            add(&mut graph, &mut devices, nudge, hears, (latency, device))
        };
        let tape = Tape::default();
        let levels = Arc::new(Levels::new(1, std::iter::empty()));
        let still = Nudge::default();
        let [on_kick, on_bass] = self.nudges.map(Nudge::new);

        let kick = add(on_kick, &[], Some(0), Box::<Kick>::default());
        let bass = add(on_bass, &[], Some(0), Box::<Bass>::default());
        let drive = add(
            on_bass,
            &[bass],
            Some(drive::LATENCY),
            Box::<Drive>::default(),
        );
        let equalizer = add(
            on_bass,
            &[drive],
            Some(2_048),
            Box::new(Lookahead::new(2_048)),
        );
        let mut before = equalizer;
        if self.spectral {
            before = add(
                on_bass,
                &[equalizer],
                Some(4_096),
                Box::new(Lookahead::new(4_096)),
            );
        }
        let mut gate = add(on_bass, &[before], Some(0), Box::<Gate>::default());
        if let Some(frames) = self.echo {
            gate = add(on_bass, &[gate], Some(0), Box::new(Echo::lasting(frames)));
        }
        let ducker = add(on_bass, &[gate, kick], Some(0), Box::<Ducker>::default());
        let sum = add(still, &[ducker, kick], Some(0), Box::new(Sum));
        let clipper = Box::new(Clipper::new(CLIPPER));
        let master = add(still, &[sum], Some(CLIPPER), clipper);
        let speakers = Speakers {
            tape: tape.clone(),
            meters: Some(Meters::new(Arc::clone(&levels), 1)),
        };
        let speakers = add(still, &[master], None, Box::new(speakers));

        Rig {
            graph,
            devices,
            receivers: std::collections::HashMap::new(),
            delays: std::collections::HashMap::new(),
            paths: std::collections::HashMap::new(),
            splits: std::collections::HashMap::new(),
            reels: vec![],
            launches: crate::launches::Launches::default(),
            outlets: vec![],
            tracks: (0..)
                .zip([kick, bass])
                .map(|(track, node)| Instrument {
                    track,
                    node: NodeId::new(node),
                })
                .collect(),
            controls: vec![Turned {
                control: 0,
                node: NodeId::new(drive),
                setting: 0,
            }],
            stems: [kick, ducker].map(output).to_vec(),
            strips: vec![],
            macros: crate::macros::Bindings::default(),
            free: crate::bases::Free::default(),
            levels,
            remotes: vec![],
            owns: vec![],
            slowest: None,
            speakers: NodeId::new(speakers),
            tape,
        }
    }
}
