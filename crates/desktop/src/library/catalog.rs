//! A row identifies an installation, even when two editions have the same name.
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

use project::{Device, Format};
use studio::{KNOWN, Known, Listed};

use super::{Family, Library, Role};
use crate::devices::{DeviceQuery, ROWS, Rank, clean_maker};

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

    fn same_installation(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Plugin(a), Self::Plugin(b)) => {
                a.format == b.format && a.id == b.id && a.is_instrument == b.is_instrument
            }
            _ => self == other,
        }
    }

    fn maker(&self) -> &str {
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

    fn rank(&self, search: &DeviceQuery, role: Role, family: Family) -> Option<Rank> {
        if family != Family::Any
            && self.family() != family
            && !(family == Family::Plugins && matches!(self, Self::Plugin(_)))
        {
            return None;
        }
        if role != Role::All && self.instrument() != (role == Role::Instruments) {
            return None;
        }
        match self {
            Self::Native(k) => search.native(k),
            Self::Plugin(p) => search.plugin(p),
        }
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

/// Only the host owns the first two sections. A plugin can supply any
/// maker string, including the headings of either of those sections.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum Maker {
    Native,
    Missing,
    Named(String),
}

impl Maker {
    fn of(plugin: &Listed) -> Self {
        let vendor = plugin.vendor.trim();
        if vendor.is_empty() {
            Self::Missing
        } else {
            Self::Named(vendor.to_lowercase())
        }
    }

    pub(super) fn key(&self) -> String {
        match self {
            Self::Native => "maker-native".into(),
            Self::Missing => "maker-missing".into(),
            Self::Named(name) => format!("maker-plugin-{name}"),
        }
    }
}

pub(super) struct Section {
    pub maker: Maker,
    pub title: String,
    pub label: String,
    items: Vec<Item>,
}

impl Section {
    fn new(maker: Maker, items: Vec<Item>) -> Self {
        // The first spelling comes from the full name-sorted scan, so
        // narrowing the list cannot change the heading or its key.
        let name = items.first().map_or("Built-in", Item::maker);
        let reserved = matches!(&maker,Maker::Named(n) if n=="built-in" || n=="unknown maker");
        let (title, label) = if reserved {
            let title = format!("Plugins by {name}");
            (title.clone(), title)
        } else {
            (name.to_owned(), format!("{name} devices"))
        };
        Self {
            maker,
            title,
            label,
            items,
        }
    }
}

pub(super) struct Row {
    pub item: Item,
    pub label: String,
    pub section: usize,
    pub group: Option<usize>,
    pub number: Option<usize>,
}

impl Library {
    /// Studio sorts by name, format and ID. Group once, keeping that order.
    pub(super) fn load(&mut self, plugins: Arc<[Listed]>) {
        let mut grouped = BTreeMap::new();
        grouped.insert(
            Maker::Native,
            KNOWN.iter().copied().map(Item::Native).collect::<Vec<_>>(),
        );
        for mut plugin in plugins.iter().cloned() {
            plugin.vendor = clean_maker(&plugin.vendor);
            grouped
                .entry(Maker::of(&plugin))
                .or_default()
                .push(Item::Plugin(plugin));
        }
        self.folded.retain(|maker| grouped.contains_key(maker));
        self.sections = grouped
            .into_iter()
            .map(|(id, items)| Section::new(id, items))
            .collect();
        self.plugins = plugins;
    }

    /// Derive both pointer and keyboard order from the same filtered list.
    /// Discard a drag if the query or catalog changed during it.
    pub(super) fn filter(&mut self, preserve: bool) {
        if !preserve {
            self.pause_return = false;
        }
        let old = self.chosen().cloned();
        let take_first = !preserve || (old.is_none() && self.awaiting);
        self.version = self.version.wrapping_add(1);
        self.at = None;
        self.rows.clear();
        let search = DeviceQuery::of(&self.edit.text);
        let mut matches = Vec::new();
        let mut counts = HashMap::new();
        let mut groups = vec![0; self.sections.len()];
        for (section, group) in self.sections.iter().enumerate() {
            for item in &group.items {
                if let Some(rank) = item.rank(&search, self.role, self.family) {
                    matches.push((section, rank, item));
                    *counts.entry(item.label().to_lowercase()).or_insert(0) += 1;
                    groups[section] += 1;
                }
            }
        }
        self.found = matches.len();
        // Pick the strongest matches across the whole catalog before
        // grouping. One maker with 200 format hits cannot hide a name.
        matches.sort_by_key(|&(_, rank, _)| rank);
        let mut best = vec![None; self.sections.len()];
        matches.retain(|&(section, rank, _)| {
            let first = best[section].is_none();
            best[section].get_or_insert(rank);
            first || !self.folded.contains(&self.sections[section].maker)
        });
        self.more = matches.len().saturating_sub(ROWS);
        matches.truncate(ROWS);
        matches.sort_by_key(|&(section, _, _)| (best[section], section));
        let mut seen = HashMap::new();
        let mut last = None;
        for (section, _, item) in matches {
            let group = (last != Some(section)).then_some(groups[section]);
            last = Some(section);
            let hidden = self.folded.contains(&self.sections[section].maker);
            let mut label = item.label();
            let key = label.to_lowercase();
            let number = if counts[&key] > 1 {
                let n = seen.entry(key).or_insert(0);
                *n += 1;
                label = format!("{label}, {n}");
                Some(*n)
            } else {
                None
            };
            if !hidden
                && (if take_first {
                    self.at.is_none()
                } else {
                    old.as_ref()
                        .is_some_and(|before| before.same_installation(item))
                })
            {
                self.at = Some(self.rows.len());
            }
            self.rows.push(Row {
                item: item.clone(),
                section,
                label,
                group,
                number,
            });
        }
        self.awaiting = if preserve {
            self.awaiting && self.at.is_none()
        } else {
            self.found == 0
        };
    }
}
