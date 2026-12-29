//! Recheck every source on the file worker. A cached view that
//! still plays after a file is replaced cannot vouch for that file.

use std::path::Path;

use super::{Checked, Disk, Offline, Reading, Sound, Source, shape};

impl Offline {
    pub(crate) fn for_rack(&self, file: &project::Sound) -> Result<Sound, &'static str> {
        let source = self.files.get(&file.hash).ok_or("the sample is missing")?;
        self.verified(file, source.places.clone(), file.rate)
            .map_err(|_| "could not verify the original recording for the sample")
    }

    pub(crate) fn read_rack_sample(
        &self,
        file: &project::Sound,
        path: &Path,
        rate: u32,
    ) -> Result<Sound, String> {
        self.verified(file, vec![path.to_owned()], rate)
    }

    fn verified(
        &self,
        file: &project::Sound,
        places: Vec<std::path::PathBuf>,
        rate: u32,
    ) -> Result<Sound, String> {
        let disk = Disk {
            checked: Checked::default(),
            pages: self.pages.clone(),
        };
        let source = Source {
            ready: None,
            places,
        };
        let wanted = Some(shape(file));
        let checked = source.load(&file.hash, rate, wanted, &disk, &self.originals)?;
        match checked.reading(wanted) {
            Reading::Ready(view) => Ok(view.clone()),
            Reading::Missing(why) => Err(why.clone()),
            Reading::Begun => Err("the original recording is missing".into()),
        }
    }
}
