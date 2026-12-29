//! Build the same graph for the stage and for an export.
//! Only the export worker may read a file here.
use std::collections::{BTreeMap, HashMap};

use headless::{Built, FindSound, Monitor, SessionError, build_ready};
use project::Project;
use timing::Quarters;

use super::{Rack, Studio};
use crate::{Reading, problems::About};

impl Studio {
    /// A recording can be intact as a clip but too loud, damaged
    /// inside the selection or unavailable at the requested pitch.
    pub(super) fn say_samples(&mut self) {
        let failed = |&(track, slot): &(usize, usize)| {
            let device = self.project().strip(track)?.devices.get(slot)?;
            let r = device.reading.as_deref()?;
            let file = self.project().sound(r.sound)?;
            if matches!(self.reading_for(file.id, true), Some(Reading::Ready(_))) {
                Some(file.name.clone())
            } else {
                None
            }
        };
        let names: Vec<_> = if self.library.is_reading() {
            vec![]
        } else {
            self.missing.iter().filter_map(failed).collect()
        };
        if names.is_empty() {
            self.problems.forget_of(About::Sounds, "sampler");
        } else {
            let words = super::files::some_of("Sampler could not prepare", &names);
            self.problems.say_of(About::Sounds, "sampler", words);
        }
    }

    pub(super) fn description(&self, rate: u32) -> Result<Built, String> {
        let p = self.project();
        if p.samples().next().is_none() {
            return built(p, rate, None, (&*self.rack, &|_| None));
        }
        for_stage(
            p,
            rate,
            None,
            (&*self.rack, &self.library.finder(p)),
            &BTreeMap::new(),
            &|r| self.library.sample(r),
        )
    }
}

/// The devices of a project, or which track can't be played and why. They have room
/// for the slowest tempo of the song, and for this one.
pub(crate) fn built(
    project: &Project,
    rate: u32,
    slowest: Option<Quarters>,
    (rack, sounds): (&dyn Rack, &FindSound<'_>),
) -> Result<Built, String> {
    for_stage(
        project,
        rate,
        slowest,
        (rack, sounds),
        &BTreeMap::new(),
        &|request| request.prepare().ok(),
    )
}

pub(super) fn for_stage(
    project: &Project,
    rate: u32,
    slowest: Option<Quarters>,
    (rack, sounds): (&dyn Rack, &FindSound<'_>),
    monitors: &BTreeMap<u64, Monitor>,
    ready: &headless::sampler::Ready<'_>,
) -> Result<Built, String> {
    let plugins = project.plugins().into_iter();
    let plugins = plugins.map(|plugin| ((plugin.track, plugin.device), plugin.number));
    let plugins: HashMap<_, _> = plugins.collect();
    let find = |track, device| rack.find(*plugins.get(&(track, device))?);
    let built =
        build_ready(project, rate, slowest, (&find, sounds), monitors, ready).map_err(|bad| {
            let track = project.strip(bad.track);
            let name = track.map_or("", |track| track.name.as_str());
            format!("{name}: {}", bad.reason)
        })?;
    built.rig.check().map_err(|why| match why {
        SessionError::Compile(_) => "Tracks can't listen to each other in a circle".into(),
        other => other.to_string(),
    })?;
    Ok(built)
}
