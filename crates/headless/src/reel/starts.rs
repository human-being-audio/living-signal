//! Prospective launches have no voice to ask the disk for their
//! samples yet. Predict their opening cues using the song's own clock.

mod requests;

use std::collections::{BTreeMap, HashSet};

use model::{Action, ClipId, Placement, Scene, Song};
use sound::Pages;
use timing::{Grid, Loop, Occurrence, Quarters, RenderFrame, Route};

use super::{FindSound, Groove, Source};
use crate::Player;
use requests::Requests;

#[derive(Debug)]
struct Row {
    /// A stop can hold a whole row back, even on a track with no files.
    affected: Vec<usize>,
    slots: Vec<(usize, ClipId)>,
}

#[derive(Clone, Copy, Debug)]
struct Bar {
    open: Occurrence,
    at: Occurrence,
    beat: Quarters,
}

/// What to keep on the file worker's list for a song. Rebuild on an
/// edit, even one that doesn't need new devices. Never used by audio.
#[derive(Debug)]
pub struct LaunchPages {
    pages: Pages,
    files: BTreeMap<Source, Groove>,
    clips: HashSet<ClipId>,
    rows: Vec<Row>,
    // Each sliced reading has its own first sample, independent of
    // the frame the player chooses. Compute its requests once per edit.
    pads: requests::Starts,
    /// Resolve the Arrangement once per edit, never once per bar.
    arranged: Vec<requests::Request>,
    next: Vec<Bar>,
}

impl LaunchPages {
    /// Keep handles even for clips that have lost their last slot.
    /// A queued launch can still need them. Only a placement, pad,
    /// slot or actual launch below asks for pages.
    #[must_use]
    pub fn new(
        pages: &Pages,
        song: &Song,
        scenes: &[Scene],
        pads: &project::Pads,
        find: &FindSound<'_>,
    ) -> Self {
        let mut files = BTreeMap::new();
        let mut clips = HashSet::new();
        for (clip, index) in song.clips().iter().zip(0..) {
            let mut add = |key: Source| {
                if let std::collections::btree_map::Entry::Vacant(entry) = files.entry(key) {
                    let Some(groove) = find(key.0).and_then(|file| Groove::of(&file, key.1)) else {
                        return;
                    };
                    entry.insert(groove);
                }
                clips.insert(ClipId::new(index));
            };
            for cut in clip.cuts() {
                add((cut.sound, cut.window()));
                if let Some(old) = &cut.crossfade {
                    add((old.sound, old.window));
                }
            }
        }
        let mut pad_clips: Vec<_> = pads.clips().collect();
        pad_clips.sort_unstable_by_key(|id| id.get());
        pad_clips.dedup();
        let row = |scene: &Scene| {
            let actions = scene.0.iter().enumerate().take(song.track_count());
            let slots: Vec<_> = actions
                .clone()
                .filter_map(|(track, action)| match *action {
                    Action::Launch(id) if clips.contains(&id) => Some((track, id)),
                    _ => None,
                })
                .collect();
            if slots.is_empty() {
                return None;
            }
            let affected = actions.filter(|(_, action)| **action != Action::Leave);
            Some(Row {
                slots,
                affected: affected.map(|(track, _)| track).collect(),
            })
        };
        let rows = scenes.iter().filter_map(row).collect();
        let route = Route::straight(song.tempo().clone());
        let mut heads = Requests::new(&files, pages, song, &route);
        for id in pad_clips {
            if clips.contains(&id) {
                heads.launch(id, Quarters::ZERO);
            }
        }
        let pads = heads.split();
        let mut starts = Requests::new(&files, pages, song, &route);
        for track in 0..song.track_count() {
            for placed in song.track(track) {
                if clips.contains(&placed.clip) {
                    starts.placed(placed);
                }
            }
        }
        let arranged = starts.into_starts();
        Self {
            arranged,
            pages: pages.clone(),
            files,
            clips,
            rows,
            pads,
            next: vec![],
        }
    }

    /// Before play, a launch can still make the first bar at the start marker.
    pub fn at_rest(&mut self, song: &Song, start: Quarters, looping: Option<Loop>) {
        self.next.clear();
        if self.files.is_empty() {
            self.pages.keep([]);
            return;
        }
        if let (Ok(route), Ok(first)) = (
            Route::new(song.tempo().clone(), looping),
            song.tempo().frame_at(start),
        ) {
            self.update(song, &route, |_| Occurrence::new(first.get()), None);
        }
    }

    /// Reconsider a change to the loop, even if the next bar has not moved.
    pub fn changed(&mut self) {
        self.next.clear();
    }

    /// Call after handing over the next part of the song. Until a
    /// track crosses a bar this only compares frame numbers.
    pub fn playing(&mut self, player: &Player) {
        if player.is_at_rest() || (self.rows.is_empty() && !self.next.is_empty()) {
            return;
        }
        let Ok(heard) = player.heard() else { return };
        let now = heard.max(player.from());
        let open = |track| now.max(player.open_for_launch(track));
        if self.next.len() == player.song().track_count()
            && self
                .next
                .iter()
                .enumerate()
                .all(|(track, next)| (next.open..=next.at).contains(&open(track)))
        {
            return;
        }
        self.update(
            player.song(),
            player.performance().route(),
            open,
            Some((player, heard)),
        );
    }

    fn update(
        &mut self,
        song: &Song,
        route: &Route,
        open: impl Fn(usize) -> Occurrence,
        live: Option<(&Player, Occurrence)>,
    ) {
        let grid = Grid::bars(RenderFrame::new(0), route, song.meters());
        self.next.clear();
        for track in 0..song.track_count() {
            let open = open(track);
            let Ok((frame, beat)) = grid.at_or_after(RenderFrame::new(open.get())) else {
                self.next.clear();
                return;
            };
            self.next.push(Bar {
                open,
                at: Occurrence::new(frame.get()),
                beat,
            });
        }
        let mut requests = Requests::new(&self.files, &self.pages, song, route);
        // Once a launch is handed over its slot is already aiming
        // at a later bar. Protect the queued one as well.
        if let Some((player, heard)) = live {
            for track in 0..song.track_count() {
                for next in player.performance().switches_after(track, heard) {
                    if let model::Source::Launcher(clip) = next.to
                        && self.clips.contains(&clip)
                    {
                        requests.launch(clip, next.at);
                    }
                }
            }
        }
        for row in &self.rows {
            let whole = row.affected.iter().map(|&i| self.next[i].beat).max();
            for &(track, clip) in &row.slots {
                let one = self.next[track].beat;
                requests.launch(clip, one);
                if let Some(later) = whole.filter(|&beat| beat != one) {
                    requests.launch(clip, later);
                }
            }
        }
        requests.keep(&self.pages, &self.pads, &self.arranged);
    }
}
