use std::collections::VecDeque;

use crate::{Id, Project};

/// What went from one version to the next. Its id stays with the gesture
/// while undo and redo swap the two versions. It never goes into the song.
#[derive(Clone, Debug)]
struct Step {
    id: Id,
    name: String,
}

/// A project and the way back.
#[derive(Clone, Debug)]
pub struct History {
    now: Project,
    /// What was done, and the project before it.
    past: VecDeque<(Step, Project)>,
    /// What was undone, and the project after it.
    future: Vec<(Step, Project)>,
    /// The project as it is on disk.
    saved: Project,
}

impl History {
    /// How many steps are kept.
    pub const STEPS: usize = 200;

    #[must_use]
    pub fn new(mut project: Project) -> Self {
        project.number_all();
        Self {
            saved: project.clone(),
            now: project,
            past: VecDeque::new(),
            future: vec![],
        }
    }

    /// A project that is on no disk yet.
    #[must_use]
    pub fn never_saved(project: Project) -> Self {
        Self {
            saved: Project::default(),
            ..Self::new(project)
        }
    }

    #[must_use]
    pub const fn now(&self) -> &Project {
        &self.now
    }

    /// Make one edit, which is one step to undo however much it changes. An edit
    /// that changes nothing is no step.
    pub fn edit(&mut self, name: impl Into<String>, edit: impl FnOnce(&mut Project)) {
        let mut next = self.now.clone();
        edit(&mut next);
        if next == self.now {
            return;
        }
        let before = std::mem::replace(&mut self.now, next);
        self.step(name.into(), before);
    }

    /// Something was done that is not in the project, and that can be undone like an edit.
    /// Whoever did it knows by this step when to take it back.
    pub fn note(&mut self, name: impl Into<String>) -> Id {
        self.step(name.into(), self.now.clone())
    }

    fn step(&mut self, name: String, before: Project) -> Id {
        if self.past.len() == Self::STEPS {
            self.past.pop_front();
        }
        let step = Step {
            id: Id::new(),
            name,
        };
        let id = step.id;
        self.past.push_back((step, before));
        self.future.clear();
        id
    }

    /// An old track and a new one may never have existed together.
    /// Offer the same way back as after reopening a recovery record.
    /// Leave ordinary Undo alone if it can already restore the take.
    pub fn offer_take(&mut self, base: &Project, take: &model::Song) {
        self.offer(base, |p| p.check_take_destinations(take).is_ok());
    }

    /// The same for a take that needs more than that. No version that is newer than this one
    /// is lost: undoing `Recover` leads to them.
    pub fn offer(&mut self, base: &Project, fits: impl Fn(&Project) -> bool) {
        if !fits(base) || fits(&self.now) || self.past.iter().rev().any(|(_, p)| fits(p)) {
            return;
        }
        // Put both steps between the current version and its predecessor.
        // Undoing Recover reaches the same history as before the offer.
        let extra = (self.past.len() + self.future.len() + 2).saturating_sub(Self::STEPS);
        let oldest = extra.min(self.past.len());
        self.past.drain(..oldest);
        self.future.drain(..extra - oldest);
        for (name, project) in [("Recover", &self.now), ("Later edit", base)] {
            let step = Step {
                id: Id::new(),
                name: name.into(),
            };
            self.past.push_back((step, project.clone()));
        }
    }

    /// Go on with the last edit, so that both are one step.
    pub fn go_on(&mut self, edit: impl FnOnce(&mut Project)) {
        edit(&mut self.now);
        self.future.clear();
    }

    /// `false` when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some((step, before)) = self.past.pop_back() else {
            return false;
        };
        let after = std::mem::replace(&mut self.now, before);
        self.future.push((step, after));
        true
    }

    /// `false` when there is nothing to do again.
    pub fn redo(&mut self) -> bool {
        let Some((step, after)) = self.future.pop() else {
            return false;
        };
        let before = std::mem::replace(&mut self.now, after);
        self.past.push_back((step, before));
        true
    }

    /// The project as `undo` would leave it.
    #[must_use]
    pub fn before(&self) -> Option<&Project> {
        self.past.back().map(|(_, before)| before)
    }

    /// The project as `redo` would leave it.
    #[must_use]
    pub fn after(&self) -> Option<&Project> {
        self.future.last().map(|(_, after)| after)
    }

    /// The step that `undo` would take back, even if several have the same name.
    #[must_use]
    pub fn undo_step(&self) -> Option<Id> {
        self.past.back().map(|(step, _)| step.id)
    }

    /// The step that `redo` would do again.
    #[must_use]
    pub fn redo_step(&self) -> Option<Id> {
        self.future.last().map(|(step, _)| step.id)
    }

    /// What `undo` would take back.
    #[must_use]
    pub fn undo_name(&self) -> Option<&str> {
        self.past.back().map(|(step, _)| step.name.as_str())
    }

    /// What `redo` would do again.
    #[must_use]
    pub fn redo_name(&self) -> Option<&str> {
        self.future.last().map(|(step, _)| step.name.as_str())
    }

    /// The project is on disk as it is now.
    pub fn saved(&mut self) {
        self.saved.clone_from(&self.now);
    }

    /// The project is on disk as it was some time ago.
    pub fn saved_as(&mut self, project: Project) {
        self.saved = project;
    }

    /// Something has changed that is no edit, and that no undoing takes back.
    pub fn everywhere(&mut self, change: impl Fn(&mut Project)) {
        let steps = self.past.iter_mut().chain(&mut self.future);
        let steps = steps.map(|(_, project)| project);
        steps
            .chain([&mut self.now, &mut self.saved])
            .for_each(change);
    }

    #[must_use]
    pub fn is_unsaved(&self) -> bool {
        self.now != self.saved
    }
}
