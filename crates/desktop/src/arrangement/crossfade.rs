//! A draft for the two selected clips. The control and both pictures
//! are in playback frames, even when the files have different rates.

mod panel;
pub(crate) use panel::view;

use project::CrossfadePlan;
use rune::{Key, KeyEvent, Tx};

use super::{Placed, Window, actions::KEY};
use crate::{
    selection::Revision,
    sound_edits::{duration, parse},
};

const LENGTH: &str = "crossfade-length";

pub(crate) struct Preview {
    plan: CrossfadePlan,
    selection: [Placed; 2],
    revision: Revision,
    length: u64,
    frames: bool,
    typed: Option<String>,
}

impl Preview {
    fn new(window: &Window) -> Result<Self, &'static str> {
        let song = window.studio.project();
        let revision = window.revision();
        let selected = &window.arranged.selected;
        let plan = song.crossfade(selected, revision.rate)?;
        let selection = selected
            .as_slice()
            .try_into()
            .map_err(|_| "Select the clips again")?;
        let ten_ms = (u64::from(revision.rate) + 50) / 100;
        let length = plan
            .length()
            .unwrap_or_else(|| ten_ms.clamp(2, plan.limit()));
        Ok(Self {
            plan,
            selection,
            revision,
            length,
            frames: false,
            typed: None,
        })
    }

    fn current(&self, window: &Window) -> bool {
        self.revision == window.revision()
            && self
                .selection
                .iter()
                .zip(&window.arranged.selected)
                .all(|((_, before), (_, after))| before.id == after.id)
            && self.selection == window.arranged.selected.as_slice()
    }

    fn shown(&self) -> Option<u64> {
        self.typed.as_deref().map_or(Some(self.length), |v| {
            parse(v, self.revision.rate, self.frames)
        })
    }

    fn valid(&self) -> Option<u64> {
        self.shown().filter(|n| (2..=self.plan.limit()).contains(n))
    }

    fn ready(&self) -> Option<u64> {
        self.valid().filter(|&n| self.plan.length() != Some(n))
    }

    fn set(&mut self, value: u64) {
        self.length = value.clamp(2, self.plan.limit());
        self.typed = None;
    }

    fn step(&mut self, by: i32, fine: bool) {
        let unit = if fine || self.frames {
            1
        } else {
            i64::from(self.revision.rate.div_ceil(1_000))
        };
        let now = self.shown().unwrap_or(self.length);
        self.set(now.saturating_add_signed(i64::from(by) * unit));
    }

    fn type_value(&mut self, input: Option<&str>) {
        let mut value = self.typed.take().unwrap_or_default();
        if let Some(input) = input {
            if value.len() + input.len() <= 14 {
                value.push_str(input);
            }
        } else {
            value.pop();
        }
        self.typed = (!value.is_empty()).then_some(value);
    }

    fn value(&self) -> String {
        if let Some(n) = self.shown() {
            let time = duration(n, self.revision.rate);
            if self.frames {
                format!("{n} frames · {time}")
            } else {
                format!("{time} · {n} frames")
            }
        } else {
            "Enter a duration".into()
        }
    }
}

impl Window {
    pub(crate) fn tidy_crossfade(&mut self) {
        if self
            .arranged
            .crossfade
            .as_ref()
            .is_some_and(|p| !p.current(self))
        {
            self.arranged.crossfade = None;
        }
    }

    /// Preview the first two clips of this track without moving the playhead.
    pub fn show_crossfade(&mut self, track: usize) {
        self.show_arrangement();
        let Some(line) = self.studio.project().tracks.get(track) else {
            return;
        };
        self.arranged.selected = line
            .placements
            .iter()
            .take(2)
            .map(|&p| (track, p))
            .collect();
        self.arranged.crossfade = Preview::new(self).ok();
    }
}

pub(super) fn open(window: &mut Window, tx: &mut Tx) {
    match Preview::new(window) {
        Ok(draft) => {
            window.arranged.crossfade = Some(draft);
            tx.focus(LENGTH, true);
        }
        Err(why) => window.studio.report(why.into()),
    }
}

pub(crate) fn close(window: &mut Window, tx: &mut Tx) {
    window.arranged.crossfade = None;
    tx.focus(KEY, true);
}

fn commit(window: &mut Window, tx: &mut Tx, remove: bool) {
    let Some(p) = &window.arranged.crossfade else {
        return;
    };
    if !p.current(window) {
        close(window, tx);
        return;
    }
    let frames = if remove {
        0
    } else if let Some(n) = p.ready() {
        n
    } else {
        return;
    };
    let edit = p.plan.edit(frames);
    close(window, tx);
    window.change_sources(edit, tx);
}

fn press(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(p) = &mut window.arranged.crossfade else {
        return false;
    };
    match &key.key {
        Key::Text(s)
            if !key.mods.cmd
                && !s.is_empty()
                && s.bytes().all(|c| c.is_ascii_digit() || c == b'.') =>
        {
            p.type_value(Some(s));
        }
        Key::Backspace => p.type_value(None),
        Key::Left | Key::Down if key.mods.shift => p.step(-1, true),
        Key::Right | Key::Up if key.mods.shift => p.step(1, true),
        Key::Enter => commit(window, tx, false),
        _ => return false,
    }
    true
}
