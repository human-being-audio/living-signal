//! Print one source at a time. No file belongs to the song until
//! the whole selection can be replaced and the edit can play.

use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, atomic::Ordering},
};

use project::{Bounce, BounceSource, Id, Placement, Project};

use super::record::{Draft, Record};
use super::{Helpers, Job, Offline, Prepared, Progress, Rack, Wanted, helpers};

pub(crate) type Printing = Job<Bounced>;

pub(crate) struct Bounced {
    pub(crate) project: Project,
    pub(crate) selected: Vec<(usize, Placement)>,
    pub(crate) records: BTreeMap<String, Record>,
}

impl Printing {
    pub(crate) fn bounce(
        plan: Bounce,
        rate: u32,
        ((mut rack, mut wanted), sounds): ((Box<dyn Rack + Send>, Vec<Wanted>), Offline),
        folder: PathBuf,
        files: Option<Arc<Mutex<()>>>,
    ) -> Self {
        Self::start(move |progress| {
            let included: BTreeSet<_> = plan.plugins().collect();
            wanted.retain(|device| included.contains(&device.number));
            rack.run(wanted);
            drop(files.as_deref().map(Mutex::lock));
            if progress.is_stopped() {
                return Ok(None);
            }
            let crew = helpers();
            let sources = plan.sources();
            let count = sources.len();
            let mut printed = Vec::with_capacity(count);
            let mut records = BTreeMap::new();
            for (index, source) in sources.enumerate() {
                let run = Run {
                    rate,
                    progress,
                    crew: &crew,
                    index,
                    count,
                };
                let record = run.print(source?, (&mut *rack, &sounds), &folder)?;
                let Some(record) = record else {
                    return Ok(None);
                };
                printed.push(record.about.clone());
                records.entry(record.about.hash.clone()).or_insert(record);
            }
            let (project, selected) = plan.finish(&printed)?;
            Ok(Some(Bounced {
                project,
                selected,
                records,
            }))
        })
    }
}

struct Run<'a> {
    rate: u32,
    progress: &'a Progress,
    crew: &'a Helpers,
    index: usize,
    count: usize,
}

impl Run<'_> {
    fn print(
        &self,
        source: BounceSource,
        (rack, sounds): (&mut dyn Rack, &Offline),
        folder: &Path,
    ) -> Result<Option<Record>, String> {
        // A stereo frame takes eight bytes. Refuse an impossible
        // recording before spending hours rendering it.
        if source.end - source.first > u64::from((u32::MAX - super::HEADER) / 8) {
            return Err("The clip is too long for a WAV file".into());
        }
        let rate = self.rate;
        let project = &source.project;
        let Some(mut ready) = Prepared::new(project, rate, (rack, sounds), self.progress)? else {
            return Ok(None);
        };
        if !ready.without.is_empty() {
            return Err(format!("Missing {}", ready.without.join(", ")));
        }
        if let Some(&(track, device)) = ready.built.missing.first() {
            return Err(format!("Missing {}", ready.built.names[track][device].0));
        }
        ready.built.rig.stems.clear();
        let failed = |error: io::Error| error.to_string();
        let path = folder.join(format!("{:016x}.wav", Id::new().get()));
        let (draft, mut wave) = Draft::new(path, rate).map_err(failed)?;
        let mut through = 0_u64;
        let rendered = ready.play(source.until, self.crew, self.progress, |_, block| {
            let skip = source.first.saturating_sub(through);
            through = through.saturating_add(block.len() as u64);
            self.report(through, source.end);
            let skip = usize::try_from(skip).unwrap_or(usize::MAX);
            wave.write(block.get(skip..).unwrap_or_default())
        })?;
        let Some(rendered) = rendered else {
            return Ok(None);
        };
        if rendered.rings_on {
            return Err("The instrument is still sounding after 30 seconds".into());
        }
        if rendered.run_up != 0 || (rendered.frames as u64) < source.end {
            return Err("The recording did not start or end in time".into());
        }
        let frames = (rendered.frames as u64) - source.first;
        wave.finish(usize::try_from(frames).map_err(|e| e.to_string())?)
            .map_err(failed)?;
        if self.progress.is_stopped() {
            return Ok(None);
        }
        let (checked, view) = sounds.recording(&draft.path, rate)?;
        if (checked.rate, checked.frames, checked.channels) != (rate, frames, 2) {
            return Err("The recording changed while it was being checked".into());
        }
        let label = source.name.replace(['/', '\\'], "_");
        let title = format!("{label}.wav");
        let mut about = project::Sound::new(Path::new(&title), checked.hash, (rate, frames, 2));
        about.name = source.name;
        let existing = sounds.existing(&about.hash);
        Ok(Some(Record {
            view,
            about,
            existing,
            draft,
        }))
    }

    fn report(&self, through: u64, end: u64) {
        let in_track = through
            .saturating_mul(100)
            .checked_div(end)
            .unwrap_or_default();
        let so_far = self.index as u64 * 100 + in_track.min(100);
        let percent = u32::try_from(so_far / self.count as u64).unwrap_or(100);
        self.progress
            .done
            .fetch_max(percent.min(99), Ordering::Relaxed);
    }
}
