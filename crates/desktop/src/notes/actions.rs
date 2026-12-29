//! Actions on the notes in the roll. A single clipboard serves both editors.

use std::collections::HashSet;

use project::Chord;
use rune::{El, HasPopup, Key, KeyEvent, Side, Tx, text};
use studio::exact_point;
use timing::MeterMap;

use super::{KEYS, Theme, Window, button, quantize, theme};
use crate::{
    actions::{self, Action as _},
    selection::Clipboard,
    window::Stage,
};

const KEY: &str = "note-actions";

#[derive(Clone, Copy, Eq, PartialEq)]
enum Action {
    Copy,
    Cut,
    Paste,
    Duplicate,
    Delete,
    Quantize,
    Settings,
    CopyGroove,
    ApplyGroove,
    Together,
    Separately,
}

const MENU: actions::Menu<Action> = actions::Menu {
    key: KEY,
    name: "Notes",
    choices: &[
        (Action::Quantize, "Quantize notes", "U"),
        (Action::Settings, "Quantize settings", "Shift+U"),
        (Action::CopyGroove, "Copy groove", ""),
        (Action::ApplyGroove, "Apply groove", ""),
        (Action::Together, "Roll together", ""),
        (Action::Separately, "Roll separately", ""),
        (Action::Duplicate, "Duplicate notes", "D"),
        (Action::Copy, "Copy notes", "C"),
        (Action::Cut, "Cut notes", "X"),
        (Action::Paste, "Paste at cursor", "V"),
        (Action::Delete, "Delete notes", "Delete"),
    ],
    breaks: &[0, 2, 4, 6, 10],
    close,
    side: Side::Top,
};

impl actions::Action for Action {
    fn available(self, window: &Window) -> bool {
        if window.stage == Stage::Map {
            return false;
        }
        let Some(open) = &window.open else {
            return false;
        };
        match self {
            Self::Together => {
                let mut seen = HashSet::new();
                open.selected.iter().any(|hit| !seen.insert(hit.clip))
            }
            Self::Separately => open.selected.iter().any(|hit| hit.note.rolls_as.is_some()),
            Self::ApplyGroove => window.groove.is_some() && !open.selected.is_empty(),
            Self::Paste => matches!(window.clipboard, Clipboard::Notes(_)),
            _ => !open.selected.is_empty(),
        }
    }

    fn perform(self, window: &mut Window, tx: &mut Tx) {
        if !self.available(window) {
            return;
        }
        window.arranged.selected.clear();
        match self {
            Self::Copy | Self::Cut => window.copy_notes(self == Self::Cut),
            Self::Paste => window.paste_notes(),
            Self::Duplicate => window.change_chord(Chord::Duplicate {
                step: window.note_step(),
            }),
            Self::Together => window.change_chord(Chord::RollTogether),
            Self::Separately => window.change_chord(Chord::RollSeparately),
            Self::Delete => window.change_chord(Chord::Delete),
            Self::Quantize => window.change_chord(window.quantize.change(window)),
            Self::Settings => quantize::show(window, tx),
            Self::CopyGroove => window.copy_groove(),
            Self::ApplyGroove => quantize::show_groove(window, tx),
        }
    }
}

impl Window {
    fn copy_notes(&mut self, cut: bool) {
        let Some(open) = &self.open else { return };
        let song = self.studio.project();
        let plan = if cut {
            song.cut_notes(&open.selected)
                .map(|(notes, edit)| (notes, Some(edit)))
        } else {
            song.copy_notes(&open.selected).map(|notes| (notes, None))
        };
        match plan {
            Ok((notes, edit)) => {
                if let Some(edit) = edit {
                    let before = self.studio.undo_step();
                    self.edit_notes(edit);
                    if self.studio.undo_step() == before {
                        return;
                    }
                }
                self.clipboard = Clipboard::Notes(notes);
            }
            Err(why) => self.studio.report(why.into()),
        }
    }

    fn paste_notes(&mut self) {
        let (Some(open), Clipboard::Notes(notes)) = (&self.open, &self.clipboard) else {
            return;
        };
        let song = self.studio.project();
        if notes.sources().len() > 1 {
            let here: HashSet<_> = open.layers(song).map(|clip| clip.id).collect();
            if !notes.sources().iter().all(|id| here.contains(id)) {
                self.studio
                    .report("Open all the copied clips together to paste these notes.".into());
                return;
            }
        }
        match song.paste_notes(notes, song.clips[open.clip].id, open.cursor) {
            Ok(plan) => self.edit_notes(plan),
            Err(why) => self.studio.report(why.into()),
        }
    }

    /// Show the actions for the current note selection.
    pub fn show_note_actions(&mut self) {
        if let Some(open) = &mut self.open {
            open.actions = true;
        }
    }
}

/// Commands on the focused roll never fall through to a linked placement
/// above it. In the rest of the window the current selection takes priority.
pub(crate) fn press(window: &mut Window, key: &KeyEvent, tx: &mut Tx, focused: bool) -> bool {
    if window.open.is_none()
        || window.stage == Stage::Map
        || window.naming.is_on()
        || window.is_searching()
    {
        return false;
    }
    // Return can leave the placement highlighted above the focused
    // roll. A bare Delete must never remove the clip behind the notes.
    if focused
        && let Some(open) = &window.open
        && open.selected.is_empty()
        && !window.arranged.selected.is_empty()
    {
        match key.key {
            Key::Escape => {
                if !tx.key_repeat() {
                    if let [(_, placed)] = window.arranged.selected.as_slice()
                        && placed.clip as usize == open.clip
                    {
                        tx.focus(format!("placed-{}", placed.id), true);
                    }
                    window.open = None;
                }
                return true;
            }
            Key::Delete | Key::Backspace | Key::Left | Key::Right | Key::Up | Key::Down => {
                return true;
            }
            _ => {}
        }
    }
    if key.is_command('b') {
        if !tx.key_repeat() {
            crate::anchors::open(window, crate::sound_edits::Target::Clip, tx);
        }
        return true;
    }
    if key.is_command('r') {
        let target = crate::sound_edits::Target::Clip;
        if !tx.key_repeat() {
            if key.mods.shift {
                target.show(window, tx);
            } else {
                target.reverse(window);
            }
        }
        return true;
    }
    let action = match key {
        _ if key.is_command('u') && key.mods.shift => Action::Settings,
        _ if key.is_command('u') => Action::Quantize,
        _ if key.is_command('x') && !key.mods.shift => Action::Cut,
        _ if key.is_command('c') && !key.mods.shift => Action::Copy,
        _ if key.is_command('v') && !key.mods.shift => Action::Paste,
        _ if key.is_command('d') && !key.mods.shift => Action::Duplicate,
        _ => return false,
    };
    if !focused && !action.available(window) {
        return false;
    }
    if !tx.key_repeat() {
        let before = window.studio.undo_step();
        action.perform(window, tx);
        window.keep_roll_focus(before, tx);
    }
    true
}

pub(crate) fn opener(window: &Window, theme: &Theme) -> El {
    let active = Action::Copy.available(window) || Action::Paste.available(window);
    let color = if active { theme.text } else { theme.quiet };
    button(KEY, "Note actions", theme)
        .has_popup(HasPopup::Menu)
        .expanded(window.open.as_ref().is_some_and(|open| open.actions))
        .w(KEYS)
        .h(super::ruler::HEIGHT)
        .px(3.0)
        .disabled(!active)
        .press_on_return()
        .child(text("Notes").font(theme::small()).color(color))
        .on_press(|window: &mut Window, tx: &mut Tx| {
            window.show_note_actions();
            MENU.first(window, tx);
        })
}

fn close(window: &mut Window, tx: &mut Tx) {
    if let Some(open) = &mut window.open {
        open.actions = false;
    }
    tx.focus("notes", true);
}

pub(crate) fn menu(window: &Window, height: f32, theme: &Theme) -> Option<El> {
    let open = window.open.as_ref().filter(|open| open.actions)?;
    let count = open.selected.len();
    let what = if count == 1 { "note" } else { "notes" };
    let mark = exact_point(open.cursor, &MeterMap::from(window.clip_meter()));
    let title = format!("{count} {what}  ·  Cursor {mark}");
    Some(MENU.view(window, height - 12.0, &title, theme))
}

pub(super) fn context(w: &mut Window, at: rune::PointerPress, tx: &mut Tx) {
    let Some(open) = w.open.as_ref() else {
        return;
    };
    let mut p =
        crate::context::Popup::new(format!("Notes · {} selected", open.selected.len()), "notes");
    MENU.contextual(w, &mut p);
    p.section();
    p.add("Grid…", |w, _| w.show_grid(true));
    p.open(w, at, tx);
}
