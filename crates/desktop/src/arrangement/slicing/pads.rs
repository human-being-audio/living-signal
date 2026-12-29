//! The same one-shot from a pointer, a key, an accessibility press or
//! a controller. Only the sixteen visible keys change when turning a page.

use std::collections::{HashMap, HashSet};

use model::Source;
use project::{Does, Pad, PadBank};
use rune::{Align, El, HasPopup, Key, KeyEvent, Side, Tx, col, el, row, text};
use studio::{Command, Gesture, Studio};

use super::{
    Id, Stage, Theme, Window, button,
    panel::{arrow, word},
};
use crate::{shape, theme, transport};

const OPENER: &str = "show-slice-pads";
const KEYS: &[u8; 16] = b"1234qwerasdfzxcv";
const PAGE: usize = KEYS.len();

pub(crate) struct Playing {
    opened: u64,
    id: Id,
    index: usize,
    page: usize,
    mapping: bool,
    clips: HashMap<Id, usize>,
}

impl Playing {
    pub(super) fn new(window: &Window, id: Option<Id>) -> Option<Self> {
        let banks = &window.studio.project().banks;
        let index = match id {
            Some(id) => banks.iter().position(|b| b.id == id)?,
            None => banks.len().checked_sub(1)?,
        };
        Some(Self {
            opened: window.studio.opened(),
            id: banks[index].id,
            index,
            page: 0,
            mapping: window.stage == Stage::Map,
            clips: window
                .studio
                .project()
                .clips
                .iter()
                .enumerate()
                .map(|(i, c)| (c.id, i))
                .collect(),
        })
    }

    pub(super) fn current(&mut self, studio: &Studio) -> bool {
        let banks = &studio.project().banks;
        if studio.opened() != self.opened {
            return false;
        }
        if banks.get(self.index).is_none_or(|b| b.id != self.id) {
            let Some(index) = banks.iter().position(|b| b.id == self.id) else {
                return false;
            };
            self.index = index;
        }
        self.page = self
            .page
            .min(banks[self.index].pads.len().saturating_sub(1) / PAGE);
        true
    }

    fn bank<'a>(&self, window: &'a Window) -> Option<&'a PadBank> {
        window
            .studio
            .project()
            .banks
            .get(self.index)
            .filter(|b| b.id == self.id)
    }

    pub(super) fn focus_first(&self, window: &Window, tx: &mut Tx) {
        if let Some(pad) = self.bank(window).and_then(|b| b.pads.get(self.page * PAGE)) {
            tx.focus(key(pad.id), true);
        }
    }

    fn turn(window: &mut Window, tx: &mut Tx, bank: bool, later: bool) {
        let Some(p) = &mut window.arranged.pads else {
            return;
        };
        let banks = &window.studio.project().banks;
        let by = if later { 1 } else { -1 };
        if bank {
            p.index = p
                .index
                .saturating_add_signed(by)
                .min(banks.len().saturating_sub(1));
            p.id = banks[p.index].id;
            p.page = 0;
        } else {
            let pages = banks[p.index].pads.len().div_ceil(PAGE);
            p.page = p
                .page
                .saturating_add_signed(by)
                .min(pages.saturating_sub(1));
        }
        window.act(Command::Learn(None));
        if let Some(p) = &window.arranged.pads {
            p.focus_first(window, tx);
        }
    }
}

fn key(id: Id) -> String {
    format!("slice-pad-{id}")
}

fn close(window: &mut Window, tx: &mut Tx) {
    window.arranged.pads = None;
    window.act(Command::Learn(None));
    tx.focus(OPENER, true);
}

pub(crate) fn open_pads(window: &mut Window, tx: &mut Tx) {
    if let Some(p) = Playing::new(window, None) {
        p.focus_first(window, tx);
        window.arranged.pads = Some(p);
    }
}

pub(crate) fn opener(window: &Window, theme: &Theme) -> Option<El> {
    (!window.studio.project().banks.is_empty()).then(|| {
        button(OPENER, "Show slice pads", theme)
            .press_on_return()
            .px(6.0)
            .has_popup(HasPopup::Dialog)
            .expanded(window.arranged.pads.is_some())
            .help("Play slices from the computer keyboard or a controller")
            .child(text("Pads").font(theme::label()).color(theme.text))
            .on_press(open_pads)
    })
}

fn press(window: &mut Window, id: Id) {
    if window.arranged.pads.as_ref().is_some_and(|p| p.mapping) {
        window.act(Command::Learn(Some(Does::Hit(id))));
    } else {
        window.act(Command::Perform(Gesture::Hit(id)));
    }
}

pub(super) fn keys(window: &mut Window, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(p) = &window.arranged.pads else {
        return false;
    };
    if event.is_command('z') {
        close(window, tx);
        if !tx.key_repeat() {
            window.act(if event.mods.shift {
                Command::Redo
            } else {
                Command::Undo
            });
        }
        return true;
    }
    if event.is_command('p') && event.mods.shift {
        close(window, tx);
        return true;
    }
    let learning = window.studio.learning();
    match &event.key {
        Key::Escape if learning.is_some() => window.act(Command::Learn(None)),
        Key::Delete | Key::Backspace if learning.is_some() => {
            if let Some(does) = learning {
                window.act(Command::Learn(None));
                window.act(Command::Unmap(does));
            }
        }
        Key::Text(word) if !event.mods.cmd => {
            if tx.key_repeat() {
                return true;
            }
            match word.as_str() {
                " " => window.act(Command::PlayOrStop),
                "b" | "B" if window.studio.is_playing() => {
                    window.act(Command::Perform(Gesture::BackToArrangement(None)));
                }
                "[" | "]" => Playing::turn(window, tx, event.mods.shift, word == "]"),
                "{" | "}" => Playing::turn(window, tx, true, word == "}"),
                _ => {
                    let [letter] = word.as_bytes() else {
                        return false;
                    };
                    let Some(index) = KEYS.iter().position(|&k| k == letter.to_ascii_lowercase())
                    else {
                        return false;
                    };
                    let pad = p
                        .bank(window)
                        .and_then(|b| b.pads.get(p.page * PAGE + index));
                    if let Some(pad) = pad {
                        tx.focus(key(pad.id), true);
                        press(window, pad.id);
                    }
                }
            }
        }
        _ => return matches!(event.key, Key::Command(_)),
    }
    true
}

fn direction(earlier: bool, bank: bool, enabled: bool, theme: &Theme) -> El {
    let name = match (earlier, bank) {
        (true, true) => "Previous slice bank",
        (false, true) => "Next slice bank",
        (true, false) => "Previous pad page",
        (false, false) => "Next pad page",
    };
    arrow(
        &format!("slice-bank-{earlier}-{bank}"),
        name,
        earlier,
        enabled,
        theme,
    )
    .on_press(move |w: &mut Window, tx: &mut Tx| Playing::turn(w, tx, bank, !earlier))
}

fn heading(window: &Window, p: &Playing, bank: &PadBank, theme: &Theme) -> El {
    let count = window.studio.project().banks.len();
    let number = format!("{} of {count}", p.index + 1);
    let mut title = row()
        .w_full()
        .items_center()
        .gap(5.0)
        .child(text("Slice pads").font(theme::title()).color(theme.text))
        .child(
            text(bank.name.as_str())
                .font(theme::label())
                .color(theme.quiet)
                .truncate()
                .shrink(),
        )
        .child(el().grow(1.0));
    if count > 1 {
        title = title
            .child(direction(true, true, p.index > 0, theme))
            .child(text(number).font(theme::label()).color(theme.text))
            .child(direction(false, true, p.index + 1 < count, theme));
    }
    title.child(word("pads-close", "Close slice pads", "Close", true, theme).on_press(close))
}

fn cell(window: &Window, pad: &Pad, index: usize, active: bool, height: f32, theme: &Theme) -> El {
    let id = pad.id;
    let keycap = char::from(KEYS[index % PAGE]).to_ascii_uppercase();
    let number = index + 1;
    let note = window.mapped(Does::Hit(id));
    let learning = window.studio.learning() == Some(Does::Hit(id));
    let name = format!("Slice {number}");
    let length = studio::span(timing::Quarters::ZERO, pad.length, window.studio.meters());
    let subtitle = if learning {
        "Listening"
    } else if !note.is_empty() {
        &note
    } else if pad.sounds.is_empty() {
        "Rest"
    } else {
        &length
    };
    let detail = if subtitle == length {
        format!("Key {keycap}, {length}")
    } else {
        format!("Key {keycap}, {length}, {subtitle}")
    };
    let paint = window
        .studio
        .project()
        .tracks
        .iter()
        .position(|t| pad.sounds.first().is_some_and(|s| s.track == t.id))
        .map_or_else(|| theme.hushed(), |track| window.paint(Some(track), theme));
    let color = if active { paint.ink } else { theme.text };
    let bottom = text(subtitle)
        .font(theme::small())
        .truncate()
        .color(if active { color } else { theme.quiet });
    let drawing = (height >= 44.0 && !learning && note.is_empty())
        .then(|| {
            let clip = pad.sounds.first()?.clip;
            let index = *window.arranged.pads.as_ref()?.clips.get(&clip)?;
            let source = window
                .studio
                .project()
                .clips
                .get(index)
                .filter(|c| c.id == clip)?;
            let colors = if active {
                (paint.signal, paint.ink)
            } else {
                (paint.idle, paint.drawn)
            };
            crate::waves::pad(window, source, (88.0, height - 30.0), colors)
        })
        .flatten();
    let head = row()
        .w_full()
        .items_center()
        .gap(4.0)
        .child(
            text(format!("{number:02}"))
                .font(theme::title())
                .color(color),
        )
        .children(active.then(|| shape::play(color)))
        .child(el().grow(1.0))
        .child(text(keycap.to_string()).font(theme::label()).color(color));
    let mut cell = button(&key(id), &name, theme)
        .h(height)
        .px(8.0)
        .grow(1.0)
        .press_on_return()
        .help(detail.as_str())
        .description(detail)
        .a11y_value(if active { "Playing" } else { subtitle })
        .fill(if active { paint.signal } else { paint.idle })
        .hover_fill(if active {
            paint.signal
        } else {
            paint.over_idle
        })
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(head)
                .children((height >= 44.0).then_some(drawing.unwrap_or(bottom))),
        )
        .on_press(move |w: &mut Window| press(w, id));
    if learning {
        cell = cell.border(1.5, theme.text);
    }
    cell
}

fn playing(window: &Window) -> HashSet<Id> {
    let clips = &window.studio.project().clips;
    let tracks = window.studio.now().into_iter().flat_map(|now| &now.tracks);
    tracks
        .filter_map(|t| match t.source {
            Source::Launcher(clip) => Some(clips.get(clip.get() as usize)?.id),
            _ => None,
        })
        .collect()
}

fn actions(window: &Window, p: &Playing, theme: &Theme) -> El {
    let mapping = p.mapping;
    let bank = p.id;
    let play = if window.studio.is_playing() {
        "Stop"
    } else {
        "Play"
    };
    let help = "Hands all tracks back at the next bar";
    row()
        .w_full()
        .items_center()
        .gap(5.0)
        .child(
            word("pads-play", play, play, true, theme)
                .on_press(|w: &mut Window| w.act(Command::PlayOrStop)),
        )
        .child(
            word(
                "pads-back",
                "Back to Arrangement",
                "Back to Arrangement",
                window.studio.is_playing(),
                theme,
            )
            .help(help)
            .description_static(help)
            .on_press(|w: &mut Window| w.act(Command::Perform(Gesture::BackToArrangement(None)))),
        )
        .child(
            word(
                "pads-capture",
                "Capture",
                "Capture",
                window.studio.can_capture(),
                theme,
            )
            .on_press(|w: &mut Window| w.act(Command::Capture)),
        )
        .child(el().grow(1.0))
        .child(
            word("pads-map", "Map slice pads", "Map", true, theme)
                .checked(mapping)
                .fill(if mapping { theme.on } else { theme.well })
                .on_press(|w: &mut Window| {
                    if let Some(p) = &mut w.arranged.pads {
                        p.mapping = !p.mapping;
                    }
                    w.act(Command::Learn(None));
                }),
        )
        .child(
            word(
                "pads-delete",
                "Delete slice bank",
                "Delete bank",
                true,
                theme,
            )
            .help("Keep the Arrangement and any captured slices")
            .on_press(move |w: &mut Window, tx: &mut Tx| {
                close(w, tx);
                w.act(Command::Edit(project::Edit::RemoveBank(bank)));
                if w.studio.project().banks.is_empty() {
                    tx.focus("show-Arrangement", true);
                }
            }),
        )
}

pub(super) fn view(window: &Window, room: f32, theme: &Theme) -> Option<El> {
    let p = window.arranged.pads.as_ref()?;
    let bank = p.bank(window)?;
    let height = ((room - 212.0) / 4.0).clamp(29.0, 70.0);
    let pages = bank.pads.len().div_ceil(PAGE);
    let mut panel = transport::list("slice-bank", OPENER, (Side::Bottom, Align::Start), theme)
        .role("dialog")
        .label("Slice pads")
        .w(462.0)
        .gap(6.0)
        .modal_tx(true, close)
        .child(heading(window, p, bank, theme));
    let active = playing(window);
    for line in 0..4 {
        let mut strip = row().w_full().gap(5.0);
        let start = p.page * PAGE + line * 4;
        if start >= bank.pads.len() {
            break;
        }
        for i in start..start + 4 {
            let one = bank.pads.get(i).map_or_else(
                || el().grow(1.0),
                |pad| {
                    let on = pad.sounds.iter().any(|s| active.contains(&s.clip));
                    cell(window, pad, i, on, height, theme)
                },
            );
            strip = strip.child(one.w(0.0));
        }
        panel = panel.child(strip);
    }
    let message = if p.mapping {
        if window.studio.learning().is_some() {
            "Play a MIDI note, or Delete to unmap."
        } else {
            "Choose a slice to map to a controller."
        }
    } else if window.studio.can_capture() {
        "Capture keeps the performance."
    } else {
        "Use the keys on the pads. Space starts and stops."
    };
    let mut status = row().w_full().items_center().gap(4.0).child(
        text(message)
            .key("pads-help")
            .role("status")
            .font(theme::label())
            .color(theme.quiet)
            .shrink()
            .truncate(),
    );
    if pages > 1 {
        let page = format!("{} of {pages}", p.page + 1);
        status = status
            .child(el().grow(1.0))
            .child(direction(true, false, p.page > 0, theme))
            .child(text(page).font(theme::label()).color(theme.text))
            .child(direction(false, false, p.page + 1 < pages, theme));
    }
    Some(panel.child(status).child(actions(window, p, theme)))
}
