//! The window remembers the two selections on either side of an edit.
//! Only the actual edit goes into the song history. Clicking and dragging
//! to select never adds a step or makes the project dirty.

use std::collections::{HashMap, HashSet, VecDeque};

use project::{Edit, History, Hit, Id, Note, Placement, Project};
use studio::Command;

use crate::{Window, window::Showing};

type Placed = (usize, Placement);
/// The same note in the editor, its previews and the undo history: its clip and its
/// number there. One that is only being drawn has 0.
pub(crate) type NoteKey = (Id, u32);

/// A prepared audio edit belongs to one file, undo step and playback rate.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Revision {
    opened: u64,
    step: Option<Id>,
    pub(crate) rate: u32,
}

impl Window {
    pub(crate) fn revision(&self) -> Revision {
        Revision {
            opened: self.studio.opened(),
            step: self.studio.undo_step(),
            rate: self.studio.sample_rate(),
        }
    }
}

/// A window can have copied notes or linked clips. Copying one replaces
/// the other. Text fields still use the system clipboard.
#[derive(Default)]
pub(crate) enum Clipboard {
    #[default]
    Empty,
    Clips(
        Vec<crate::arrangement::Copied>,
        Option<Box<project::ClipLanes>>,
        bool,
    ),
    Notes(project::NoteClipboard),
}

enum Selection {
    Clips(Vec<Id>, Option<Id>),
    Notes(Vec<Id>, Vec<NoteKey>),
}

pub(crate) const fn key(hit: &Hit) -> NoteKey {
    (hit.clip, hit.note.number)
}

fn in_roll<'a>(open: &crate::notes::Open, project: &'a Project) -> HashMap<NoteKey, &'a Note> {
    // Each layer tells the map how many notes to make room for.
    let mut notes = HashMap::new();
    for clip in open.layers(project) {
        notes.extend(clip.notes.iter().map(|n| ((clip.id, n.number), n)));
    }
    notes
}

#[derive(Default)]
pub(crate) struct Changes {
    steps: VecDeque<(Id, Selection, Selection)>,
    bounce_focus: Option<Id>,
}

impl Changes {
    fn keep(&mut self, step: Id, before: Selection, after: Selection) {
        if self.steps.len() == History::STEPS {
            self.steps.pop_front();
        }
        self.steps.push_back((step, before, after));
    }
}

impl Window {
    /// The note list changes only with studio news. A meter redraw
    /// must never scan all the notes for each selected note.
    pub(crate) fn tidy_notes(&mut self) {
        let Some(open) = self.open.as_mut().or(self.behind.as_deref_mut()) else {
            return;
        };
        let end = open
            .layers(self.studio.project())
            .map(|clip| clip.length)
            .max()
            .unwrap_or_default();
        open.cursor = open.cursor.min(end);
        open.fit_if_requested(end, &self.studio);
        if open.timing.is_some() {
            // A change elsewhere can move a neighbour that limits a chord.
            // Do not apply a preview based on a different project.
            open.timing = None;
        }
        if open.selected.is_empty() {
            return;
        }
        let notes = in_roll(open, self.studio.project());
        // Something else can have made one shorter. It is still that note.
        open.selected.retain_mut(|hit| {
            let note = notes.get(&key(hit));
            if let Some(&note) = note.filter(|&&note| *note != hit.note) {
                hit.note.clone_from(note);
            }
            note.is_some()
        });
    }

    pub(crate) fn edit_placements(&mut self, remove: Vec<Placed>, add: Vec<Placed>) {
        if remove == add {
            return;
        }
        let resize = !add.is_empty()
            && remove
                .iter()
                .zip(&add)
                .any(|((_, a), (_, b))| a.length != b.length);
        let edit = Edit::Place { remove, add };
        if self.arranged.follows_clips && !resize {
            match self.studio.project().follow(edit) {
                Ok(plan) => self.edit_group(plan),
                Err(problem) => self.studio.report(problem.into()),
            }
        } else {
            self.edit_group(edit);
        }
    }

    pub(crate) fn edit_group(&mut self, edit: Edit) {
        // Follow an open editor across a change of source, also on undo.
        let selected = &self.arranged.selected;
        let follow = if matches!(edit, Edit::Independent(_))
            && let Some(open) = &self.open
            && open.sources.len() == 0
        {
            selected
                .iter()
                .find(|(_, p)| p.clip as usize == open.clip)
                .map(|(_, p)| p.id)
        } else {
            None
        };
        let clips = |placed: &[Placed]| {
            Selection::Clips(placed.iter().map(|(_, p)| p.id).collect(), follow)
        };
        let before = clips(selected);
        let after = match &edit {
            Edit::Phrase(replacement) if !replacement.keeps_selection() => {
                clips(replacement.after())
            }
            Edit::Slice(plan) => clips(plan.after()),
            Edit::Arrange(group) => clips(group.after()),
            Edit::Follow(group) => clips(group.after()),
            Edit::Place { add, .. } => clips(add),
            _ => clips(selected),
        };
        self.edit_and_select(edit, before, after);
    }

    pub(crate) fn edit_notes(&mut self, edit: Edit) {
        let Some(open) = &mut self.open else { return };
        open.held = None;
        open.typed.clear();
        let project = self.studio.project();
        let sources: Vec<_> = open.layers(project).map(|c| c.id).collect();
        let before = Selection::Notes(sources.clone(), open.selected.iter().map(key).collect());
        let keys = match &edit {
            Edit::Notes { clip, add, .. } => {
                let Some(source) = project.clips.get(*clip) else {
                    return;
                };
                // New ones count on from the highest number there.
                let numbers = source.numbers.saturating_add(1)..;
                numbers.zip(add).map(|(n, _)| (source.id, n)).collect()
            }
            Edit::Chord(group) => group.after().iter().map(key).collect(),
            _ => return,
        };
        self.edit_and_select(edit, before, Selection::Notes(sources, keys));
    }

    fn edit_and_select(&mut self, edit: Edit, before: Selection, after: Selection) {
        let was = self.studio.undo_step();
        self.act(Command::Edit(edit));
        if let Some(step) = self.studio.undo_step().filter(|&now| Some(now) != was) {
            self.selections.keep(step, before, after);
            self.restore_selection(step, true);
        }
    }

    /// See the selection before `tidy_clips` drops the old placements.
    /// Leave anything selected in the meantime where it is.
    pub(crate) fn follow_bounce(&mut self) {
        let Some(change) = self.studio.take_bounced() else {
            return;
        };
        let ids = |parts: &[Placed]| parts.iter().map(|(_, p)| p.id).collect::<Vec<_>>();
        let before = ids(&change.before);
        let after = ids(&change.after);
        if self.showing == Showing::Arrangement && before == ids(&self.arranged.selected) {
            self.arranged.selected = change.after;
            self.selections.bounce_focus = Some(change.step);
        }
        self.selections.keep(
            change.step,
            Selection::Clips(before, None),
            Selection::Clips(after, None),
        );
    }

    /// Only move keyboard focus if it was on a clip that just went
    /// away. Never scroll the song while it is playing.
    pub(crate) fn keep_bounce_focus(&mut self, tx: &mut rune::Tx) {
        let Some(step) = self.selections.bounce_focus.take() else {
            return;
        };
        if self.studio.undo_step() != Some(step) || self.showing != Showing::Arrangement {
            return;
        }
        let Some((_, Selection::Clips(before, _), _)) = self.selections.steps.back() else {
            return;
        };
        let Some(focus) = tx.focused() else { return };
        if before.iter().any(|id| focus == format!("placed-{id}"))
            && let Some((_, first)) = self.arranged.selected.first()
        {
            tx.focus(format!("placed-{}", first.id), true);
        }
    }

    /// Reading a file can take a while. Do not take the focus back
    /// from a different view or change a selection made meanwhile.
    pub(crate) fn show_added_clip(&mut self, tx: &mut rune::Tx) -> bool {
        let Some((step, placement)) = self.studio.take_added_clip() else {
            return false;
        };
        if self.showing != Showing::Arrangement
            || !self.arranged.selected.is_empty()
            || self.browser.open
            || self.sampler.is_some()
            || self.naming.is_on()
            || self.menu.is_some()
            || self.open.is_some()
        {
            return false;
        }
        self.selections.keep(
            step,
            Selection::Clips(vec![], None),
            Selection::Clips(vec![placement], None),
        );
        self.restore_selection(step, true);
        self.focus_on_group(tx);
        true
    }

    /// A step has an identity of its own even across saves and a new branch
    /// with the same name as an edit we have just undone.
    pub(crate) fn restore_selection(&mut self, step: Id, forward: bool) {
        if forward && self.studio.undo_step() != Some(step)
            || !forward && self.studio.redo_step() != Some(step)
        {
            return;
        }
        if !forward && self.arranged.revealed_scene == Some(step) {
            self.show_arrangement();
        }
        let Some((_, before, after)) = self
            .selections
            .steps
            .iter()
            .rev()
            .find(|(id, ..)| *id == step)
        else {
            return;
        };
        let project = self.studio.project();
        let selected = if forward { after } else { before };
        match selected {
            Selection::Clips(ids, follow) if self.showing == Showing::Arrangement => {
                self.arranged.selected = find_placements(project, ids);
                if let Some(open) = &mut self.open {
                    open.select(vec![]);
                }
                if let Some(id) = follow
                    && let Some(placed) = self.arranged.selected.iter().find(|(_, p)| p.id == *id)
                {
                    self.open_placement(*placed);
                }
            }
            Selection::Clips(..) => {}
            Selection::Notes(sources, keys) => {
                let Some(open) = self.open.as_mut().or(self.behind.as_deref_mut()) else {
                    return;
                };
                let visible: HashSet<_> = open.layers(project).map(|clip| clip.id).collect();
                if !sources.iter().any(|id| visible.contains(id)) {
                    return;
                }
                let notes = in_roll(open, project);
                let selected = keys
                    .iter()
                    .filter_map(|key| {
                        Some(Hit {
                            clip: key.0,
                            note: (*notes.get(key)?).clone(),
                        })
                    })
                    .collect();
                open.select(selected);
                self.arranged.selected.clear();
            }
        }
    }
}

/// Use the placements the edit left in the project. A later clip may have
/// cut an earlier one short or covered it completely.
pub(crate) fn find_placements(project: &Project, ids: &[Id]) -> Vec<Placed> {
    if ids.is_empty() {
        return vec![];
    }
    let wanted: HashSet<_> = ids.iter().copied().collect();
    let mut selected = HashMap::with_capacity(ids.len());
    for (index, track) in project.tracks.iter().enumerate() {
        for &placement in &track.placements {
            if wanted.contains(&placement.id) {
                selected.insert(placement.id, (index, placement));
            }
        }
    }
    ids.iter().filter_map(|id| selected.remove(id)).collect()
}
