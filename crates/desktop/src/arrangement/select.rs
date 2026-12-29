//! Selection in the same coordinates as the song. Lanes below each
//! track take space but never become destinations for clips.

use std::collections::HashSet;

use project::Edit;
use rune::{Drag, El, Phase, el};
use studio::{Command, exact_point};
use timing::Quarters;

use super::{HEADER, Placed, ROW, RULER, SLIP, Snap, Theme, Window, beats, count, lane};

pub(super) struct Marquee {
    original: Vec<Placed>,
    more: bool,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Marquee {
    pub(super) fn outline(&self, window: &Window, theme: &Theme) -> El {
        let y = RULER + lane::height(window) + self.top;
        el().absolute(HEADER + self.left, y)
            .size(
                (self.right - self.left).max(1.0),
                (self.bottom - self.top).max(1.0),
            )
            .border(1.5, theme.text)
            .a11y_hidden()
    }

    fn selection(&self, window: &Window) -> Vec<Placed> {
        let beat = window.arranged.beat();
        let mut chosen = if self.more {
            self.original.clone()
        } else {
            vec![]
        };
        let was: HashSet<_> = chosen.iter().map(|(_, p)| p.id).collect();
        let mut y = 0.0;
        for (track, row) in window.studio.project().tracks.iter().enumerate() {
            if y > self.bottom {
                break;
            }
            if y + ROW > self.top {
                let meets = |p: &&project::Placement| {
                    let x = beats(p.at) * beat;
                    x < self.right
                        && x + (beats(p.length) * beat).max(3.0) > self.left
                        && !was.contains(&p.id)
                };
                chosen.extend(row.placements.iter().filter(meets).map(|&p| (track, p)));
            }
            y += height(window, track);
        }
        chosen
    }
}

fn height(window: &Window, track: usize) -> f32 {
    ROW + lane::DRAWN * count(window.lanes_of(track).len())
}

fn top(window: &Window, track: usize) -> f32 {
    (0..track).map(|i| height(window, i)).sum()
}

/// Where a pointer that started in this track is now. In a gap between
/// tracks the nearer row wins.
pub(super) fn down(window: &Window, track: usize, local: f32) -> i64 {
    let y = top(window, track) + local;
    let mut here = 0.0;
    for i in 0..window.size().0 {
        let next = here + height(window, i);
        if y < (here + ROW + next) / 2.0 || i + 1 == window.size().0 {
            return i64::try_from(i).unwrap_or_default() - i64::try_from(track).unwrap_or_default();
        }
        here = next;
    }
    0
}

fn release_notes(window: &mut Window) {
    if let Some(open) = &mut window.open {
        open.select(vec![]);
    }
}

pub(super) fn choose(window: &mut Window, placed: Placed, more: bool) {
    release_notes(window);
    let selected = &mut window.arranged.selected;
    if !more {
        selected.clear();
    }
    if let Some(index) = selected.iter().position(|(_, p)| p.id == placed.1.id) {
        selected.remove(index);
    } else {
        selected.push(placed);
    }
}

/// Double-clicking the empty part of a row creates a clip. Dragging
/// instead makes a box. A cancelled drag never changes the selection.
pub(super) fn paper(window: &mut Window, track: usize, drag: &Drag, tx: &mut rune::Tx) {
    match drag.phase {
        Phase::Down if drag.clicks == 2 && !drag.press_mods.shift => {
            let beat = window.arranged.beat();
            let snap = window.edit_grid.pointer(Snap::Bar, drag.press_mods.alt);
            let at = snap.before(window.studio.meters(), drag.x / beat);
            new_clip(window, track, at, tx);
        }
        Phase::Down => {
            let original = window.arranged.selected.clone();
            let y = top(window, track) + drag.y;
            window.arranged.marquee = Some(Marquee {
                original,
                more: drag.press_mods.shift,
                left: drag.x,
                top: y,
                right: drag.x,
                bottom: y,
            });
            if !drag.press_mods.shift {
                window.arranged.selected.clear();
            }
        }
        Phase::Move => {
            let y = top(window, track) + drag.start_y;
            let Some(area) = &mut window.arranged.marquee else {
                return;
            };
            let x = drag.x.clamp(0.0, drag.w);
            let end = (y + drag.dy).max(0.0);
            area.left = x.min(drag.start_x);
            area.right = x.max(drag.start_x);
            area.top = y.min(end);
            area.bottom = y.max(end);
            let Some(area) = &window.arranged.marquee else {
                return;
            };
            window.arranged.selected = if drag.dx.abs().max(drag.dy.abs()) >= SLIP {
                area.selection(window)
            } else if area.more {
                area.original.clone()
            } else {
                vec![]
            };
        }
        Phase::Up => {
            if let Some(area) = window.arranged.marquee.take() {
                if drag.cancelled() {
                    window.arranged.selected = area.original;
                } else {
                    release_notes(window);
                }
            }
        }
    }
}

impl Window {
    /// Keep a selection when the identity is the same, even if an overlap
    /// changed the length or the offset of a placement.
    pub(crate) fn tidy_clips(&mut self) {
        if self.arranged.selected.is_empty() {
            return;
        }
        let ids: Vec<_> = self.arranged.selected.iter().map(|(_, p)| p.id).collect();
        self.arranged.selected = crate::selection::find_placements(self.studio.project(), &ids);
    }
}

pub(crate) fn new_clip(window: &mut Window, track: usize, at: Quarters, tx: &mut rune::Tx) {
    let count = window.studio.project().clips.len();
    window.act(Command::Edit(Edit::NewClipAt { track, at }));
    if window.studio.project().clips.len() > count {
        window.arranged.selected.clear();
        if let Some(p) = window.studio.project().tracks[track]
            .placements
            .iter()
            .find(|p| p.clip as usize == count)
            .copied()
        {
            window.open_placement((track, p));
            tx.focus("notes", true);
        }
    }
}

/// The same action as a double click. Only offer a bar where the
/// entire bar fits, so that pressing Return cannot cut a neighbor.
pub(super) fn blank(window: &Window, track: usize, theme: &Theme) -> Option<El> {
    let at = window.studio.start();
    let meters = window.studio.meters();
    let end = at.plus(meters.meter_at(at).ok()?.bar()).ok()?;
    let on = window.studio.project().tracks.get(track)?;
    if let Some(last) = window.parts.last_before(on, |p| p.at < end)
        && last.at.plus(last.length).ok()? > at
    {
        return None;
    }
    let name = format!(
        "New clip on {} at {}",
        window.labels.tracks[track],
        exact_point(at, meters)
    );
    let key = format!("new-on-{}", on.id);
    Some(
        super::button(&key, &name, theme)
            .w(22.0)
            .px(0.0)
            .press_on_return()
            .child(
                rune::text("+")
                    .font(super::theme::title())
                    .color(theme.text),
            )
            .on_press(move |window: &mut Window, tx: &mut rune::Tx| {
                new_clip(window, track, at, tx);
            }),
    )
}

pub(super) fn context(w: &mut Window, track: usize, event: rune::PointerEvent, tx: &mut rune::Tx) {
    let meters = w.studio.meters();
    let snap = w.edit_grid.pointer(Snap::Bar, false);
    let at = snap.before(meters, event.x / w.arranged.beat());
    let Some(end) = meters.meter_at(at).ok().and_then(|m| at.plus(m.bar()).ok()) else {
        return;
    };
    let row = &w.studio.project().tracks[track];
    let fits = w
        .parts
        .last_before(row, |p| p.at < end)
        .is_none_or(|p| p.at.plus(p.length).is_ok_and(|to| to <= at));
    let mut p = crate::context::Popup::new(
        format!("{} · {}", w.labels.tracks[track], exact_point(at, meters)),
        format!("track-{}", row.id),
    );
    p.item("New clip", "", fits, move |w, tx| {
        new_clip(w, track, at, tx);
    });
    p.add("Set Start here", move |w, _| w.act(Command::StartAt(at)));
    p.add("Grid…", |w, _| w.show_grid(false));
    p.open(w, event.window(), tx);
}
