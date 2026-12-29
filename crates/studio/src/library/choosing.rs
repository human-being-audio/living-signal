//! A sampler draft can be abandoned without changing where the
//! song looks for sound. Only Apply admits the file to the library.

use std::path::PathBuf;

use super::{Checked, Disk, File, Library, Originals, Pick, Reading, Sound, Source, Staged, shape};

pub(crate) struct Import {
    pick: Pick,
    disk: Disk,
    originals: Originals,
    origin: Option<PathBuf>,
    ready: Option<Sound>,
}

pub(crate) struct Incoming {
    hash: String,
    origin: Option<PathBuf>,
    path: PathBuf,
    view: Sound,
    file: Option<File>,
}

impl Import {
    /// On the reader. A ready sound can keep its identity only after
    /// checking that the file being chosen still says the same thing.
    pub(crate) fn check(self, info: &project::Sound, rate: u32) -> Result<Incoming, String> {
        self.pick.check()?;
        let place = &self.pick.path;
        let same =
            |p: &std::path::Path| self.disk.checked.hash_of(p).as_deref().ok() == Some(&info.hash);
        let (file, view) = if let Some(view) = self.ready {
            if !same(place) {
                return Err("The file changed. Choose the sound again".into());
            }
            (None, view)
        } else {
            let wanted = Some(shape(info));
            let source = Source {
                ready: None,
                places: vec![place.clone()],
            };
            let loaded = source.load(&info.hash, rate, wanted, &self.disk, &self.originals)?;
            let view = match loaded.reading(wanted) {
                Reading::Ready(view) => view.clone(),
                Reading::Missing(why) => return Err(why.clone()),
                Reading::Begun => return Err("The original sound is missing".into()),
            };
            (Some(loaded), view)
        };
        // A second path to the same audio must not displace a take.
        let path = self
            .origin
            .as_ref()
            .filter(|old| *old == place || same(old))
            .unwrap_or(place)
            .clone();
        self.pick.check()?;
        Ok(Incoming {
            hash: info.hash.clone(),
            origin: self.origin,
            path,
            view,
            file,
        })
    }
}

impl Incoming {
    pub(crate) const fn view(&self) -> &Sound {
        &self.view
    }
}

impl<For: Send + 'static> Library<For> {
    pub(crate) fn sample_import(&self, file: &project::Sound, pick: Pick) -> Import {
        let ready = match self.reading_for(file, true) {
            Some(Reading::Ready(view)) if view.trouble().is_none() => Some(view.clone()),
            _ => None,
        };
        Import {
            pick,
            disk: Disk {
                checked: Checked::default(),
                pages: self.disk.pages.clone(),
            },
            originals: self.originals.clone(),
            origin: self.origins.get(&file.hash).cloned(),
            ready,
        }
    }

    pub(crate) fn stage_sample(&mut self, incoming: Incoming) -> Result<Staged, &'static str> {
        let Incoming {
            hash,
            origin,
            path,
            file,
            view,
        } = incoming;
        if self.origins.get(&hash) != origin.as_ref() || self.rate != view.rate() {
            return Err("The song changed. Try Apply again");
        }
        if file.is_none()
            && self
                .known
                .get(&hash)
                .and_then(File::snapshot)
                .is_none_or(|(current, _)| current.id() != view.id())
        {
            return Err("The sound changed. Try Apply again");
        }
        let replaced = file.is_some();
        let prior = file.and_then(|next| self.known.insert(hash.clone(), next));
        self.origins.insert(hash.clone(), path);
        Ok(Staged {
            hash,
            origin,
            file: prior,
            replaced,
        })
    }
}
