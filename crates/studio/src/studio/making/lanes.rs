//! Get the other passes once from the worker that makes the WAVs.
//! A recovered take has only their labels in memory.

use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use project::{Id, KeptTake, LanePlan};
use timing::TempoMap;

use super::{Chosen, Need, Studio};
use crate::{
    passes::own,
    takes::{Finished, Held},
};

pub(super) struct Others {
    take: Arc<Finished>,
    selected: u64,
    paths: BTreeMap<u64, PathBuf>,
    names: BTreeMap<Id, String>,
    clock: TempoMap,
}

impl Others {
    pub(super) fn for_take(studio: &Studio, chosen: Chosen, clock: &TempoMap) -> Option<Self> {
        if chosen.pass.is_some() {
            return None;
        }
        let take = studio.takes.get(chosen.take)?;
        if take.label.passes.len() < 2 || take.label.tapes.is_empty() {
            return None;
        }
        let selected = own(&take.label.passes)?;
        let tracks = studio.project().tracks.iter();
        let names = tracks.map(|t| (t.id, t.name.clone())).collect();
        let paths = take
            .label
            .tapes
            .iter()
            .filter_map(|t| {
                let path = studio.inputs.tapes.get(&t.get())?;
                Some((t.get(), path.clone()))
            })
            .collect();
        Some(Self {
            take: Arc::clone(take),
            selected,
            paths,
            names,
            clock: clock.clone(),
        })
    }

    pub(super) const fn selected(&self) -> u64 {
        self.selected
    }

    pub(super) fn plan(&self, needs: &mut BTreeMap<u64, Need>) -> Result<LanePlan, String> {
        let recovered;
        let label = &self.take.label;
        let passes = match &self.take.held {
            Held::Here(_) => &self.take.passes.all,
            Held::File(file) => {
                let kept = KeptTake {
                    label: label.clone(),
                    path: file.clone(),
                };
                recovered = kept.passes().map_err(|error| error.to_string())?;
                &recovered
            }
        };
        let numbers = label.passes.iter().map(|p| p.number);
        if !passes.iter().map(|p| p.number).eq(numbers) {
            return Err("The saved passes have changed".into());
        }
        let plan = LanePlan::prepare(passes, self.selected, &label.tapes, &self.clock)?;
        for (track, tape, part) in plan.intervals() {
            let tape = tape.get();
            let path = self
                .paths
                .get(&tape)
                .ok_or("A recording for one pass is missing")?;
            let need = needs.entry(tape).or_insert_with(|| Need {
                tape,
                path: path.clone(),
                part,
                name: self
                    .names
                    .get(&track)
                    .cloned()
                    .unwrap_or_else(|| "Recording".into()),
            });
            need.part.0 = need.part.0.min(part.0);
            need.part.1 = need.part.1.max(part.1);
        }
        Ok(plan)
    }
}
