//! An interval of the original recording for a new or existing instrument.
//! The reader owns the audio. Nothing enters the song before Apply succeeds.

mod field;
mod panel;
mod wave;

use project::{Id, Sample};
use rune::{Key, KeyEvent, Live, Tx};
use studio::{Command, SampleDraft, Sampling, SoundChoice};

use crate::Window;
use field::Field;
pub(crate) use panel::{source_buttons, view};

enum Back {
    Find(Option<Id>),
    Cut,
    Controls(Id),
}

pub(crate) struct Editor {
    back: Back,
    opened: u64,
    ready: Option<State>,
    focus: bool,
}

struct State {
    id: Id,
    selection: Sample,
    frames: u64,
    rate: u32,
    edge: Field,
    visible: [u64; 2],
    head: Live<[f32; 2]>,
    typing: Option<(Field, String)>,
    errors: [Option<String>; 4],
    dragging: Option<field::Pull>,
}

impl State {
    fn new(draft: &SampleDraft) -> Self {
        let mut state = Self {
            id: draft.id,
            selection: draft.selection,
            frames: draft.file.frames,
            rate: draft.file.rate,
            edge: Field::From,
            visible: [0, draft.file.frames],
            head: Live::new([-2.0, 0.0]),
            typing: None,
            errors: [const { None }; 4],
            dragging: None,
        };
        state.fit();
        state
    }

    fn root(&self, rate: u32) -> Option<sound::varispeed::Voice> {
        let v = self.selection;
        sound::varispeed::Voice::at_root(v.end - v.from, self.rate, rate, v.speed.ratio())
    }

    fn problem(&self, file: &project::Sound) -> Option<&'static str> {
        Field::ALL
            .into_iter()
            .find(|f| self.errors[*f as usize].is_some())
            .map(Field::problem)
            .or_else(|| self.selection.reading(file).err())
    }
}

fn open(window: &mut Window, back: Back, command: Sampling) {
    window.close_controls();
    window.browser.open = false;
    window.sampler = Some(Box::new(Editor {
        back,
        opened: window.studio.opened(),
        ready: None,
        focus: false,
    }));
    window.act(Command::Sample(command));
}

pub(crate) fn from_folder(window: &mut Window, file: SoundChoice, on: Option<Id>, tx: &mut Tx) {
    open(window, Back::Find(on), Sampling::Choose { file, on });
    focus(window, tx);
}

pub(crate) fn from_cut(window: &mut Window, selection: Sample, tx: &mut Tx) {
    open(
        window,
        Back::Cut,
        Sampling::Song {
            selection,
            on: None,
        },
    );
    focus(window, tx);
}

fn current(window: &Window, on: Id) -> Option<Sample> {
    let p = window.studio.project();
    let r = p.device(on)?.reading.as_deref()?;
    Sample::of(p.sound(r.sound)?, r).ok()
}

impl Window {
    /// Inspect an existing instrument's source without starting playback.
    pub fn show_sample(&mut self, on: Id) {
        if let Some(selection) = current(self, on) {
            open(
                self,
                Back::Controls(on),
                Sampling::Song {
                    selection,
                    on: Some(on),
                },
            );
        }
    }
}

pub(crate) fn observe(window: &mut Window) {
    let Some(editor) = window.sampler.as_mut() else {
        return;
    };
    let studio = &window.studio;
    if editor.opened != studio.opened() {
        window.sampler = None;
        return;
    }
    let Some(draft) = studio.sample_draft() else {
        return;
    };
    if editor
        .ready
        .as_ref()
        .is_none_or(|state| state.id != draft.id)
    {
        editor.ready = Some(State::new(draft));
        editor.focus = true;
    }
    if let Some(state) = &editor.ready {
        state.cursor(studio.sample_progress(), studio.sample_rate());
    }
}

fn focus(window: &mut Window, tx: &mut Tx) {
    if let Some(editor) = &mut window.sampler {
        tx.focus(
            if editor.ready.is_some() {
                Field::From.key()
            } else {
                "sample-cancel"
            },
            true,
        );
        editor.focus = false;
    }
}

pub(crate) fn controls(window: &mut Window, on: Id, tx: &mut Tx) {
    if let Some((track, slot)) = window.studio.project().device_at(on) {
        window.show_controls(track, slot);
        tx.focus(format!("knob-{}-root", on.get()), true);
    } else {
        tx.focus("project", true);
    }
}

pub(crate) fn poll(window: &mut Window, tx: &mut Tx) -> bool {
    if window.sampler.is_none() {
        return false;
    }
    if let Some(on) = window.studio.take_sampled() {
        window.sampler = None;
        window.sound_edits = None;
        controls(window, on, tx);
        return true;
    }
    if window.sampler.as_ref().is_some_and(|editor| editor.focus) {
        focus(window, tx);
        return true;
    }
    false
}

fn cancel(window: &mut Window, tx: &mut Tx) {
    let Some(editor) = window.sampler.take() else {
        return;
    };
    window.act(Command::Sample(Sampling::Cancel));
    match editor.back {
        Back::Find(on) => crate::finding::open_for(window, on, tx),
        Back::Cut if window.sound_edits.is_some() => tx.focus("keys-from-sound", true),
        Back::Cut => tx.focus("project", true),
        Back::Controls(on) => controls(window, on, tx),
    }
}

fn request(window: &mut Window, play: bool) {
    if play && window.studio.auditioning_sample() {
        window.act(Command::StopAudition);
        return;
    }
    let Some(draft) = window.studio.sample_draft() else {
        return;
    };
    let Some(state) = window.sampler.as_ref().and_then(|s| s.ready.as_ref()) else {
        return;
    };
    if window.studio.applying_sample()
        || state.dragging.is_some()
        || state.id != draft.id
        || state.problem(&draft.file).is_some()
    {
        return;
    }
    let draft = state.id;
    let selection = state.selection;
    window.act(Command::Sample(if play {
        Sampling::Audition { draft, selection }
    } else {
        Sampling::Apply { draft, selection }
    }));
}

fn change(window: &mut Window, f: impl FnOnce(&mut State)) {
    if window.studio.applying_sample() {
        return;
    }
    let Some(state) = window
        .sampler
        .as_mut()
        .and_then(|editor| editor.ready.as_mut())
    else {
        return;
    };
    let old = state.selection;
    f(state);
    if old != state.selection || state.errors.iter().any(Option::is_some) {
        if window.studio.auditioning_sample() {
            window.act(Command::StopAudition);
        }
    } else {
        state.cursor(window.studio.sample_progress(), window.studio.sample_rate());
    }
}

pub(crate) fn keys(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    match &key.key {
        Key::Escape => cancel(window, tx),
        Key::Text(word) if word == " " && !key.mods.cmd => {
            if !tx.key_repeat() {
                window.act(Command::PlayOrStop);
            }
        }
        _ if key.is_command('z') => cancel(window, tx),
        _ if key.is_command('=') || key.is_command('+') => change(window, |s| s.zoom(true)),
        _ if key.is_command('-') => change(window, |s| s.zoom(false)),
        _ => return matches!(key.key, Key::Command(_)),
    }
    true
}
