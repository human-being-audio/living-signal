//! Find sounds. A file is chosen by its place in this particular
//! reading of the folder. The search and the audition are independent.

mod panel;
mod wave;

use project::{Id, Onto};
use rune::{FileDialogOptions, Key, KeyEvent, Live, TextEdit, Tx};
use studio::{Command, SoundChoice, Studio};

use crate::{Window, window};
pub(crate) use panel::view;

const SEARCH: &str = "sound-search";
const CHOOSE: &str = "sound-folder";
const WAVE: &str = "audition-start";

pub(crate) struct Browser {
    pub(crate) open: bool,
    on: Option<Id>,
    opened: u64,
    last: Option<Id>,
    edit: TextEdit,
    rows: Vec<SoundChoice>,
    at: usize,
    from: u16,
    head: Live<[f32; 2]>,
    pixels: Option<(Id, rune::Pixels)>,
}

impl Default for Browser {
    fn default() -> Self {
        Self {
            open: false,
            on: None,
            opened: 0,
            last: None,
            edit: TextEdit::default(),
            rows: Vec::new(),
            at: 0,
            from: 0,
            pixels: None,
            head: Live::new([-2.0, 0.0]),
        }
    }
}

impl Browser {
    fn selected(&self) -> Option<SoundChoice> {
        self.rows.get(self.at).copied()
    }

    fn filter(&mut self, studio: &Studio) {
        self.rows.clear();
        if let Some(list) = studio.found() {
            self.rows
                .extend(list.matching(&self.edit.text).map(|file| file.choice));
        }
        self.at = 0;
        self.from = 0;
    }

    pub(crate) fn observe(&mut self, studio: &Studio) {
        if self.opened != studio.opened() {
            self.open = false;
            self.opened = studio.opened();
        }
        let list = studio.found().map(|list| list.id);
        if list != self.last {
            self.last = list;
            self.filter(studio);
        }
        if self.open {
            if let Some(info) = studio.auditioned()
                && self
                    .pixels
                    .as_ref()
                    .is_none_or(|(id, _)| *id != info.revision)
            {
                self.pixels = Some((info.revision, wave::picture(info)));
            }
            self.head.set([wave::cursor(studio, self.selected()), 0.0]);
        }
    }
}

impl Window {
    /// Show the last chosen folder without requesting a dialog or starting audio.
    pub fn show_find_sounds(&mut self) {
        self.browser.on = None;
        self.browser.open = true;
        self.browser.observe(&self.studio);
    }
}

pub(crate) fn open(window: &mut Window, tx: &mut Tx) {
    open_for(window, None, tx);
}

pub(crate) fn open_for(window: &mut Window, on: Option<Id>, tx: &mut Tx) {
    window.menu = None;
    window.show_find_sounds();
    window.browser.on = on;
    tx.focus(
        if window.studio.found().is_some() {
            SEARCH
        } else {
            CHOOSE
        },
        true,
    );
}

fn close(window: &mut Window, tx: &mut Tx) {
    window.browser.open = false;
    window.act(Command::StopAudition);
    if let Some(on) = window.browser.on.take() {
        crate::sampler::controls(window, on, tx);
    } else {
        tx.focus("project", tx.focus_visible());
    }
}

fn choose(window: &mut Window, tx: &mut Tx) {
    window.act(Command::StopAudition);
    let options = FileDialogOptions {
        title: "Find sounds".into(),
        ..FileDialogOptions::default()
    };
    tx.open_folder(options, |window: &mut Window, answer, tx| {
        if !window.browser.open {
            return;
        }
        if matches!(answer, Ok(Some(_))) {
            window.browser.edit = TextEdit::default();
            tx.focus(SEARCH, true);
        }
        window::chosen(window, answer, Command::FindSounds);
    });
}

fn changed(window: &mut Window, _: &mut Tx) {
    window.browser.filter(&window.studio);
    stop(window);
}

fn key(at: usize) -> String {
    format!("found-sound-{at}")
}

fn stop(window: &mut Window) {
    if window.studio.auditioning().is_some() || window.studio.audition_problem().is_some() {
        window.act(Command::StopAudition);
    }
}

fn select(window: &mut Window, at: usize, tx: &mut Tx) {
    let count = window.browser.rows.len();
    if count == 0 {
        return;
    }
    let at = at.min(count - 1);
    if at != window.browser.at {
        window.browser.at = at;
        window.browser.from = 0;
        stop(window);
    }
    tx.focus(key(at), true);
}

fn audition(window: &mut Window) {
    if let Some(file) = window.browser.selected() {
        let from = window.browser.from;
        if window.studio.auditioning().is_some_and(|a| a.0 == file) {
            window.act(Command::StopAudition);
        } else {
            window.act(Command::Audition { file, from });
        }
    }
}

fn to_keys(window: &mut Window, tx: &mut Tx) {
    let Some(file) = window.browser.selected() else {
        return;
    };
    window.browser.open = false;
    let on = window.browser.on.take();
    crate::sampler::from_folder(window, file, on, tx);
}

fn add(window: &mut Window, tx: &mut Tx) {
    if let Some(file) = window.browser.selected() {
        let onto = Onto::New {
            at: window.studio.start(),
        };
        close(window, tx);
        window.show_arrangement();
        window.act(Command::AddFound { file, onto });
    }
}

fn on_row(window: &mut Window, n: usize, rows: usize, event: &KeyEvent, tx: &mut Tx) -> bool {
    let at = match event.key {
        Key::Up => n.saturating_sub(1),
        Key::Down => n + 1,
        Key::Home => 0,
        Key::End => window.browser.rows.len(),
        Key::PageUp => n.saturating_sub(rows),
        Key::PageDown => n + rows,
        Key::Enter => {
            if !tx.key_repeat() {
                select(window, n, tx);
                audition(window);
            }
            return true;
        }
        _ => return false,
    };
    select(window, at, tx);
    true
}

pub(crate) fn keys(window: &mut Window, event: &KeyEvent, tx: &mut Tx) -> bool {
    let typing = tx.focused() == Some(SEARCH);
    match &event.key {
        Key::Escape => close(window, tx),
        Key::Text(word) if word == " " && !typing && !event.mods.cmd => {
            if !tx.key_repeat() {
                window.act(Command::PlayOrStop);
            }
        }
        _ if event.is_command('f') => tx.focus(SEARCH, true),
        _ if event.is_command('z') && !typing => {
            close(window, tx);
            if !tx.key_repeat() {
                window.act(if event.mods.shift {
                    Command::Redo
                } else {
                    Command::Undo
                });
            }
        }
        _ => return matches!(event.key, Key::Command(_)) && !typing,
    }
    true
}
