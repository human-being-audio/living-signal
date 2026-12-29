//! Secondary actions are built only when requested. Commands belong to
//! the controls or editors, never to a second copy of the song.
use crate::{
    Window,
    theme::{self, Theme},
    transport::button,
    window::Stage,
};
use project::Id;
use rune::{Align, El, Key, PointerPress, ScrollSpec, Side, Tx, col, el, text};

#[derive(Default)]
pub(crate) struct Gestures {
    pub(crate) live: bool,
    pub(crate) pad: crate::devices::pad::State,
    pub(crate) destination: Option<crate::dragging::Destination>,
    pub(crate) slot: Option<(Id, Id, Id)>,
    pub(crate) popup: Option<Popup>,
}

impl Gestures {
    pub(crate) fn before_command(&mut self, command: &studio::Command) {
        if !matches!(command, studio::Command::PlayOrStop) {
            self.popup = None;
        }
    }

    /// Space may bring more than one reply. A replaced track or
    /// device must never inherit the open action, even after Undo.
    pub(crate) fn after_news(&mut self, studio: &studio::Studio, parts_changed: bool) {
        if let Some(menu) = &self.popup
            && (parts_changed || menu.transport != Some((studio.undo_step(), studio.redo_step())))
        {
            self.popup = None;
        }
    }
}

type Run = Box<dyn FnOnce(&mut Window, &mut Tx)>;

struct Choice {
    label: String,
    hint: String,
    run: Option<Run>,
    line: bool,
}

pub(crate) struct Popup {
    title: String,
    origin: String,
    point: [f32; 2],
    choices: Vec<Choice>,
    separate: bool,
    /// Allow asynchronous transport replies while the song is still at this edit.
    pub(crate) transport: Option<(Option<Id>, Option<Id>)>,
}

impl Popup {
    pub(crate) fn new(title: impl Into<String>, origin: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            origin: origin.into(),
            point: [0.; 2],
            choices: vec![],
            separate: false,
            transport: None,
        }
    }

    pub(crate) fn section(&mut self) {
        self.separate = !self.choices.is_empty();
    }

    pub(crate) fn add(
        &mut self,
        label: impl Into<String>,
        run: impl FnOnce(&mut Window, &mut Tx) + 'static,
    ) {
        self.item(label, "", true, run);
    }

    pub(crate) fn item(
        &mut self,
        label: impl Into<String>,
        hint: impl Into<String>,
        enabled: bool,
        run: impl FnOnce(&mut Window, &mut Tx) + 'static,
    ) {
        self.choices.push(Choice {
            label: label.into(),
            hint: hint.into(),
            run: enabled.then(|| Box::new(run) as Run),
            line: std::mem::take(&mut self.separate),
        });
    }

    pub(crate) fn open(mut self, w: &mut Window, at: PointerPress, tx: &mut Tx) {
        if w.stage == Stage::Map || w.gestures.popup.is_some() {
            return;
        }
        self.point = [at.x, at.y];
        if let Some(i) = self.choices.iter().position(|c| c.run.is_some()) {
            focus(i, tx);
            w.gestures.popup = Some(self);
        }
    }

    fn navigate(&self, i: usize, key: &Key, tx: &mut Tx) -> bool {
        let n = self.choices.len();
        let (start, step) = match key {
            Key::Down => (i, 1),
            Key::Up => (i, n - 1),
            Key::Home => (n - 1, 1),
            Key::End => (0, n - 1),
            _ => return false,
        };
        for d in 1..=n {
            let j = (start + d * step) % n;
            if self.choices[j].run.is_some() {
                focus(j, tx);
                break;
            }
        }
        true
    }
}

fn focus(i: usize, tx: &mut Tx) {
    let key = format!("context-{i}");
    tx.focus(key.clone(), true);
    tx.scroll_into_view(key);
}

fn close(w: &mut Window, tx: &mut Tx) {
    if let Some(p) = w.gestures.popup.take() {
        tx.focus(p.origin, true);
    }
}

pub(crate) fn view(w: &Window, height: f32, t: &Theme) -> Option<El> {
    let popup = w.gestures.popup.as_ref()?;
    let [x, y] = popup.point;
    let mut list = col()
        .key("context-list")
        .w_full()
        .min_h(0.)
        .shrink()
        .gap(1.)
        .scroll(ScrollSpec::default());
    for (i, choice) in popup.choices.iter().enumerate() {
        if choice.line {
            list = list.child(el().h(1.).w_full().fill(t.line));
        }
        let ink = if choice.run.is_some() {
            t.text
        } else {
            t.quiet
        };
        let item = button(&format!("context-{i}"), &choice.label, t)
            .role("menuitem")
            .press_on_return()
            .disabled(choice.run.is_none())
            .w_full()
            .h(26.)
            .justify_start()
            .radius(5.)
            .fill(t.panel)
            .hover_fill(t.over_control)
            .focus_ring(1.5, -1., t.text)
            .child(
                text(choice.label.as_str())
                    .font(t.label())
                    .color(ink)
                    .truncate(),
            )
            .child(el().grow(1.))
            .child(
                text(choice.hint.as_str())
                    .font(theme::small())
                    .color(t.quiet),
            )
            .on_key(move |w: &mut Window, key, tx| {
                w.gestures
                    .popup
                    .as_ref()
                    .is_some_and(|m| m.navigate(i, &key.key, tx))
            })
            .on_press(move |w: &mut Window, tx: &mut Tx| {
                let run = w
                    .gestures
                    .popup
                    .as_mut()
                    .and_then(|m| m.choices.get_mut(i)?.run.take());
                close(w, tx);
                if let Some(run) = run {
                    run(w, tx);
                }
            });
        list = list.child(item);
    }
    Some(
        col()
            .key("context")
            .role("menu")
            .label(popup.title.as_str())
            .anchored_rect_fit([x, y, 0., 0.], Side::Bottom, Align::Start, 2.)
            .anchored_scope(popup.origin.clone())
            .w(258.)
            .max_h((height - 16.).max(84.))
            .padding(6.)
            .gap(4.)
            .radius(10.)
            .fill(t.panel)
            .border(1., t.quiet)
            .modal_tx(true, close)
            .child(
                text(popup.title.as_str())
                    .font(theme::small())
                    .color(t.quiet)
                    .truncate(),
            )
            .child(list),
    )
}
