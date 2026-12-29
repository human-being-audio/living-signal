//! Selecting, drawing and moving on the sheet. A selection box changes
//! what is shown as it moves, and leaves the song alone.

use std::collections::HashSet;

use project::{Hit, Note, Project};
use rune::{Drag, El, Phase, Tx, el};
use timing::Quarters;

use super::{COUNT, Held, Open, beats, edge, row_of, steps_in};
use crate::{Window, selection::key, theme::Theme};

#[derive(Clone, Copy)]
pub(crate) struct Marquee {
    beat: f32,
    height: f32,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Marquee {
    fn of(drag: &Drag, beat: f32, height: f32) -> Self {
        let x = drag.x.clamp(0.0, drag.w);
        let y = drag.y.clamp(0.0, drag.h);
        Self {
            beat,
            height,
            left: drag.start_x.min(x),
            top: drag.start_y.min(y),
            right: drag.start_x.max(x),
            bottom: drag.start_y.max(y),
        }
    }

    pub(super) fn outline(self, theme: &Theme) -> El {
        let width = (self.right - self.left).max(1.0);
        let height = (self.bottom - self.top).max(1.0);
        el().absolute(self.left, self.top)
            .size(width, height)
            .border(1.5, theme.text)
            .a11y_hidden()
    }

    pub(super) fn touches(self, note: &Note) -> bool {
        let x = beats(note.at) * self.beat;
        let y = row_of(note.key.into(), self.height);
        x < self.right
            && x + (beats(note.length) * self.beat).max(3.0) > self.left
            && y < self.bottom
            && y + self.height > self.top
    }

    pub(super) fn extend(self, open: &Open, song: &Project) -> Vec<Hit> {
        let was: HashSet<_> = open.selected.iter().map(key).collect();
        let mut all = open.selected.clone();
        for clip in open.layers(song) {
            for note in &clip.notes {
                if self.touches(note) && !was.contains(&(clip.id, note.number)) {
                    all.push(Hit {
                        clip: clip.id,
                        note: note.clone(),
                    });
                }
            }
        }
        all
    }
}

impl Window {
    /// A plain press selects one note. Shift toggles just that one.
    pub(super) fn choose_note(&mut self, note: &Hit, more: bool) {
        self.arranged.selected.clear();
        let Some(open) = &mut self.open else { return };
        if more {
            open.held = None;
            open.typed.clear();
            if !open.leave(note) {
                open.selected.push(note.clone());
            }
        } else {
            open.select(vec![note.clone()]);
        }
    }
}

/// Pull on the empty sheet to draw, or with Shift to extend the selection.
pub(super) fn draw(window: &mut Window, drag: &mut Drag, _: &mut Tx) {
    let step = window.note_step();
    let Some(open) = &mut window.open else { return };
    let height = open.row_height();
    let alt = drag.press_mods.alt;
    match drag.phase {
        Phase::Down => {
            open.typed.clear();
            if drag.press_mods.shift {
                open.held = Some(Held::Marquee(Marquee::of(drag, open.beat, height)));
                return;
            }
            let at = window.edit_grid.before(drag.x, open.beat, step, alt);
            let down = steps_in(drag.y, height, Quarters::whole(1));
            let key = u8::try_from(i64::from(COUNT) - 1 - down).unwrap_or(0);
            open.held = Some(Held::New {
                at,
                key,
                by: Quarters::ZERO,
                minimum: window.edit_grid.minimum(step, alt),
            });
        }
        Phase::Move => match &mut open.held {
            Some(Held::New { by, .. }) => {
                *by = window.edit_grid.delta(drag.dx, open.beat, step, alt);
            }
            Some(Held::Marquee(area)) => *area = Marquee::of(drag, open.beat, height),
            _ => {}
        },
        Phase::Up if drag.cancelled() => open.held = None,
        Phase::Up => {
            window.arranged.selected.clear();
            if matches!(open.held, Some(Held::Marquee(_))) {
                open.select(
                    Marquee::of(drag, open.beat, height).extend(open, window.studio.project()),
                );
            } else {
                window.drop_notes();
            }
        }
    }
}

/// Pull a note to move the selection, or its end to resize it.
pub(super) fn take(window: &mut Window, note: &Hit, drag: &Drag) {
    if drag.press_mods.cmd {
        window.pull_pin(note, drag);
        return;
    }
    let step = window.note_step();
    let alt = drag.press_mods.alt;
    let more = drag.press_mods.shift;
    match drag.phase {
        Phase::Down => {
            let selected = window.open.as_ref().is_some_and(|open| open.has(note));
            if more || !selected {
                window.choose_note(note, more);
                if more && selected {
                    return;
                }
            }
            window.arranged.selected.clear();
            let Some(open) = &mut window.open else { return };
            open.typed.clear();
            let by = Quarters::ZERO;
            open.pages.press(note);
            open.held = Some(if drag.x >= drag.w - edge(drag.w) {
                Held::Stretch {
                    by,
                    minimum: window.edit_grid.minimum(step, alt),
                }
            } else {
                Held::Move { by, keys: 0 }
            });
        }
        Phase::Move => {
            let Some(open) = &mut window.open else { return };
            let delta = window.edit_grid.delta(drag.dx, open.beat, step, alt);
            #[expect(clippy::cast_possible_truncation, reason = "a place on screen")]
            let up = -(drag.dy / open.row_height()).round() as i64;
            match &mut open.held {
                Some(Held::Move { by, keys }) => (*by, *keys) = (delta, up),
                Some(Held::Stretch { by, .. }) => *by = delta,
                _ => {}
            }
        }
        Phase::Up if drag.cancelled() => {
            if let Some(open) = &mut window.open {
                open.held = None;
            }
        }
        Phase::Up => {
            if !more && drag.dx == 0.0 && drag.dy == 0.0 {
                window.choose_note(note, false);
            } else {
                window.drop_notes();
            }
        }
    }
}
