//! Clip time puts beat one of each source at the left edge. The active
//! source goes on top so that any note in a unison can be reached.

use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
    rc::Rc,
};

use project::{Clip, Hit, Note};
use rune::{Cursor, El, Key, el};
use studio::{exact_point, key_name, length};
use timing::{Meter, MeterMap};

use super::pages::Page;
use super::{Held, KEY, Open, Window, beats, edge, pins, pulling::take, row_of};
use crate::selection::key;
use crate::theme::{Paint, Theme};

pub(crate) struct Shown {
    pub(crate) hit: Hit,
    pub(crate) selected: bool,
    pub(crate) paint: Paint,
    pub(crate) name: String,
    /// It stays the same while the note is pulled.
    pub(crate) key: String,
    active: bool,
}

/// Keep Tab in clip order. Only notes being pulled come to the front.
pub(super) fn shown(
    window: &Window,
    open: &Open,
    active: &Clip,
    meter: Meter,
    page: Page,
    theme: &Theme,
) -> (Rc<[Shown]>, (i32, i32)) {
    let meters = MeterMap::from(meter);
    let song = window.studio.project();
    let multiple = open.sources.len() > 1;
    let is_new = matches!(open.held, Some(Held::New { .. }));
    let preview = open.timing.is_some() || !matches!(open.held, None | Some(Held::Marquee(_)));
    let selected: HashSet<_> = open.selected.iter().map(key).collect();
    let mut styles = HashMap::new();
    let mut called = HashMap::<String, u32>::new();
    let mut all = Vec::new();
    // Include the part of a selection or preview that cannot be seen.
    let mut span: Option<(i32, i32)> = None;
    let mut include = |note: &Note| {
        let raw = open.lane.read(note);
        let (low, high) = span.get_or_insert((raw, raw));
        *low = (*low).min(raw);
        *high = (*high).max(raw);
    };
    let mut append = |hit: Hit, selected: bool| {
        let note = &hit.note;
        let (paint, title) = styles.entry(hit.clip).or_insert_with(|| {
            if multiple {
                let track = open.sources.track(song, hit.clip);
                let paint = track.map_or_else(|| theme.hushed(), |i| window.paint(Some(i), theme));
                (paint, format!("{}, ", open.sources.title(song, hit.clip)))
            } else {
                (window.paint_of(open.clip, theme), String::new())
            }
        });
        let mut name = format!(
            "{title}{} at {}, {}",
            key_name(note.key),
            exact_point(note.at, &meters),
            length(note.length, meter)
        );
        if note.chance < 1000 {
            let _always = write!(name, ", chance {}%", f64::from(note.chance) / 10.0);
        }
        if let Some(group) = note.rolls_as {
            let _always = write!(name, ", roll group {group}");
        }
        let count = called.entry(name.clone()).or_default();
        *count += 1;
        if *count > 1 {
            let _always = write!(name, ", {count}");
        }
        all.push(Shown {
            active: hit.clip == active.id,
            key: format!("{}-{}", hit.clip, hit.note.number),
            hit,
            paint: *paint,
            selected,
            name,
        });
    };
    for clip in open.layers(song) {
        let stop = open.pages.stops(clip);
        for (i, note) in clip.notes.iter().enumerate() {
            let inside = matches!(open.held,Some(Held::Marquee(area)) if area.touches(note));
            let marked = inside || !is_new && selected.contains(&(clip.id, note.number));
            if marked && preview {
                continue;
            }
            if marked {
                include(note);
            }
            if stop(i) || page.shows(note, open.beat) {
                append(
                    Hit {
                        clip: clip.id,
                        note: note.clone(),
                    },
                    marked,
                );
            }
        }
    }
    if preview {
        for (i, hit) in open.changed(song).into_iter().enumerate() {
            include(&hit.note);
            if !page.shows(&hit.note, open.beat)
                && !is_new
                && !open.pages.following(&hit)
                && (!matches!(open.held, Some(Held::Pin { .. })) || i + 1 != open.selected.len())
            {
                continue;
            }
            append(hit, true);
        }
    }
    let span = span.unwrap_or_else(|| {
        let next = open.next_value();
        (next, next)
    });
    (all.into(), span)
}

/// Dragging, keyboard focus, the pin and the reader all refer
/// to the same snapshot. A note can carry a lot of extra fields.
pub(super) fn note_view(notes: &Rc<[Shown]>, index: usize, open: &Open, theme: &Theme) -> El {
    let scale = open.beat;
    let shown = &notes[index];
    let Shown {
        hit,
        selected,
        name,
        key,
        ..
    } = shown;
    let note = &hit.note;
    let at = self::key(hit);
    let (own, focused) = (Rc::clone(notes), Rc::clone(notes));
    let paint = shown.paint;
    let outline = if *selected { theme.text } else { paint.signal };
    let (x, width) = (
        beats(note.at) * scale,
        (beats(note.length) * scale).max(3.0),
    );
    let grip = selected.then(|| {
        el().absolute((edge(width) - 3.0).max(0.0) / 2.0, 2.0)
            .size(3.0, KEY - 6.0)
            .fill(theme.ground)
            .border(0.75, theme.text)
            .a11y_hidden()
    });
    let handle = el()
        .absolute(width - edge(width), 0.0)
        .size(edge(width), KEY)
        .children(grip)
        .cursor(Cursor::ResizeEw);
    el().key(format!("pitch-{key}"))
        .role("option")
        .label(name.as_str())
        .a11y_value(open.lane.words(open.lane.read(note)))
        .a11y_selected(*selected)
        .focusable(true)
        .on_focus_change(move |window: &mut Window, focused, _| {
            if let Some(open) = &mut window.open {
                open.pages.focus(at, focused);
            }
        })
        .focus_ring(1.5, 0.0, theme.text)
        .absolute(x, row_of(note.key.into()))
        .size(width, KEY)
        .clip_rounded(2.0)
        .fill(if shown.active { paint.idle } else { theme.well })
        .border(1.0, if shown.active { theme.ground } else { outline })
        .cursor(Cursor::Pointer)
        .children(
            shown
                .active
                .then(|| pins::inside(note, *selected, KEY - 2.0, (paint, theme))),
        )
        .child(handle)
        .on_key(move |window: &mut Window, key, tx| {
            if key.key != Key::Enter {
                return false;
            }
            if !tx.key_repeat() {
                window.choose_note(&focused[index].hit, key.mods.shift);
            }
            true
        })
        .on_drag(move |window: &mut Window, drag, tx| {
            let before = window.studio.undo_step();
            take(window, &own[index].hit, drag);
            window.keep_roll_focus(before, tx);
        })
}
