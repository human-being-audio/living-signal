//! A row identifies an installation, even when two editions have the same name.
use std::{collections::HashMap, sync::Arc};

use project::{Device, Format};
use studio::{KNOWN, Known, Listed};

use super::{Family, Library, Role};
use crate::devices::{ROWS, Search};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Item {
    Native(Known),
    Plugin(Listed),
}

impl Item {
    pub(super) fn instrument(&self) -> bool {
        match self {
            Self::Native(k) => k.instrument,
            Self::Plugin(p) => p.is_instrument,
        }
    }

    pub(super) fn name(&self) -> &str {
        match self {
            Self::Native(k) => k.name,
            Self::Plugin(p) => &p.name,
        }
    }

    pub(super) fn maker(&self) -> &str {
        match self {
            Self::Native(_) => "Built-in",
            Self::Plugin(p) if p.vendor.trim().is_empty() => "Unknown maker",
            Self::Plugin(p) => p.vendor.trim(),
        }
    }

    pub(super) fn family(&self) -> Family {
        match self {
            Self::Native(_) => Family::Own,
            Self::Plugin(p) => match p.format {
                Format::Vst3 => Family::Vst3,
                Format::Clap => Family::Clap,
            },
        }
    }

    pub(super) fn role(&self) -> &'static str {
        if self.instrument() {
            "Instrument"
        } else {
            "Audio effect"
        }
    }

    pub(super) fn device(&self) -> (Device, Option<String>) {
        match self {
            Self::Native(k) => (k.device(), k.control.map(str::to_owned)),
            Self::Plugin(p) => (p.device(), None),
        }
    }

    fn accepts(&self, search: &Search, role: Role, family: Family) -> bool {
        if family != Family::Any
            && self.family() != family
            && !(family == Family::Plugins && matches!(self, Self::Plugin(_)))
        {
            return false;
        }
        if role != Role::All && self.instrument() != (role == Role::Instruments) {
            return false;
        }
        let medium = if matches!(self, Self::Plugin(_)) {
            "plugin plug-in"
        } else {
            "native"
        };
        search.fits(&[
            self.name(),
            self.maker(),
            self.role(),
            self.family().title(),
            medium,
        ])
    }

    fn label(&self) -> String {
        if matches!(self, Self::Native(_)) {
            format!("{}, Built-in, {}", self.name(), self.role())
        } else {
            format!(
                "{}, {}, {}, {}",
                self.name(),
                self.maker(),
                self.family().title(),
                self.role()
            )
        }
    }
}

pub(super) struct Row {
    pub item: Item,
    pub label: String,
    pub group: Option<usize>,
    pub number: Option<usize>,
}

impl Library {
    /// Sort once per scan. Typing never waits for a plugin to start.
    pub(super) fn load(&mut self, plugins: Arc<[Listed]>) {
        self.entries = KNOWN.iter().copied().map(Item::Native).collect();
        let mut by_maker: Vec<_> = plugins.iter().collect();
        // The host already sorted by name, format and id within each maker.
        by_maker.sort_by_cached_key(|p| p.vendor.trim().to_lowercase());
        self.entries
            .extend(by_maker.into_iter().cloned().map(Item::Plugin));
        self.plugins = plugins;
    }

    /// Derive both pointer and keyboard order from the same filtered list.
    /// Discard a drag if the query or catalog changed during it.
    pub(super) fn filter(&mut self, preserve: bool) {
        let old = self.chosen().cloned();
        self.version = self.version.wrapping_add(1);
        self.at = None;
        self.rows.clear();
        let search = Search::of(&self.edit.text);
        let mut matches: Vec<_> = self
            .entries
            .iter()
            .filter(|item| item.accepts(&search, self.role, self.family))
            .collect();
        let mut counts = HashMap::new();
        let mut groups = HashMap::new();
        for item in &matches {
            *counts.entry(item.label()).or_insert(0) += 1;
            *groups.entry(item.maker()).or_insert(0) += 1;
        }
        self.found = matches.len();
        let mut seen = HashMap::new();
        let mut last = None;
        self.more = 0;
        for item in matches.drain(..) {
            let maker = item.maker();
            let group = (last != Some(maker)).then(|| groups[maker]);
            last = Some(maker);
            let hidden = self.folded.contains(maker);
            if hidden && group.is_none() {
                continue;
            }
            if self.rows.len() >= ROWS {
                self.more += 1;
                continue;
            }
            let mut label = item.label();
            let number = if counts[&label] > 1 {
                let n = seen.entry(label.clone()).or_insert(0);
                *n += 1;
                label = format!("{label}, {n}");
                Some(*n)
            } else {
                None
            };
            if !hidden
                && (if preserve {
                    old.as_ref() == Some(item)
                } else {
                    self.at.is_none()
                })
            {
                self.at = Some(self.rows.len());
            }
            self.rows.push(Row {
                item: item.clone(),
                label,
                group,
                number,
            });
        }
    }
}
