//! Reuse a complete MIDI lane while keeping every clip mounted for
//! accessibility and keyboard navigation. A memo keeps its handlers too.
use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    hash::{DefaultHasher, Hash, Hasher},
};

use project::{Clip, Id, PartRef, Placement};
use rune::{Color, El};

use super::{Placed, block, caption::Captions, empty_lane, paper};
use crate::{Window, bars::Snap, drops, inputs, theme::Theme};

pub(super) const PREFIX: &str = "lane-";

/// Only the previous view is retained. One handle per referenced clip,
/// shared with its deferred thumbnails. No scan of distant notes.
#[derive(Default)]
pub(super) struct Last {
    size: (u32, u32),
    clips: HashMap<u32, (PartRef<Clip>, u64)>,
}

pub(super) struct Lanes<'a> {
    window: &'a Window,
    width: f32,
    theme: &'a Theme,
    paper: El,
    captions: Captions<'a>,
    selected: HashSet<Id>,
    before: Last,
    now: Last,
    grid: Option<u64>,
}

fn ink(c: Color) -> [u32; 4] {
    [c.r, c.g, c.b, c.a].map(f32::to_bits)
}

fn grid_version(window: &Window, size: (u32, u32)) -> u64 {
    let mut grid = DefaultHasher::new();
    (size, window.studio.opened()).hash(&mut grid);
    let snap = window.clip_snap();
    std::mem::discriminant(&snap).hash(&mut grid);
    if let Snap::Fixed(step) = snap {
        step.ratio().hash(&mut grid);
    }
    for change in window.studio.meters().changes() {
        (change.bar, change.meter.beats(), change.meter.unit()).hash(&mut grid);
    }
    grid.finish()
}

impl<'a> Lanes<'a> {
    pub(super) fn new(window: &'a Window, width: f32, theme: &'a Theme) -> Self {
        let arranged = &window.arranged;
        let size = (width.to_bits(), arranged.beat().to_bits());
        let before = arranged.drawn.take();
        // A changing scale invalidates every row. Avoid checking every
        // placement for reuse until the scale is steady again.
        let stable = before.as_ref().is_none_or(|last| last.size == size);
        Self {
            window,
            width,
            theme,
            paper: paper(window, width, theme),
            captions: Captions::new(theme),
            selected: arranged.selected.iter().map(|(_, p)| p.id).collect(),
            grid: stable.then(|| grid_version(window, size)),
            before: before.unwrap_or_default(),
            now: Last {
                size,
                ..Last::default()
            },
        }
    }

    /// Give an untouched clip its old version even if another track changed.
    /// A held part cannot be changed in place. Compare the live references,
    /// never a remembered address which the allocator could have recycled.
    fn revision(&mut self, index: u32) -> Option<u64> {
        match self.now.clips.entry(index) {
            Entry::Occupied(entry) => Some(entry.get().1),
            Entry::Vacant(entry) => {
                let clips = &self.window.studio.project().clips;
                let current = clips.get(index as usize)?;
                let same = self.before.clips.remove(&index).filter(|(held, _)| {
                    let previous: &Clip = held;
                    std::ptr::eq(previous, current)
                });
                let saved = if let Some(same) = same {
                    same
                } else {
                    (clips.hold(index as usize)?, self.window.studio.news())
                };
                Some(entry.insert(saved).1)
            }
        }
    }

    fn version(&mut self, index: usize, away: bool) -> Option<u64> {
        let grid = self.grid?;
        #[cfg(test)]
        super::reuse_checks::visited();
        let window = self.window;
        let project = window.studio.project();
        let placements = &project.tracks[index].placements;
        if placements.is_empty()
            || placements.iter().any(|p| {
                self.selected.contains(&p.id)
                    || project
                        .clips
                        .get(p.clip as usize)
                        .is_none_or(|clip| !clip.sounds.is_empty())
            })
        {
            return None;
        }
        let labels = &window.labels;
        let mut version = DefaultHasher::new();
        (
            grid,
            index,
            away,
            labels.tracks.get(index)?,
            labels.placement_tag(index),
        )
            .hash(&mut version);
        // Rune tracks dark mode and contrast. Mute, solo and routing can
        // also change the paint of a track that was not edited directly.
        let paint = window.paint(Some(index), self.theme);
        [paint.signal, paint.drawn, paint.idle, paint.over_idle]
            .map(ink)
            .hash(&mut version);
        // The drag and keyboard handlers capture the full placement and
        // the track index. An unchanged label alone is insufficient.
        for &Placement {
            id,
            clip,
            at,
            offset,
            length,
            continues,
            rolls,
        } in placements
        {
            (
                id,
                clip,
                at.ratio(),
                offset.ratio(),
                length.ratio(),
                continues,
                rolls,
                self.revision(clip)?,
                window.parts.uses(clip),
                window.sounding.contains(&id),
            )
                .hash(&mut version);
        }
        Some(version.finish())
    }

    pub(super) fn draw(&mut self, index: usize, away: bool, changed: &[Placed]) -> El {
        let (window, theme) = (self.window, self.theme);
        let track = &window.studio.project().tracks[index];
        let growing = inputs::growing(window, index, window.arranged.beat(), theme);
        let version = if changed.is_empty() && growing.is_none() && window.landing.is_none() {
            self.version(index, away)
        } else {
            None
        };
        let build = || {
            let lane = empty_lane(&self.paper, index, track.id, self.width);
            let mut lane = drops::on_lane(lane, window, index, theme);
            let still = track.placements.iter().map(|&p| (index, p));
            for placed in still.filter(|(_, p)| !self.selected.contains(&p.id)) {
                #[cfg(test)]
                super::reuse_checks::built();
                lane = lane.children(block(
                    window,
                    placed,
                    false,
                    away,
                    theme,
                    &mut self.captions,
                ));
            }
            for &placed in changed {
                lane = lane.children(block(window, placed, true, away, theme, &mut self.captions));
            }
            lane.children(growing)
        };
        match version {
            Some(version) => {
                rune::memo::memo_with_hash(format!("{PREFIX}{}", track.id), version, build)
            }
            None => build(),
        }
    }

    pub(super) fn finish(self) {
        self.window.arranged.drawn.set(Some(self.now));
    }
}

#[cfg(test)]
mod tests {
    use super::super::reuse_checks::fixture;

    #[test]
    fn a_lane_shares_only_its_two_clips_and_releases_both_on_view_change() {
        let mut screen = fixture();
        let previous = screen.state.arranged.drawn.take().unwrap();
        assert_eq!(previous.clips.len(), 128);
        screen.state.arranged.drawn.set(Some(previous));
        screen.state.show_launcher();
        assert!(screen.state.arranged.drawn.take().is_none());
    }
}
