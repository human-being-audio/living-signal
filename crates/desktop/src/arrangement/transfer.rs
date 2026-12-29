//! A clipboard in this window. It refers to clips and tracks by their identities
//! so rearranging the song cannot change what a paste means.

use std::collections::HashMap;

use project::{Edit, Id, Placement};
use rune::Tx;

use super::Window;
use crate::selection::Clipboard;

pub(crate) struct Copied {
    track: Id,
    clip: Id,
    piece: Placement,
}

impl Window {
    fn transfer(&mut self, plan: Result<Edit, &'static str>) -> Option<Id> {
        match plan {
            Ok(edit) => {
                self.arranged.held = None;
                let before = self.studio.undo_step();
                self.edit_group(edit);
                self.studio.undo_step().filter(|&step| Some(step) != before)
            }
            Err(problem) => {
                self.studio.report(problem.into());
                None
            }
        }
    }

    pub(crate) fn place_at_start(&mut self, row: usize, track: Option<usize>, tx: &mut Tx) {
        let plan = self
            .studio
            .project()
            .arrange(row, track, self.studio.start());
        if let Some(step) = self.transfer(plan) {
            self.show_arrangement();
            self.restore_selection(step, true);
            self.focus_on_group(tx);
        }
    }

    pub(crate) fn focus_on_group(&self, tx: &mut Tx) {
        if let Some((_, first)) = self.arranged.selected.first() {
            let key = format!("placed-{}", first.id);
            tx.focus(key.clone(), true);
            tx.scroll_into_view(key);
        }
    }

    pub(super) fn change_sources(&mut self, plan: Result<Edit, &'static str>, tx: &mut Tx) {
        if self.transfer(plan).is_some() {
            self.focus_on_group(tx);
        }
    }

    pub(super) fn make_scene(&mut self, tx: &mut Tx) {
        let plan = self.studio.project().make_scene(&self.arranged.selected);
        if let Some(step) = self.transfer(plan) {
            self.show_launcher();
            self.edit();
            self.arranged.revealed_scene = Some(step);
            let row = self.studio.project().scenes.len() - 1;
            let key = format!("rename-{}", self.scene_id(row));
            tx.focus(key.clone(), true);
            tx.scroll_into_view(key);
        }
    }
}

const MISSING: &str = "A copied clip or track is missing. Restore it or copy again.";
const RANGE: &str = "The phrase does not fit at that beat.";

impl Window {
    pub(super) fn copy_clips(&mut self, cut: bool) {
        let selected = &self.arranged.selected;
        let (first, _) = super::edit::around(selected);
        let song = self.studio.project();
        let mut copied = Vec::with_capacity(selected.len());
        for &(track, mut piece) in selected {
            let Ok(at) = piece.at.minus(first) else {
                self.studio.report(RANGE.into());
                return;
            };
            piece.at = at;
            copied.push(Copied {
                track: song.tracks[track].id,
                clip: song.clips[piece.clip as usize].id,
                piece,
            });
        }
        let lanes = if self.arranged.follows_clips {
            match song.copy_lanes(selected) {
                Ok(lanes) => Some(Box::new(lanes)),
                Err(problem) => {
                    self.studio.report(problem.into());
                    return;
                }
            }
        } else {
            None
        };
        if cut {
            let before = self.studio.undo_step();
            self.change_clips(selected.clone(), vec![]);
            if self.studio.undo_step() == before {
                return;
            }
        }
        self.clipboard = Clipboard::Clips(copied, lanes, cut);
    }

    fn copied_at_start(&self) -> Result<Edit, &'static str> {
        let song = self.studio.project();
        let tracks: HashMap<_, _> = song
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| (t.id, i))
            .collect();
        let clips: HashMap<_, _> = song
            .clips
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id, i))
            .collect();
        let Clipboard::Clips(copied, lanes, cut) = &self.clipboard else {
            return Err(MISSING);
        };
        let mut group = Vec::with_capacity(copied.len());
        for copy in copied {
            let track = *tracks.get(&copy.track).ok_or(MISSING)?;
            let clip = *clips.get(&copy.clip).ok_or(MISSING)?;
            let mut place = copy.piece;
            place.clip = u32::try_from(clip).map_err(|_| MISSING)?;
            place.at = self.studio.start().plus(place.at).map_err(|_| RANGE)?;
            group.push((track, place));
        }
        if *cut {
            return song.paste_cut(
                group,
                lanes.as_deref().filter(|_| self.arranged.follows_clips),
            );
        }
        if self.arranged.follows_clips
            && let Some(lanes) = lanes
        {
            song.paste_lanes(group, lanes)
        } else {
            song.paste(group)
        }
    }

    pub(super) fn duplicate_clips(&mut self, tx: &mut Tx) {
        let project = self.studio.project();
        let mut edits = project.duplicate(&self.arranged.selected);
        if self.arranged.follows_clips {
            edits = edits.and_then(|edit| project.follow(edit));
        }
        if self.transfer(edits).is_some() {
            self.focus_on_group(tx);
        }
    }

    pub(super) fn paste_clips(&mut self, tx: &mut Tx) {
        if self.transfer(self.copied_at_start()).is_some() {
            if let Clipboard::Clips(_, _, cut) = &mut self.clipboard {
                *cut = false;
            }
            self.focus_on_group(tx);
        }
    }
}
