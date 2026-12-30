//! A left-hand browser shared by the Launcher and Arrangement.
mod catalog;
mod focus;
mod panel;
mod place;
mod report;
pub(crate) use report::details;
mod targets;
use crate::{Window, window::Stage};
use catalog::{Item, Maker, Row, Section};
use rune::{Key, KeyEvent, TextEdit, Tx};
use std::{collections::HashSet, sync::Arc};
use studio::{Listed, Studio};

pub(crate) use panel::{browse, dock, opener, width};
pub(crate) use place::{apply, drag_name, plan};
pub(crate) use targets::{clip, end, first, instrument, marker, new_track, track};
const TOGGLE: &str = "device-browser";
const DOCK: &str = "library";
const SEARCH: &str = "library-search";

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
                .rsplit('.')
                .next()
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(self.title())),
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
    folded: HashSet<Maker>,
    plugins: Arc<[Listed]>,
    sections: Vec<Section>,
    rows: Vec<Row>,
    found: usize,
    more: usize,
    version: u64,
    at: Option<usize>,
    /// True only when the user's open, search or filter started with no
    /// matches yet. Cleared once a match is chosen or a selection vanishes.
    awaiting: bool,
    // A catalog change can return focus to search from a different command.
    // Require a fresh choice or search before Return there can change the song.
    pause_return: bool,
    // An explicitly chosen gap in a chain belongs to this exact edit.
    gap: Option<crate::dragging::Destination>,
    context: place::Context,
    restore: Option<focus::Pick>,
    report: Option<report::Report>,
    retired: Option<project::Id>,
}

impl Library {
    fn browsing(&self) -> bool {
        self.open && self.report.is_none()
    }

    fn chosen(&self) -> Option<&Item> {
        Some(&self.rows.get(self.at?)?.item)
    }

    fn current(&self, studio: &Studio) -> bool {
        let plugins = studio.plugins();
        Arc::ptr_eq(&plugins, &self.plugins) || (plugins.is_empty() && self.plugins.is_empty())
    }

    fn visible(&self, at: usize) -> bool {
        self.rows
            .get(at)
            .is_some_and(|r| !self.folded.contains(&self.sections[r.section].maker))
    }

    fn first(&self) -> Option<usize> {
        (0..self.rows.len()).find(|&i| self.visible(i))
    }
}

impl Window {
    pub(crate) fn observe_library(&mut self) -> bool {
        if !self.library.open {
            return false;
        }
        let context = place::Context::of(self);
        let b = &mut self.library;
        let rescan = !b.current(&self.studio);
        if !rescan && context == b.context {
            return false;
        }
        if b.restore.is_none() {
            b.restore = Some(b.pick());
        }
        if context != b.context {
            if let Some(report) = b.report.take() {
                b.open = report.was_open;
                b.retired = Some(report.device);
            }
            // Keep the search and selection. Retire both the insertion point
            // and any unfinished press or drag that named the old destination.
            b.context = context;
            b.gap = None;
            b.version = b.version.wrapping_add(1);
        }
        if rescan {
            b.load(self.studio.plugins());
            b.filter(true);
        }
        true
    }

    /// Open the browser without selecting a different track or starting a scan.
    pub fn show_library(&mut self) {
        self.library.context = place::Context::of(self);
        let b = &mut self.library;
        b.open = true;
        b.report = None;
        b.restore = None;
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

pub(crate) fn close(w: &mut Window, tx: &mut Tx) {
    if report::back(w, tx) {
        return;
    }
    w.library.open = false;
    w.library.gap = None;
    w.gestures.hover = crate::dragging::Hover::default();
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
        w.library.pause_return = false;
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
    b.pick().row(at)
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
        w.library.report = None;
        tx.focus(SEARCH, true);
        return true;
    }
    if key.key == Key::Escape && tx.focused() == Some(SEARCH) {
        close(w, tx);
        return true;
    }
    false
}

/// The browser can stay open while a musician works in the roll.
/// Only focus in its own subtree keeps keys away from the song.
pub(crate) fn focused(w: &Window, tx: &Tx) -> bool {
    w.library.open && tx.focus_within(DOCK)
}

pub(crate) fn typing(w: &Window, tx: &Tx) -> bool {
    w.library.open && tx.focused() == Some(SEARCH)
}
