//! A left-hand browser shared by the Launcher and Arrangement.
mod catalog;
mod panel;
mod place;
mod targets;
use crate::{Window, window::Stage};
use catalog::{Item, Row};
use rune::{Key, KeyEvent, TextEdit, Tx};
use std::{collections::HashSet, sync::Arc};
use studio::{Listed, Studio};

pub(crate) use panel::{browse, dock, opener, width};
pub(crate) use place::{apply, plan};
pub(crate) use targets::{clip, end, first, instrument, marker, new_track, track};
const TOGGLE: &str = "device-browser";
const SEARCH: &str = "library-search";
const PREFIX: &str = "library-row-";

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Role {
    #[default]
    All,
    Instruments,
    Effects,
}
impl Role {
    const fn title(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Instruments => "Instruments",
            Self::Effects => "Audio effects",
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Family {
    #[default]
    Any,
    Plugins,
    Own,
    Clap,
    Vst3,
}
impl Family {
    fn includes_file(self, name: &str) -> bool {
        match self {
            Self::Any | Self::Plugins => true,
            Self::Own => false,
            Self::Vst3 | Self::Clap => name
                .rsplit_once('.')
                .is_some_and(|(_, suffix)| suffix.eq_ignore_ascii_case(self.title())),
        }
    }

    const fn title(self) -> &'static str {
        match self {
            Self::Any => "Any format",
            Self::Plugins => "Plugins",
            Self::Own => "Built-in",
            Self::Clap => "CLAP",
            Self::Vst3 => "VST3",
        }
    }
}

#[derive(Default)]
pub(crate) struct Library {
    pub(crate) open: bool,
    edit: TextEdit,
    role: Role,
    family: Family,
    folded: HashSet<String>,
    plugins: Arc<[Listed]>,
    entries: Vec<Item>,
    rows: Vec<Row>,
    found: usize,
    more: usize,
    version: u64,
    at: Option<usize>,
    // An explicitly chosen gap in a chain belongs to this exact edit.
    gap: Option<crate::dragging::Destination>,
    context: place::Context,
}

impl Library {
    fn chosen(&self) -> Option<&Item> {
        Some(&self.rows.get(self.at?)?.item)
    }

    fn current(&self, studio: &Studio) -> bool {
        let plugins = studio.plugins();
        Arc::ptr_eq(&plugins, &self.plugins) || (plugins.is_empty() && self.plugins.is_empty())
    }

    /// A new button key cancels a held press. Return keyboard focus to
    /// the selected result if that row has survived the change.
    pub(crate) fn keep_focus(&self, tx: &mut Tx) {
        if self.open
            && let Some(at) = self.at
            && let Some(version) = tx
                .focused()
                .and_then(|id| id.strip_prefix(PREFIX))
                .and_then(|row| row.split_once('-'))
                .and_then(|(v, _)| v.parse::<u64>().ok())
            && version != self.version
            && self.visible(at)
        {
            let id = key(self, at);
            tx.focus(id.clone(), tx.focus_visible());
            tx.scroll_into_view(&id);
        }
    }

    fn visible(&self, at: usize) -> bool {
        self.rows
            .get(at)
            .is_some_and(|r| !self.folded.contains(r.item.maker()))
    }

    fn first(&self) -> Option<usize> {
        (0..self.rows.len()).find(|&i| self.visible(i))
    }
}

impl Window {
    pub(crate) fn observe_library(&mut self) {
        if !self.library.open {
            return;
        }
        let context = place::Context::of(self);
        let b = &mut self.library;
        if context != b.context {
            // Keep the search and selection. Retire both the insertion point
            // and any unfinished press or drag that named the old destination.
            b.context = context;
            b.gap = None;
            b.version = b.version.wrapping_add(1);
        }
        if !b.current(&self.studio) {
            b.load(self.studio.plugins());
            b.filter(true);
        }
    }

    /// Open the browser without selecting a different track or starting a scan.
    pub fn show_library(&mut self) {
        self.library.context = place::Context::of(self);
        let b = &mut self.library;
        b.open = true;
        b.gap = None;
        b.load(self.studio.plugins());
        b.filter(false);
    }
}

pub(crate) fn toggle(w: &mut Window, tx: &mut Tx) {
    if w.library.open {
        close(w, tx);
        return;
    }
    if w.stage != Stage::Play {
        return;
    }
    w.show_library();
    tx.focus(SEARCH, true);
}

fn close(w: &mut Window, tx: &mut Tx) {
    w.library.open = false;
    w.library.gap = None;
    w.gestures.destination = None;
    tx.focus(TOGGLE, true);
}

fn changed(w: &mut Window, tx: &mut Tx) {
    let b = &mut w.library;
    b.folded.clear();
    b.filter(false);
    tx.scroll_to_instant("library-results", 0., 0.);
}

fn select(w: &mut Window, at: usize, tx: &mut Tx) {
    if w.library.visible(at) {
        w.library.at = Some(at);
        let id = key(&w.library, at);
        tx.focus(id.clone(), true);
        tx.scroll_into_view(&id);
    }
}

fn row_key(w: &mut Window, at: usize, key: &KeyEvent, tx: &mut Tx) -> bool {
    let b = &w.library;
    let n = b.rows.len();
    let next = match key.key {
        Key::Down => (at + 1..n).find(|&i| b.visible(i)),
        Key::Up => (0..at).rev().find(|&i| b.visible(i)),
        Key::Home => b.first(),
        Key::End => (0..n).rev().find(|&i| b.visible(i)),
        Key::Enter => {
            if !tx.key_repeat() {
                place::activate(w, at, tx);
            }
            return true;
        }
        Key::Escape => {
            tx.focus(SEARCH, true);
            return true;
        }
        _ => return false,
    };
    if let Some(i) = next {
        select(w, i, tx);
    } else if key.key == Key::Up {
        tx.focus(SEARCH, true);
    }
    true
}

fn key(b: &Library, at: usize) -> String {
    format!("{PREFIX}{}-{at}", b.version)
}

/// Library search owns its text. The sound finder retains Command-F
/// when the browser is shut, and keeps its own audition state.
pub(crate) fn shortcut(w: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    if w.stage != Stage::Play || w.menu.is_some() || w.naming.is_on() || w.typing_units() {
        return false;
    }
    if key.is_command('b') && key.mods.alt && !key.mods.shift {
        if !tx.key_repeat() {
            toggle(w, tx);
        }
        return true;
    }
    if !w.library.open {
        return false;
    }
    if key.is_command('f') && !key.mods.shift {
        tx.focus(SEARCH, true);
        return true;
    }
    if key.key == Key::Escape && tx.focused() == Some(SEARCH) {
        close(w, tx);
        return true;
    }
    false
}

pub(crate) fn typing(w: &Window, tx: &Tx) -> bool {
    w.library.open && tx.focused() == Some(SEARCH)
}
