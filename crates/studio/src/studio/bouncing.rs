//! An export writes files. A bounce also edits the current song.

use std::{collections::BTreeSet, path::PathBuf};

use project::{Id, Placement};

use super::{About, Export, Studio, inputs::Folder};
use crate::export::{Bounced, Printing, Records};

type Selected = Vec<(usize, Placement)>;

/// An asynchronous edit to follow in the window if it is still
/// looking at this selection and this undo step.
#[derive(Debug)]
pub struct BouncedSelection {
    pub before: Selected,
    pub after: Selected,
    pub step: Id,
}

pub(super) struct Bouncing {
    job: Printing,
    selected: Selected,
    edits: u64,
    rate: u32,
    instruments: BTreeSet<u64>,
}

impl Studio {
    pub(super) fn export_into(&mut self, into: PathBuf) {
        if self.project().end() <= timing::Quarters::ZERO {
            let why = "There is nothing on the Arrangement to export";
            self.problems.say(About::Exporting, why);
            return;
        }
        let (mut project, rate) = (self.project().clone(), self.venue.sample_rate());
        project.name = self.name();
        let (wanted, _) = self.for_render(rate);
        let rack = (self.rack.offline(), wanted);
        let sounds = self.library.offline(&project, self.path.as_deref());
        self.exported = None;
        self.problems.forget(About::Exporting);
        let files = self.venue.files();
        self.export = Some(Export::begin(project, rate, (rack, sounds), into, files));
    }

    pub(super) fn bounce(&mut self, selected: Selected) {
        if self.bouncing.is_some() {
            return;
        }
        self.problems.forget_of(About::Editing, "bounce");
        if let Err(why) = self.start_bounce(selected) {
            self.refuse_bounce(why);
        }
    }

    fn start_bounce(&mut self, selected: Selected) -> Result<(), &'static str> {
        let rate = self.sample_rate();
        let plan = self.project().bounce(&selected, rate)?;
        let instruments: BTreeSet<_> = plan.plugins().collect();
        let wanted = if instruments.is_empty() {
            Vec::new()
        } else {
            let (wanted, missing) = self.for_render(rate);
            if missing.iter().any(|id| instruments.contains(id)) {
                return Err("An instrument did not remember its settings");
            }
            wanted
        };
        if self.inputs.folder.is_none() {
            self.inputs.folder = Folder::passing();
        }
        let folder = self
            .inputs
            .folder
            .as_ref()
            .ok_or("There is nowhere to keep the recording")?;
        let folder = folder.path().to_owned();
        let rack = (self.rack.offline(), wanted);
        let sounds = self.library.offline(self.project(), self.path.as_deref());
        let job = Printing::bounce(plan, rate, (rack, sounds), folder, self.venue.files());
        self.bouncing = Some(Bouncing {
            job,
            selected,
            rate,
            instruments,
            edits: self.edits,
        });
        Ok(())
    }

    fn refuse_bounce(&mut self, why: &str) {
        let message = format!("Nothing was bounced. {why}");
        self.problems.say_of(About::Editing, "bounce", message);
    }

    pub(super) fn leave_bounce(&mut self) {
        if let Some(bounce) = self.bouncing.take() {
            bounce.job.abandon();
        }
    }

    pub(super) fn instrument_changed(&mut self, number: u64) {
        if self
            .bouncing
            .as_ref()
            .is_some_and(|b| b.instruments.contains(&number))
        {
            self.bouncing = None;
            self.refuse_bounce("The instrument changed");
        }
    }

    /// A completed render may already be waiting when Stop, Undo,
    /// another edit or a change of song comes in. Check before accepting it.
    pub(super) fn hear_bounce(&mut self) {
        let rate = self.sample_rate();
        let Some(bounce) = &mut self.bouncing else {
            return;
        };
        if self.edits != bounce.edits || rate != bounce.rate {
            self.bouncing = None;
            self.news += 1;
            self.refuse_bounce("The song or sample rate changed");
            return;
        }
        if bounce.job.has_moved() {
            self.news += 1;
        }
        let Some(result) = bounce.job.ended() else {
            return;
        };
        let Some(bounce) = self.bouncing.take() else {
            return;
        };
        self.news += 1;
        match result {
            Err(why) => self.refuse_bounce(&why),
            Ok(Some(done)) => self.replace_sources(done, bounce.selected),
            Ok(None) => {}
        }
    }

    fn replace_sources(&mut self, done: Bounced, before: Selected) {
        let Bounced {
            mut project,
            selected: after,
            mut records,
        } = done;
        // Save As can resolve file name collisions without making an edit.
        for (i, file) in self.project().sounds.iter().enumerate() {
            if project.sounds[i].file != file.file {
                project.sounds[i].file.clone_from(&file.file);
            }
        }
        if !self.with_records(&mut records, |studio| {
            studio.edit("Bounce in place", |song| *song = project);
        }) {
            return;
        }
        self.bounced = self.undo_step().map(|step| BouncedSelection {
            before,
            after,
            step,
        });
    }

    /// Arrange for a recall or bounce to be playable immediately.
    /// A refused edit leaves both the library and disk as they were.
    pub(super) fn with_records(
        &mut self,
        records: &mut Records,
        edit: impl FnOnce(&mut Self),
    ) -> bool {
        let mut staged = vec![];
        for record in records.values_mut() {
            let stage = self.library.stage(
                &record.about,
                record.view.clone(),
                record.path(),
                record.existing.as_deref(),
                self.path.as_deref(),
            );
            if let Some(entry) = stage {
                staged.push((record, entry));
            }
        }
        let version = self.edits;
        edit(self);
        if self.edits == version {
            for (_, entry) in staged {
                self.library.unstage(entry);
            }
            return false;
        }
        for (record, _) in staged {
            record.keep();
        }
        true
    }

    /// How far the bounce is, in percent.
    #[must_use]
    pub fn bouncing(&self) -> Option<u32> {
        self.bouncing.as_ref().map(|bounce| bounce.job.progress())
    }

    /// What the worker is doing, while there is one.
    #[must_use]
    pub fn bounce_progress(&self) -> Option<String> {
        let job = &self.bouncing.as_ref()?.job;
        Some(match job.waits_for() {
            Some(name) => format!("Waiting for {name}"),
            None => format!("Bouncing {}%", job.progress()),
        })
    }

    /// Follow the new placements once, only while still on this edit.
    pub fn take_bounced(&mut self) -> Option<BouncedSelection> {
        self.bounced
            .take()
            .filter(|change| Some(change.step) == self.undo_step())
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use std::{
        fs,
        time::{Duration, Instant},
    };

    use project::{Clip, Device, Note, Placement, Project, Settings, Track};
    use timing::Quarters;

    use super::*;
    use crate::{Command, Rehearsal};

    fn song() -> (Project, Placement) {
        let length = Quarters::whole(1);
        let piece = Placement {
            length,
            ..Placement::default()
        };
        let note = Note {
            length,
            key: 36,
            number: 1,
            ..Note::default()
        };
        let clip = Clip {
            length,
            notes: vec![note],
            numbers: 1,
            ..Clip::default()
        };
        let track = Track {
            placements: vec![piece],
            devices: vec![Device::new("kick", Settings::new())],
            ..Track::default()
        };
        (
            Project {
                clips: vec![clip].into(),
                tracks: vec![track].into(),
                ..Project::default()
            },
            piece,
        )
    }

    #[test]
    fn a_failed_write_leaves_the_song_and_history_alone() {
        let (project, piece) = song();
        let mut s = Studio::new(project.clone(), Box::new(Rehearsal::default()));
        let path = std::env::temp_dir().join(format!("no-folder-{}", Id::new()));
        fs::write(&path, b"not a directory").unwrap();
        s.inputs.folder = Some(Folder::Kept(path.clone()));
        s.act(Command::Bounce(vec![(0, piece)]));
        let start = Instant::now();
        while s.bouncing().is_some() {
            assert!(start.elapsed() < Duration::from_secs(30));
            s.look();
            std::thread::yield_now();
        }
        assert!(s.problem().unwrap().contains("Nothing was bounced"));
        assert_eq!(s.project(), &project);
        assert!(!s.is_unsaved());
        assert_eq!(s.undo_step(), None);
        assert!(s.library.origins().is_empty());
        assert_eq!(fs::read(&path).unwrap(), b"not a directory");
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn stopping_after_a_file_is_ready_still_discards_it() {
        let (project, piece) = song();
        let mut s = Studio::new(project.clone(), Box::new(Rehearsal::default()));
        s.act(Command::Bounce(vec![(0, piece)]));
        let start = Instant::now();
        let folder = s.inputs.folder.as_ref().unwrap().path().to_owned();
        // Do not poll the studio yet. A reply can be queued.
        let job = &s.bouncing.as_ref().unwrap().job;
        while job.progress() < 100 {
            assert!(start.elapsed() < Duration::from_secs(30));
            std::thread::yield_now();
        }
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        s.act(Command::StopBounce);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        s.look();
        assert_eq!(s.project(), &project);
        assert_eq!(s.undo_step(), None);
        assert_eq!(s.problem(), None);
    }
}
