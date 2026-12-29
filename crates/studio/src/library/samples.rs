//! Prepare selections on the same readers that opened the files.
//! A queued job holds a weak ticket, so a drag through a long
//! recording cannot pin every source or fill memory with old slices.

use std::{
    collections::{HashMap, hash_map::Entry},
    sync::{Arc, Weak},
};

use headless::sampler::{Prepared, Request, Selection, requests};
use project::Project;

use super::{Answer, Library};

enum Current {
    Waiting(Arc<Request>),
    Ready(Prepared),
    Failed,
}

#[derive(Default)]
pub(super) struct Samples(HashMap<Selection, Current>);

impl Samples {
    pub(super) fn waiting(&self) -> usize {
        self.0
            .values()
            .filter(|v| matches!(v, Current::Waiting(_)))
            .count()
    }

    pub(super) fn again(&mut self) {
        self.0.retain(|_, entry| !matches!(entry, Current::Failed));
    }

    pub(super) fn receive(&mut self, ticket: &Weak<Request>, prepared: Option<Prepared>) -> bool {
        let Some(request) = ticket.upgrade() else {
            return false;
        };
        let Some(status) = self.0.get_mut(request.selection()) else {
            return false;
        };
        if !matches!(status, Current::Waiting(pending) if Arc::ptr_eq(&request,pending)) {
            return false;
        }
        *status = prepared.map_or(Current::Failed, Current::Ready);
        true
    }
}

impl<For: Send + 'static> Library<For> {
    pub(super) fn want_samples(&mut self, project: &Project) {
        if project.samples().next().is_none() {
            self.samples.0.clear();
            return;
        }
        let Ok(requests) = requests(project, &self.finder(project)) else {
            // The graph builder reports the same invalid selection.
            self.samples.0.clear();
            return;
        };
        self.samples.0.retain(|key, _| requests.contains_key(key));
        for (key, request) in requests {
            let Entry::Vacant(place) = self.samples.0.entry(key) else {
                continue;
            };
            let request = Arc::new(request);
            let ticket = Arc::downgrade(&request);
            place.insert(Current::Waiting(request));
            self.ask(Box::new(move || {
                let prepared = ticket.upgrade().and_then(|request| request.prepare().ok());
                Answer::Sample(ticket, prepared)
            }));
        }
    }

    pub(crate) fn sample(&self, request: &Request) -> Option<Prepared> {
        match self.samples.0.get(request.selection())? {
            Current::Ready(sample) => Some(sample.clone()),
            Current::Waiting(_) | Current::Failed => None,
        }
    }
}

/// Keep the prepared selection for the very first graph of an edit.
/// A refused edit must leave the old reader and its ticket in place.
pub(crate) struct StagedKeys(Selection, Option<Current>);

impl<For: Send + 'static> Library<For> {
    pub(crate) fn stage_keys(&mut self, sample: Prepared) -> StagedKeys {
        let key = sample.selection().clone();
        let old = self.samples.0.insert(key.clone(), Current::Ready(sample));
        StagedKeys(key, old)
    }

    pub(crate) fn unstage_keys(&mut self, StagedKeys(key, old): StagedKeys) {
        if let Some(before) = old {
            self.samples.0.insert(key, before);
        } else {
            self.samples.0.remove(&key);
        }
    }
}
