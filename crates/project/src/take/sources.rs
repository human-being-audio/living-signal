//! Sources of a take can outlive the edits that brought them in.

use std::collections::{HashMap, HashSet};

use crate::{Cut, Id, List, Part, Project, Recorded};

fn append<T: Part>(to: &mut List<T>, from: &List<T>, id: impl Fn(&T) -> Id) {
    let mut known: HashSet<_> = to.iter().map(&id).collect();
    for item in from {
        if known.insert(id(item)) {
            to.push(item.clone());
        }
    }
}

impl Project {
    /// Whether the files and beat maps of the earlier song are all still here.
    #[must_use]
    pub fn keeps_sources(&self, earlier: &Self) -> bool {
        super::covers(
            || self.sounds.iter().map(|s| s.id),
            || earlier.sounds.iter().map(|s| s.id),
        ) && super::covers(
            || self.maps.iter().map(|m| m.id),
            || earlier.maps.iter().map(|m| m.id),
        )
    }

    /// Keep the descriptions with a performance until its last pass has
    /// been written. An edit to an existing map still reaches its clips.
    pub fn include_sources(&mut self, earlier: &Self) {
        append(&mut self.sounds, &earlier.sounds, |s| s.id);
        append(&mut self.maps, &earlier.maps, |m| m.id);
    }

    /// The common clip prefix follows the current edits first.
    pub(super) fn follow_sources(&mut self, now: &Self) {
        let earlier = std::mem::replace(&mut self.sounds, now.sounds.clone());
        append(&mut self.sounds, &earlier, |s| s.id);
        let maps = std::mem::replace(&mut self.maps, now.maps.clone());
        append(&mut self.maps, &maps, |m| m.id);
    }

    /// A launch with a surviving identity follows its current clip.
    /// New clips can still need files from the version the take heard.
    ///
    /// # Errors
    /// Same as [`Self::try_with_recorded`]. A source that neither
    /// version knows prevents the whole Capture.
    pub fn capture_from(
        &self,
        earlier: &Self,
        take: &model::Song,
        recorded: &HashMap<u64, Recorded>,
    ) -> Result<Self, &'static str> {
        if std::ptr::eq(self, earlier) || self.keeps_sources(earlier) {
            return self.try_with_recorded(take, recorded);
        }
        let mut sources = self.clone();
        sources.include_sources(earlier);
        let mut written = sources.try_with_recorded(take, recorded)?;
        let added = written.clips.iter().skip(self.clips.len());
        let readings = added.flat_map(|c| &c.sounds).flat_map(Cut::readings);
        let mut files = HashSet::new();
        let mut maps = HashSet::new();
        for reading in readings {
            files.insert(reading.sound);
            maps.extend(reading.map);
        }
        // Preserve every current description, even for unavailable
        // devices. Of the extra ones keep only those actually used.
        let mut sounds = self.sounds.clone();
        for sound in written.sounds.iter().skip(self.sounds.len()) {
            if files.contains(&sound.id) {
                sounds.push(sound.clone());
            }
        }
        let mut clocks = self.maps.clone();
        for map in written.maps.iter().skip(self.maps.len()) {
            if maps.contains(&map.id) {
                clocks.push(map.clone());
            }
        }
        written.sounds = sounds;
        written.maps = clocks;
        Ok(written)
    }
}
