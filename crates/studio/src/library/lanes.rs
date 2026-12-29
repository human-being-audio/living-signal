//! Extra source views for a short list of neighbouring passes.
//! Use the ordinary checked readers and the same page pool. A
//! pending view can become a playback request without starting over.

use std::{collections::BTreeSet, path::Path};

use project::{Id, Project};

use super::Library;

impl<For: Send + 'static> Library<For> {
    pub(crate) fn show_passes(
        &mut self,
        project: &Project,
        song: Option<&Path>,
        rate: u32,
        files: &[Id],
    ) {
        if files.is_empty() {
            for hash in std::mem::take(&mut self.lanes) {
                self.known.remove(&hash);
            }
            return;
        }
        self.set_rate(rate);
        let file = project.sound_index();
        let nearby: Vec<_> = files.iter().take(7).filter_map(|&id| file(id)).collect();
        let shown: BTreeSet<_> = nearby.iter().map(|s| s.hash.as_str()).collect();
        self.lanes.retain(|hash| {
            if shown.contains(hash.as_str()) {
                return true;
            }
            self.known.remove(hash);
            false
        });
        for source in nearby {
            if !self.known.contains_key(&source.hash) {
                self.lanes.insert(source.hash.clone());
                self.request(source, song, false);
            }
        }
    }
}
