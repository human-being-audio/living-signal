//! The window counts tracks, scenes, clips and controls. When some come or go, whatever
//! it knows by a number follows the part that it was about.

use std::collections::HashSet;

use project::{Id, Named, Placement, Project, Track};

use crate::{Window, window::Menu};

/// The ids of all the parts of a song, in order.
#[derive(Default, PartialEq)]
pub(crate) struct Parts {
    opened: u64,
    /// The mix comes after the last track.
    tracks: Vec<Id>,
    scenes: Vec<Id>,
    clips: Vec<Id>,
    uses: Vec<usize>,
    linked_maps: HashSet<usize>,
    controls: Vec<Id>,
    unordered: HashSet<Id>,
}

impl Parts {
    pub(crate) fn of(project: &Project, opened: u64) -> Self {
        Self {
            opened,
            uses: project.clip_uses(),
            linked_maps: project.clips_sharing_maps(),
            tracks: project.strips().map(|track| track.id).collect(),
            scenes: project.scenes.iter().map(|scene| scene.id).collect(),
            clips: project.clips.iter().map(|clip| clip.id).collect(),
            controls: project.controls.iter().map(|control| control.id).collect(),
            unordered: project
                .tracks
                .iter()
                .filter(|track| !track.placements.is_sorted_by_key(|p| p.at))
                .map(|track| track.id)
                .collect(),
        }
    }

    pub(crate) fn shares_map(&self, index: u32) -> bool {
        self.linked_maps.contains(&(index as usize))
    }

    pub(crate) fn uses(&self, index: u32) -> usize {
        self.uses.get(index as usize).copied().unwrap_or(0)
    }

    /// The last start before a boundary. Files can list placements in
    /// any order. The normal path still takes a binary search per track.
    pub(crate) fn last_before<'a>(
        &self,
        track: &'a Track,
        before: impl Fn(&Placement) -> bool,
    ) -> Option<&'a Placement> {
        let placed = &track.placements;
        if self.unordered.contains(&track.id) {
            return placed.iter().filter(|p| before(p)).max_by_key(|p| p.at);
        }
        placed.get(placed.partition_point(before).checked_sub(1)?)
    }
}

/// Where a part is now that was somewhere else. `None` if it is gone.
fn moved(before: &[Id], after: &[Id], at: usize) -> Option<usize> {
    let id = before.get(at)?;
    after.iter().position(|other| other == id)
}

/// Everything on screen that belongs to a part has a key with its id in it. A number
/// would be another's as soon as something goes, and the focus would jump.
impl Window {
    /// The mix comes after the last track.
    pub(crate) fn track_id(&self, at: usize) -> Id {
        let track = self.studio.project().strip(at);
        track.map_or(Id::NOBODY, |track| track.id)
    }

    pub(crate) fn scene_id(&self, at: usize) -> Id {
        let scene = self.studio.project().scenes.get(at);
        scene.map_or(Id::NOBODY, |scene| scene.id)
    }

    pub(crate) fn control_id(&self, at: usize) -> Id {
        let control = self.studio.project().controls.get(at);
        control.map_or(Id::NOBODY, |control| control.id)
    }

    pub(crate) fn named_id(&self, what: Named) -> Id {
        match what {
            Named::Track(at) => self.track_id(at),
            Named::Scene(at) => self.scene_id(at),
            Named::Clip(at) => {
                let clip = self.studio.project().clips.get(at);
                clip.map_or(Id::NOBODY, |clip| clip.id)
            }
        }
    }
}

impl Window {
    /// Go along with an edit, or with another song.
    pub(crate) fn follow(&mut self, before: &Parts, after: &Parts) {
        if before.opened != after.opened {
            if self.studio.project().can_begin_clip() {
                self.stage = crate::window::Stage::Play;
            }
            self.arranged = crate::arrangement::Arranged::default();
            self.routing = crate::grid::routing::Routing::default();
            (self.open, self.menu) = (None, None);
            self.behind = None;
            self.chain = None;
            self.layer = None;
            (self.turning, self.adjusting) = (None, None);
            // A copy can have all the same IDs. A move belongs to one open song.
            self.gestures.slot = None;
            self.clipboard = crate::selection::Clipboard::default();
            self.rack_result = None;
            self.groove = None;
            self.selections = crate::selection::Changes::default();
            self.naming = crate::naming::Naming::default();
        }
        if before.opened != after.opened || before.tracks != after.tracks {
            self.arranged.forget_rows();
        }
        // A placement can move without a track or a clip coming or going.
        let followed = self
            .open
            .as_mut()
            .or(self.behind.as_deref_mut())
            .and_then(|open| {
                let active = before.clips.get(open.clip).copied();
                let clip = open.sources.tidy(self.studio.project(), active)?;
                open.clip = clip;
                open.unseen = true;
                open.select(vec![]);
                Some(clip)
            });
        if before == after {
            return;
        }
        let track = |at| moved(&before.tracks, &after.tracks, at);
        let clip = |at| moved(&before.clips, &after.clips, at);
        let named = |what| match what {
            Named::Track(at) => track(at).map(Named::Track),
            Named::Scene(at) => moved(&before.scenes, &after.scenes, at).map(Named::Scene),
            Named::Clip(at) => clip(at).map(Named::Clip),
        };
        self.naming.follow(named);
        if let Some(open) = self.open.as_mut().or(self.behind.as_deref_mut()) {
            let other = || open.sources.ids().find_map(|id| open.sources.index(id));
            if let Some(clip) = followed.or_else(|| clip(open.clip)).or_else(other) {
                open.clip = clip;
            } else {
                (self.open, self.behind) = (None, None);
            }
        }
        if before.tracks != after.tracks {
            self.chain = self.chain.and_then(track);
            if self.chain.is_none() {
                self.layer = None;
                self.resume_clip();
            }
            self.menu = self.menu.and_then(|menu| match menu {
                Menu::Project | Menu::Automation(_) | Menu::Signature => Some(menu),
                Menu::Output(at) => track(at).map(Menu::Output),
                Menu::Input(at) => track(at).map(Menu::Input),
                Menu::Color(at) => track(at).map(Menu::Color),
                // The others are about a device that is shown.
                _ => self.chain.map(|_| menu),
            });
            self.arranged.follow(track);
            let was = |at| moved(&after.tracks, &before.tracks, at);
            self.meters.follow((0..after.tracks.len()).map(was));
        }
        if before.tracks != after.tracks || before.controls != after.controls {
            self.arranged.pulled = None;
            self.follow_fader(track, |at| moved(&before.controls, &after.controls, at));
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Window, jam};
    use project::{Id, Placement};
    use studio::{Command, Rehearsal, Studio};
    use timing::Quarters;

    #[test]
    fn a_song_can_list_the_clip_that_is_playing_after_one_in_the_future() {
        let mut song = jam();
        let pieces = &mut song.tracks[0].placements;
        *pieces = [0, 16, 8]
            .map(|at| Placement {
                at: Quarters::whole(at),
                length: Quarters::whole(4),
                id: Id::new(),
                ..Placement::default()
            })
            .to_vec();
        let sounding = pieces[2].id;
        let room = Rehearsal::default();
        let mut window = Window::new(Studio::new(song, Box::new(room.clone())));
        window.act(Command::StartAt(Quarters::whole(8)));
        window.act(Command::Play);
        room.wait(8_192);
        window.look();
        assert!(window.studio.is_playing());
        assert!(window.sounding.contains(&sounding));
    }
}
