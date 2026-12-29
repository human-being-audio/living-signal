//! Enter the first notes directly into the roll. A key press and
//! drawing a note use the same gesture, selection and undo history.

use project::{Clip, Hit, Note};
use rune::{El, Key, KeyEvent, Tx, el, text};
use studio::{exact_point, key_name};
use timing::{MeterMap, Quarters};

use super::{COUNT, Held, KEYS, Open, TALL, Window, beats, pins, row_of, ruler};
use crate::{
    glyph,
    theme::{self, Theme},
    transport::button,
};

pub(super) struct Writing {
    pub(super) pitch: u8,
    pub(super) hover: rune::Live<[f32; 2]>,
    pub(super) at_pointer: rune::LiveText,
    fit: bool,
    viewport: [f32; 2],
}

impl Default for Writing {
    fn default() -> Self {
        Self {
            pitch: 60,
            hover: rune::Live::new([0.0, -2.0 * TALL]),
            at_pointer: rune::LiveText::new(""),
            fit: true,
            viewport: [0.0; 2],
        }
    }
}

impl Open {
    pub(crate) fn leave_fit(&mut self) {
        if let Some(writing) = &mut self.writing {
            writing.fit = false;
        }
    }

    pub(crate) fn fit_if_requested(&mut self, length: Quarters, studio: &studio::Studio) {
        if let Some(writing) = &self.writing
            && writing.fit
            && writing.viewport[0] > KEYS
            && self.held.is_none()
            && length > Quarters::ZERO
        {
            self.beat = ((writing.viewport[0] - KEYS - 1.0) / beats(length)).clamp(8.0, 4096.0);
            self.place_head(studio);
        }
    }

    /// Keep the outline, readout and spoken position together. The last
    /// note can only use the part of the step that is inside the clip.
    pub(super) fn entry(&self, window: &Window) -> Option<(u8, Quarters, Quarters)> {
        let pitch = self.writing.as_ref()?.pitch;
        if let Some(one) = self.selected.first() {
            let note = &one.note;
            return Some((note.key, note.at, note.length));
        }
        let clip = window.studio.project().clips.get(self.clip)?;
        let room = clip.length.minus(self.cursor).ok()?.max(Quarters::ZERO);
        let length = self.next.length.max(window.note_step()).min(room);
        Some((pitch, self.cursor, length))
    }

    fn at_cursor<'a>(&self, clip: &'a Clip) -> Option<&'a Note> {
        let pitch = self.writing.as_ref()?.pitch;
        clip.notes.iter().find(|note| {
            note.key == pitch
                && note.at <= self.cursor
                && note.at.plus(note.length).is_ok_and(|to| self.cursor < to)
        })
    }
}

pub(super) fn layout(scroll: El, window: &Window, open: &Open) -> El {
    let Some((pitch, point, length)) = open.entry(window) else {
        return scroll;
    };
    let meter = window.clip_meter();
    let value = if open.selected.len() > 1 {
        format!("{} selected", open.selected.len())
    } else {
        format!(
            "{} at {}, {}",
            key_name(pitch),
            exact_point(point, &MeterMap::from(meter)),
            studio::length(length, meter)
        )
    };
    scroll
        .a11y_value(value)
        .on_layout_tx(|window: &mut Window, [_, _, w, h], tx| {
            resize(window, [w, h], tx);
        })
}

impl Writing {
    pub(super) const fn row_height(&self) -> f32 {
        if self.viewport[1] < 256.0 { 16.0 } else { TALL }
    }
}

/// Size the roll before it opens, then listen to its scroll viewport for
/// changes. This way even a key pressed on the first frame sees the bar.
pub(super) fn resize(window: &mut Window, [width, height]: [f32; 2], tx: &mut Tx) {
    let Some(open) = &mut window.open else { return };
    let Some(writing) = &mut open.writing else {
        return;
    };
    let Some(clip) = window.studio.project().clips.get(open.clip) else {
        return;
    };
    let last = writing.viewport;
    writing.viewport = [width, height];
    if (last[0] - width).abs() >= 0.5 || (last[1] - height).abs() >= 0.5 {
        writing.hover.set([0.0, -2.0 * TALL]);
    }
    if (last[1] - height).abs() >= 0.5 && open.held.is_none() {
        let pitch = open
            .selected
            .first()
            .map_or(writing.pitch, |hit| hit.note.key);
        let rows = height - ruler::HEIGHT - pins::LANE;
        let row = writing.row_height();
        let y = (row_of(f32::from(pitch), row) + (row - rows) / 2.0).max(0.0);
        // Start on a whole key. Free scrolling is unchanged.
        let y = (y / row).round() * row;
        if writing.fit || last[1] == 0.0 {
            tx.scroll_to_instant("notes", 0.0, y);
        } else {
            tx.read_scroll_offset("notes", move |_: &mut Window, scroll, tx| {
                if let Some(scroll) = scroll {
                    tx.scroll_to_instant("notes", scroll.offset[0], y);
                }
            });
        }
    }
    open.fit_if_requested(clip.length, &window.studio);
}

pub(super) fn fit(open: &Open, beside: bool, theme: &Theme) -> Option<El> {
    let writing = open.writing.as_ref()?;
    Some(
        button("fit-clip", "Fit clip", theme)
            .press_on_return()
            .checked(writing.fit)
            .help("Fit clip")
            .h(if beside { 32.0 } else { 24.0 })
            .gap(5.0)
            .radius(theme.edge(5.0))
            .press_fill(theme.on)
            .children(beside.then(|| glyph::fit(theme.text)))
            .fill(if writing.fit { theme.on } else { theme.control })
            .child(text("Fit").font(theme.label()).color(theme.text))
            .on_press(|window: &mut Window, tx: &mut Tx| {
                let Some(open) = &mut window.open else { return };
                let Some(writing) = &mut open.writing else {
                    return;
                };
                if open.held.is_some() {
                    return;
                }
                writing.fit = true;
                open.fit_if_requested(
                    window.studio.project().clips[open.clip].length,
                    &window.studio,
                );
                open.prepare_scroll(0.0);
                tx.read_scroll_offset("notes", |_: &mut Window, scroll, tx| {
                    if let Some(scroll) = scroll {
                        tx.scroll_to_instant("notes", 0.0, scroll.offset[1]);
                    }
                });
                tx.focus("notes", true);
            }),
    )
}

fn enter(window: &mut Window, tx: &mut Tx) {
    let minimum = window.note_step();
    let Some(open) = &mut window.open else { return };
    let Some(writing) = &open.writing else { return };
    let Some(clip) = window.studio.project().clips.get(open.clip) else {
        return;
    };
    if open.held.is_some() || !open.selected.is_empty() || open.cursor >= clip.length {
        return;
    }
    if let Some(note) = open.at_cursor(clip) {
        let hit = Hit {
            clip: clip.id,
            note: note.clone(),
        };
        window.choose_note(&hit, false);
    } else {
        open.held = Some(Held::New {
            at: open.cursor,
            key: writing.pitch,
            by: Quarters::ZERO,
            minimum,
        });
        window.drop_notes();
    }
    tx.focus("notes", true);
}

pub(super) fn press(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    if key.mods.cmd
        || key.mods.alt
        || key.mods.ctrl
        || key.mods.logo
        || tx.focused() != Some("notes")
        || window.naming.is_on()
        || window.menu.is_some()
        || window.is_searching()
    {
        return false;
    }
    move_or_edit(window, key, tx)
}

pub(super) fn move_or_edit(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    let step = window.note_step();
    let Some(open) = &mut window.open else {
        return false;
    };
    let Some(writing) = &mut open.writing else {
        return false;
    };
    if open.held.is_some() || open.timing.is_some() {
        return false;
    }
    if !open.selected.is_empty() {
        let used = window.press_on_notes(key);
        if used {
            reveal(window, tx);
        }
        return used;
    }
    if key.key == Key::Escape {
        if !tx.key_repeat() {
            super::first::close(window, tx);
        }
        return true;
    }
    let Some(clip) = window.studio.project().clips.get(open.clip) else {
        return false;
    };
    if key.mods.shift && matches!(key.key, Key::Left | Key::Right) {
        let old = open.next.length;
        let length = if key.key == Key::Left {
            old.minus(step)
        } else {
            old.plus(step)
        };
        open.next.length = length.unwrap_or(old).max(step).min(clip.length);
        reveal(window, tx);
        return true;
    }
    if key.mods.shift {
        return false;
    }
    match key.key {
        Key::Enter => {
            if !tx.key_repeat() {
                enter(window, tx);
            }
            return true;
        }
        Key::Up => writing.pitch = writing.pitch.saturating_add(1).min(COUNT - 1),
        Key::Down => writing.pitch = writing.pitch.saturating_sub(1),
        Key::Left => {
            open.cursor = open
                .cursor
                .minus(step)
                .unwrap_or_default()
                .max(Quarters::ZERO);
        }
        Key::Right => {
            if let Ok(next) = open.cursor.plus(step)
                && next < clip.length
            {
                open.cursor = next;
            }
        }
        _ => return false,
    }
    reveal(window, tx);
    true
}

fn reveal(window: &Window, tx: &mut Tx) {
    let Some(open) = &window.open else { return };
    let Some((pitch, point, length)) = open.entry(window) else {
        return;
    };
    let at = beats(point) * open.beat;
    let end = at + (beats(length) * open.beat).max(3.0) + 1.0;
    tx.read_scroll_offset("notes", move |window: &mut Window, scroll, tx| {
        let Some(scroll) = scroll else { return };
        let [left, top] = scroll.offset;
        let Some(open) = &mut window.open else { return };
        let row = open.row_height();
        let y = row_of(f32::from(pitch), row);
        let w = (scroll.viewport[0] - KEYS).max(1.0);
        let h = (scroll.viewport[1] - ruler::HEIGHT - pins::LANE).max(row);
        let x = left.clamp((end - w).min(at), at).clamp(0.0, scroll.max[0]);
        let y = top.clamp((y + row - h).min(y), y).clamp(0.0, scroll.max[1]);
        if (x - left).abs() > f32::EPSILON || (y - top).abs() > f32::EPSILON {
            open.prepare_scroll(x);
            tx.scroll_to_instant("notes", x, y);
        }
    });
}

pub(super) fn marker(window: &Window, open: &Open, theme: &Theme) -> Option<El> {
    if open.held.is_some() || !open.selected.is_empty() {
        return None;
    }
    let (pitch, point, step) = open.entry(window)?;
    if step <= Quarters::ZERO {
        return None;
    }
    let x = beats(point) * open.beat;
    let y = row_of(f32::from(pitch), open.row_height());
    Some(
        el().absolute(x, y)
            .size((beats(step) * open.beat).max(3.0), open.row_height())
            .radius(theme.edge(4.0))
            .border(1.5, theme.text)
            .items_center()
            .justify_center()
            .children(
                (beats(step) * open.beat >= 30.0
                    && open
                        .at_cursor(&window.studio.project().clips[open.clip])
                        .is_none())
                .then(|| glyph::add(theme.text)),
            )
            .a11y_hidden(),
    )
}

pub(super) fn action(window: &Window, open: &Open, theme: &Theme) -> El {
    let clip = &window.studio.project().clips[open.clip];
    let meters = MeterMap::from(window.clip_meter());
    let key = open.writing.as_ref().map_or(60, |w| w.pitch);
    let at = open.cursor;
    let point = exact_point(at, &meters);
    if open.selected.is_empty() {
        let select = open.at_cursor(clip).is_some();
        let label = if select { "Select note" } else { "Add note" };
        button("note-enter", label, theme)
            .press_on_return()
            .description(format!("{} at {point}. Enter", key_name(key)))
            .disabled(at >= clip.length)
            .size(132.0, 32.0)
            .radius(theme.edge(6.0))
            .fill(theme.text)
            .press_fill(theme.quiet)
            .hover_fill(theme.over_key())
            .gap(6.0)
            .children((!select).then(|| glyph::add(theme.well)))
            .child(text(label).font(theme.label()).color(theme.well))
            .child(el().grow(1.0).min_w(1.0))
            .child(
                rune::row()
                    .px(5.0)
                    .h(20.0)
                    .items_center()
                    .border(1.0, theme.well.alpha(0.38))
                    .radius(theme.edge(4.0))
                    .child(text("Enter").font(theme.keycap()).color(theme.well)),
            )
            .on_press(enter)
    } else {
        let count = open.selected.len();
        button("leave-selection", "Clear note selection", theme)
            .press_on_return()
            .help("Clear note selection (Esc)")
            .size(132.0, 32.0)
            .radius(theme.edge(6.0))
            .press_fill(theme.on)
            .gap(6.0)
            .child(glyph::close(theme.text))
            .child(
                text(format!("{count} selected"))
                    .font(theme.label())
                    .color(theme.text),
            )
            .child(el().grow(1.0))
            .child(text("Esc").font(theme::small()).color(theme.quiet))
            .on_press(|w: &mut Window, tx: &mut Tx| {
                if let Some(open) = &mut w.open {
                    open.select(vec![]);
                }
                reveal(w, tx);
                tx.focus("notes", true);
            })
    }
}

#[test]
fn fitting_a_playing_bar_moves_its_head_before_the_next_sound_report() {
    use studio::{Command, Gesture, Rehearsal, Studio};

    let room = Rehearsal::default();
    let mut window = Window::new(Studio::new(
        project::Project::default(),
        Box::new(room.clone()),
    ));
    window.first_clip();
    window.act(Command::Perform(Gesture::LaunchScene(0)));
    for _ in 0..100 {
        room.wait(480);
        window.look();
    }
    let slot = window.studio.progress(0).expect("the clip is playing");
    assert!((0.49..=0.5).contains(&slot), "{slot}");
    let open = window.open.as_mut().unwrap();
    for width in [1024.0, 640.0] {
        open.writing.as_mut().unwrap().viewport = [width + KEYS + 1.0, 480.0];
        open.fit_if_requested(Quarters::whole(4), &window.studio);
        assert_eq!(open.head.get(), [slot * width, 0.0]);
    }
}
