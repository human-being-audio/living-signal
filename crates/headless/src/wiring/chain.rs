//! Number the whole graph before connecting a sidechain. Devices are
//! addressed in song order, nodes in processing order. An instrument
//! rack opens before its children and sums after them. An effect rack
//! needs only a join.

use std::ops::Range;

use project::{Layout, Track, racks::NOTES};
use timing::{NodeId, Port};

use super::{Made, number, output};

pub(super) enum Step {
    /// Bring in sound once, between the instrument and the effects.
    Gather(Option<Port>),
    Put {
        at: usize,
        hears: Vec<Port>,
        keys: bool,
        extra: usize,
    },
    Join {
        at: usize,
        hears: Vec<Port>,
        notes: bool,
    },
}

pub(super) struct Chain {
    pub places: Vec<u32>,
    pub paths: usize,
    pub steps: Vec<Step>,
    pub after_instrument: u32,
    pub gather: bool,
    pub end: u32,
}

struct Plan<'a> {
    track: &'a Track,
    made: &'a [Made],
    layout: &'a Layout,
    chain: Chain,
}

impl Chain {
    pub(super) fn of(
        track: &Track,
        made: &[Made],
        layout: &Layout,
        start: u32,
        brought: bool,
    ) -> Self {
        let after = layout.after_instrument;
        let chain = Self {
            places: vec![0; made.len()],
            paths: layout.paths,
            steps: vec![],
            after_instrument: start,
            gather: brought || after == 0,
            end: start,
        };
        let mut plan = Plan {
            track,
            made,
            layout,
            chain,
        };
        let mut before = plan.through(0..after, None);
        plan.chain.after_instrument = plan.chain.end;
        if plan.chain.gather {
            plan.chain.steps.push(Step::Gather(before));
            before = Some(output(plan.chain.end));
            plan.chain.end += 1;
        }
        plan.through(after..made.len(), before);
        plan.chain
    }
}

impl Plan<'_> {
    fn through(&mut self, range: Range<usize>, mut before: Option<Port>) -> Option<Port> {
        for at in self.layout.children(range) {
            let section = &self.layout.devices[at];
            let notes = self.track.devices[at].kind == NOTES;
            let keys = notes || section.instrument;
            if section.chains.is_empty() {
                let hears = before.into_iter().collect();
                before = Some(self.put(at, hears, keys && before.is_some(), 0));
                continue;
            }
            let split = keys.then(|| {
                self.put(
                    at,
                    before.into_iter().collect(),
                    before.is_some(),
                    section.chains.len() - 1,
                )
            });
            let mut hears = Vec::with_capacity(section.chains.len());
            for (slot, range) in section.chains.iter().enumerate() {
                let input = split
                    .map(|port| Port {
                        output: number(slot),
                        ..port
                    })
                    .or(before);
                hears.extend(self.through(range.clone(), input));
            }
            if keys {
                self.chain.steps.push(Step::Join { at, hears, notes });
                before = Some(output(self.chain.end));
                self.chain.end += 1;
            } else {
                before = Some(self.put(at, hears, false, 0));
            }
        }
        before
    }

    fn put(&mut self, at: usize, hears: Vec<Port>, keys: bool, extra: usize) -> Port {
        self.chain.places[at] = self.chain.end;
        self.chain.steps.push(Step::Put {
            at,
            hears,
            keys,
            extra,
        });
        self.chain.end += self.made[at].nodes();
        Port {
            node: NodeId::new(self.chain.end - 1),
            output: 0,
        }
    }
}
