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
/// A footer action can move between buttons. Follow its meaning, not its position.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choice {
    Row,
    Insert,
    New,
    Replace,
}

impl Choice {
    fn action(place: place::Place) -> Self {
        match place {
            place::Place::New => Self::New,
            place::Place::Insert { .. } => Self::Insert,
            place::Place::Replace { .. } => Self::Replace,
        }
    }

    fn id(self, version: u64, at: usize) -> String {
        let control = match self {
            Self::Row => "row",
            Self::Insert => "insert",
            Self::New => "new",
            Self::Replace => "replace",
        };
        format!("library-{control}-{version}-{at}")
    }
}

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
    restore: Option<(u64, usize)>,
}

impl Library {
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
            .is_some_and(|r| !self.folded.contains(r.item.maker()))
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
            b.restore = b.at.map(|at| (b.version, at));
        }
        if context != b.context {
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

    /// New keys cancel a held press. Only restore focus if the player
    /// has not moved it off the original result or its footer actions.
    pub(crate) fn keep_library_focus(&mut self, tx: &mut Tx) {
        let Some((version, previous)) = self.library.restore.take() else {
            return;
        };
        let b = &self.library;
        if !b.open {
            return;
        }
        let Some(focus) = tx.focused() else { return };
        let Some(control) = [Choice::Row, Choice::Insert, Choice::New, Choice::Replace]
            .into_iter()
            .find(|which| which.id(version, previous) == focus)
        else {
            return;
        };
        let Some(at) = b.at.filter(|&i| b.visible(i)) else {
            tx.focus(SEARCH, true);
            return;
        };
        let (primary, other) = place::actions(self, &b.rows[at].item);
        let choice = [primary, other]
            .into_iter()
            .flatten()
            .map(Choice::action)
            .find(|which| *which == control)
            .unwrap_or(Choice::Row);
        let id = choice.id(b.version, at);
        tx.focus(id.clone(), tx.focus_visible());
        tx.scroll_into_view(&id);
    }

    /// Open the browser without selecting a different track or starting a scan.
    pub fn show_library(&mut self) {
        self.library.context = place::Context::of(self);
        let b = &mut self.library;
        b.open = true;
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
    Choice::Row.id(b.version, at)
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
