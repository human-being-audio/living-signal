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
    row: f32,
    viewport: [f32; 2],
}

impl Default for Writing {
    fn default() -> Self {
        Self {
            pitch: 60,
            hover: rune::Live::new([0.0, -2.0 * TALL]),
            at_pointer: rune::LiveText::new(""),
            fit: true,
            row: TALL,
            viewport: [0.0; 2],
        }
    }
}

impl Open {
    pub(crate) fn leave_fit(&mut self) {
        self.writing.fit = false;
    }

    pub(crate) fn fit_if_requested(&mut self, length: Quarters, studio: &studio::Studio) {
        let writing = &self.writing;
        if writing.fit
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
        let pitch = self.writing.pitch;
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
        let pitch = self.writing.pitch;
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
        self.row
    }
}

/// When the chord fits, show the full interval including the accidentals.
/// For very wide jumps favour the selected note or active instrument.
fn register(open: &Open, song: &project::Project, rows: f32, first: bool) -> (u8, u8) {
    let span = |(lo, hi): (u8, u8), key: u8| (lo.min(key), hi.max(key));
    let empty = (u8::MAX, 0);
    let fits = |(lo, hi): (u8, u8)| f32::from(hi.saturating_sub(lo) + 1) * 14. <= rows;
    if let Some(hit) = open.selected.first() {
        let keys = open.selected.iter().map(|h| h.note.key).fold(empty, span);
        return if fits(keys) {
            keys
        } else {
            (hit.note.key, hit.note.key)
        };
    }
    let keys = open
        .layers(song)
        .flat_map(|c| c.notes.iter().map(|n| n.key))
        .fold(empty, span);
    let (lo, hi) = if fits(keys) {
        keys
    } else {
        song.clips[open.clip]
            .notes
            .iter()
            .map(|n| n.key)
            .fold(empty, span)
    };
    let pitch = open.writing.pitch;
    if lo > hi {
        return (pitch, pitch);
    }
    if first {
        return (lo, hi);
    }
    let range = span((lo, hi), pitch);
    if fits(range) { range } else { (pitch, pitch) }
}

/// Lay out the longest source once and project *every* note, pin, cursor
/// and playhead through that scale. A different height never resets zoom.
pub(super) fn resize(window: &mut Window, [width, height]: [f32; 2], tx: &mut Tx) {
    let Some(open) = &mut window.open else { return };
    let song = window.studio.project();
    let Some(clip) = song.clips.get(open.clip) else {
        return;
    };
    let length = open.longest(song);
    let last = open.writing.viewport;
    let first = std::mem::take(&mut open.unseen);
    let rows = (height
        - ruler::HEIGHT
        - pins::LANE
        - if clip.sounds.is_empty() {
            0.
        } else {
            crate::waves::LANE
        })
    .max(1.);
    if !first && (last[0] - width).abs() < 0.5 && (last[1] - height).abs() < 0.5 {
        return;
    }
    if open.held.is_some() {
        return;
    }
    let (low, high) = register(open, song, rows, first);
    if first {
        open.writing.pitch = u8::midpoint(low, high);
        // Keep a long recording at a useful editing scale on opening.
        if last[0] == 0. && beats(length) > 32. {
            open.leave_fit();
        }
    }
    open.writing.viewport = [width, height];
    open.writing.hover.set([0.0, -2.0 * TALL]);
    let max_height = if rows < 180. {
        16.
    } else if rows < 300. {
        20.
    } else {
        TALL
    };
    let old_row = open.row_height();
    let span = f32::from(high - low + 1);
    open.writing.row = max_height.min((rows / span).floor().max(14.));
    open.fit_if_requested(length, &window.studio);
    let row = open.row_height();
    let center = f32::midpoint(f32::from(low), f32::from(high));
    let y = (row_of(center, row) + (row - rows) / 2.).max(0.);
    let y = (y / row).round() * row;
    if first || open.writing.fit || last[0] == 0. {
        open.prepare_scroll(0.);
        tx.scroll_to_instant("notes", 0.0, y);
    } else {
        tx.read_scroll_offset("notes", move |_: &mut Window, scroll, tx| {
            if let Some(scroll) = scroll {
                let [x, top] = scroll.offset;
                let bottom = top + (last[1] - (height - rows)).max(1.);
                // Keep a hand-scrolled register across changes of layout.
                // Reframe a visible selection if it no longer fits here.
                let offscreen = row_of(f32::from(high), old_row) >= bottom
                    || row_of(f32::from(low), old_row) + old_row <= top;
                let here = top * row / old_row;
                let fits = row_of(f32::from(high), row) >= here
                    && row_of(f32::from(low), row) + row <= here + rows;
                let to = if offscreen || fits { here } else { y };
                tx.scroll_to_instant("notes", x, to);
            }
        });
    }
}

pub(super) fn fit(open: &Open, beside: bool, theme: &Theme) -> El {
    let writing = &open.writing;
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

            if open.held.is_some() {
                return;
            }
            open.writing.fit = true;
            open.fit_if_requested(open.longest(window.studio.project()), &window.studio);
            open.prepare_scroll(0.0);
            tx.read_scroll_offset("notes", |_: &mut Window, scroll, tx| {
                if let Some(scroll) = scroll {
                    tx.scroll_to_instant("notes", 0.0, scroll.offset[1]);
                }
            });
            tx.focus("notes", true);
        })
}

fn enter(window: &mut Window, tx: &mut Tx) {
    let minimum = window.note_step();
    let Some(open) = &mut window.open else { return };
    let writing = &open.writing;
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
    let writing = &mut open.writing;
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
            super::layout::close(window, tx);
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
    let key = open.writing.pitch;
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
        open.writing.viewport = [width + KEYS + 1.0, 480.0];
        open.fit_if_requested(Quarters::whole(4), &window.studio);
        assert_eq!(open.head.get(), [slot * width, 0.0]);
    }
}
