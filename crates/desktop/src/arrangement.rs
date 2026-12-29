//! The Arrangement: a row for each track, and time from left to right.

pub(crate) mod actions;
mod caption;
pub(crate) mod crossfade;
mod edit;
mod reuse;
#[cfg(test)]
mod reuse_checks;
pub(crate) mod seen;
mod select;
pub(crate) mod slicing;
mod thumbnail;
mod transfer;
pub(crate) mod transients;
pub(crate) use transfer::Copied;

use std::{cell::Cell, collections::HashSet};

use edit::{moved, stretched, take};
use select::Marquee;
pub(crate) use select::new_clip;
pub(crate) use thumbnail::clip_overview;
use thumbnail::small_notes;

use model::Source;
use project::{Clip, Does, Edit, Id, Phrase, Placement, Project};
use rune::{Cursor, El, Key, LineCap, Live, Shape, canvas, col, el, row, text};
use studio::{exact_point, span};
use timing::Quarters;

use crate::{
    Window,
    bars::{Snap, lines},
    inputs,
    lane::{self, Pulled},
    mixer::switch,
    notes::beats,
    ruler::{self, Looped, RULER},
    shape,
    theme::{self, Theme},
    transport::button,
    waves,
    window::Stage,
};

pub(crate) const HEADER: f32 = 180.0;

/// In a header: the band of color, the meter of one side, and the scope below the name.
const BAND: f32 = 4.0;
const METER: f32 = 4.0;
const SCOPE: f32 = 20.0;
pub(crate) const ROW: f32 = 48.0;
/// How near its end something is taken by the end, and how far a press can slip.
pub(crate) const EDGE: f32 = 7.0;
pub(crate) const SLIP: f32 = 3.0;

/// The middle of even the shortest clip can still be pulled.
fn handle_width(width: f32) -> f32 {
    EDGE.min(width * 0.25)
}

/// A clip on the Arrangement, and the track it is on.
type Placed = (usize, Placement);

/// What is being done in the Arrangement.
pub(crate) struct Arranged {
    pub(crate) selected: Vec<Placed>,
    pub(crate) revealed_scene: Option<Id>,
    held: Option<Held>,
    pub(crate) actions: bool,
    pub(crate) follows_clips: bool,
    pub(crate) transients: Option<transients::Preview>,
    pub(crate) slicing: Option<Box<slicing::Preview>>,
    pub(crate) pads: Option<slicing::Playing>,
    pub(crate) crossfade: Option<crossfade::Preview>,
    marquee: Option<Marquee>,
    pub(crate) looped: Option<Looped>,
    /// A point of a lane while it is being pulled or typed.
    pub(crate) pulled: Option<Pulled>,
    /// The tracks whose lanes are not shown.
    pub(crate) closed: HashSet<Id>,
    beat: f32,
    pub(crate) seen: seen::Seen,
    drawn: Cell<Option<reuse::Last>>,
    forget_drawings: bool,
    /// Where the song is.
    pub(crate) head: Live<[f32; 2]>,
}

#[derive(Clone, Copy)]
enum Held {
    /// This much later, and so many tracks further down.
    Move {
        by: Quarters,
        tracks: i64,
    },
    Phrase(Phrase),
    /// This much longer, and never shorter than a step.
    Stretch {
        by: Quarters,
        step: Quarters,
    },
}

impl Default for Arranged {
    fn default() -> Self {
        Self {
            selected: vec![],
            revealed_scene: None,
            held: None,
            actions: false,
            follows_clips: false,
            transients: None,
            slicing: None,
            pads: None,
            crossfade: None,
            marquee: None,
            looped: None,
            pulled: None,
            closed: HashSet::new(),
            beat: 8.0,
            seen: seen::Seen::default(),
            drawn: Cell::default(),
            forget_drawings: false,
            head: Live::new([0.0, 0.0]),
        }
    }
}

impl Arranged {
    pub(crate) fn forget_rows(&mut self) {
        self.drawn.set(None);
        self.forget_drawings = true;
    }

    /// A memo holds its own copy of the thumbnail handles after unmount.
    pub(crate) fn release_rows(&mut self, tx: &mut rune::Tx) {
        if std::mem::take(&mut self.forget_drawings) {
            tx.invalidate_memos_by_prefix(reuse::PREFIX);
        }
    }

    pub(crate) const fn beat(&self) -> f32 {
        self.beat
    }

    pub(crate) const fn snap(&self) -> Snap {
        if self.beat < 8.0 {
            Snap::Bar
        } else if self.beat < 32.0 {
            Snap::Beat
        } else {
            Snap::Sixteenth
        }
    }

    pub(crate) fn scale(&mut self) -> Option<&mut f32> {
        let idle = self.held.is_none()
            && self.marquee.is_none()
            && self.looped.is_none()
            && self.pulled.is_none();
        idle.then_some(&mut self.beat)
    }

    /// Tracks can be somewhere else now, or gone with their clips.
    pub(crate) fn follow(&mut self, moved: impl Fn(usize) -> Option<usize>) {
        let still = self.selected.iter();
        let still = still.filter_map(|&(track, placed)| Some((moved(track)?, placed)));
        self.selected = still.collect();
        self.held = None;
        self.marquee = None;
    }

    fn changed(&self, project: &Project) -> Vec<Placed> {
        match self.held {
            Some(Held::Move {
                by: later,
                tracks: by,
            }) => moved(&self.selected, project.tracks.len(), later, by),
            Some(Held::Phrase(change)) => match project.phrase(&self.selected, change) {
                Some(Edit::Phrase(replacement)) => replacement.after().to_vec(),
                _ => self.selected.clone(),
            },
            Some(Held::Stretch { by, step }) => stretched(&self.selected, by, step),
            None => self.selected.clone(),
        }
    }
}

pub(crate) fn view(window: &Window, theme: &Theme) -> El {
    let project = window.studio.project();
    let arranged = &window.arranged;
    // There is always room for more.
    let bars = beats(project.end()) / 4.0;
    let width = (bars + 16.0).max(48.0).ceil() * 4.0 * arranged.beat();
    let mut changed = vec![vec![]; project.tracks.len()];
    for (track, placed) in arranged.changed(project) {
        if let Some(here) = changed.get_mut(track) {
            here.push((track, placed));
        }
    }
    let mut lanes = reuse::Lanes::new(window, width, theme);
    let ruler = ruler::view(window, width, theme);
    let mut rows = col().child(lane::under(ruler, window, width, theme));
    let mut shown = 0;
    for (index, track) in project.tracks.iter().enumerate() {
        let on = window.studio.now().and_then(|now| now.tracks.get(index));
        let away = on.is_some_and(|on| on.source != Source::Arrangement);
        let id = track.id;
        let lane = lanes.draw(index, away, &changed[index]);
        rows = rows.child(
            row()
                .key(format!("row-{id}"))
                .h(ROW)
                .border_sides([0.0, 0.0, 1.0, 0.0], theme.line)
                .child(crate::library::track(
                    header(window, index, away, theme),
                    window,
                    index,
                    theme,
                ))
                .child(lane),
        );
        let turned = window.lanes_of(index).into_iter();
        shown += turned.len();
        rows = rows.children(
            turned.map(|control| lane::control(window, control, width, &changed[index], theme)),
        );
    }
    lanes.finish();
    // The mix has no clips, and still can have something turned on it.
    let turned = window.lanes_of(project.tracks.len()).into_iter();
    shown += turned.len();
    rows = rows.children(turned.map(|control| lane::control(window, control, width, &[], theme)));
    rows = rows.children(
        arranged
            .marquee
            .as_ref()
            .map(|area| area.outline(window, theme)),
    );
    let head = el()
        .absolute(HEADER, 0.0)
        .size(
            1.0,
            RULER
                + lane::height(window)
                + ROW * count(project.tracks.len())
                + lane::DRAWN * count(shown),
        )
        .fill(theme.progress)
        .live_offset(&arranged.head);
    el().key("arrangement")
        .role("listbox")
        .multiselectable(true)
        .label("Arrangement")
        .description_static("Enter selects a clip. Shift+Enter toggles it. Enter again opens it.")
        .on_a11y_action(|window: &mut Window, key, action, tx| {
            if action != rune::a11y::Action::Click {
                return false;
            }
            let Some(id) = key
                .strip_prefix("placed-")
                .and_then(|digits| u64::from_str_radix(digits, 16).ok())
            else {
                return false;
            };
            let tracks = window.studio.project().tracks.iter().enumerate();
            let placed =
                tracks.flat_map(|(track, row)| row.placements.iter().map(move |&p| (track, p)));
            let Some(placed) = placed.into_iter().find(|(_, p)| p.id.get() == id) else {
                return false;
            };
            select::choose(window, placed, false);
            tx.focus(key, true);
            tx.scroll_into_view(key);
            true
        })
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_magnify(|_: &mut Window, event, tx| {
            crate::zoom::Timeline::Arrangement.magnify(event, tx)
        })
        .scroll_xy()
        .on_scroll_offset_state(seen::scroll)
        .child(
            rows.children(crate::library::new_track(window, theme))
                .child(head),
        )
}

#[expect(clippy::cast_precision_loss, reason = "a place on screen")]
const fn count(rows: usize) -> f32 {
    rows as f32
}

/// A track's name, and the way back if it plays something else.
fn header(window: &Window, index: usize, away: bool, theme: &Theme) -> El {
    let track = &window.studio.project().tracks[index];
    let (name, id) = (&window.labels.tracks[index], track.id);
    let is_closed = window.arranged.closed.contains(&id);
    let lanes = window.controls_of(index).next().map(|_| {
        let shape = if is_closed {
            shape::folded(theme.quiet)
        } else {
            shape::unfolded(theme.quiet)
        };
        button(&format!("lanes-{id}"), &format!("Lanes of {name}"), theme)
            .expanded(!is_closed)
            .w(16.0)
            .px(0.0)
            .fill(theme.ground)
            .child(shape)
            .on_press(move |window: &mut Window| {
                let closed = &mut window.arranged.closed;
                if !closed.remove(&id) {
                    closed.insert(id);
                }
            })
    });
    let back = away.then(|| {
        let does = Does::BackToArrangement(Some(u32::try_from(index).unwrap_or(u32::MAX)));
        let called = format!("{name} back to Arrangement");
        let back = button(&format!("return-{id}"), &called, theme);
        let back = back.w(24.0).px(0.0).child(shape::back(theme.text));
        window.on_stage(back, does, theme)
    });
    let words = text(track.name.as_str())
        .font(theme.title())
        .color(theme.text)
        .truncate()
        .grow(1.0);
    let paint = window.paint(Some(index), theme);
    let is_shown = window.stage == Stage::Edit || window.studio.listens_to(index).is_some();
    let listens = is_shown.then(|| inputs::button(window, index, 24., theme));
    let line = row()
        .w_full()
        .h(ROW - SCOPE - 1.0)
        .pl(6.0)
        .gap(4.0)
        .items_center()
        .children(lanes)
        .child(words)
        .children(select::blank(window, index, theme))
        .children(back)
        .children(listens)
        .child(switch(window, Some(index), false, 24.0, theme))
        .child(switch(window, Some(index), true, 24.0, theme));
    let inside = HEADER - BAND - METER * 2.0 - 1.0;
    let routing = (window.stage == Stage::Play)
        .then(|| crate::grid::routing::strip_button(window, index, theme));
    let scope_width = if routing.is_some() {
        inside - crate::grid::routing::TOGGLE
    } else {
        inside
    };
    let scope = window.scopes.view(
        Some(id.get()),
        (scope_width, SCOPE),
        (window.beats(), paint),
        theme,
    );
    let scope = row().w(inside).h(SCOPE).children(routing).child(scope);
    crate::grid::gestures::track(
        row()
            .key(format!("track-{id}"))
            .focusable(true)
            .role("group")
            .label(name.as_str()),
        index,
    )
    .w(HEADER)
    .h(ROW)
    .sticky_left(0.0)
    .fill(theme.panel)
    .child(el().size(BAND, ROW - 1.0).fill(paint.signal))
    .child(col().w(inside).h(ROW - 1.0).child(line).child(scope))
    .child(window.meters.view(index, (METER, ROW - 1.0), paint, theme))
}

/// The same grid behind every track. Each lane adds its own hit handler.
fn paper(window: &Window, width: f32, theme: &Theme) -> El {
    let lines = lines(window.studio.meters(), width, window.arranged.beat(), ROW);
    let shape = Shape::new();
    let shape = match window.clip_snap() {
        Snap::Beat | Snap::Bar => shape,
        Snap::Sixteenth | Snap::Fixed(_) => {
            let step = window
                .clip_snap()
                .later(window.studio.meters(), Quarters::ZERO, 1);
            crate::edit_grid::grid_lines(shape, (width, ROW), window.arranged.beat(), step, theme)
        }
    };
    let shape = shape.stroke_svg(&lines, 1.0, LineCap::Butt, theme.line);
    canvas(shape).size(width, ROW).hit().a11y_hidden()
}

fn empty_lane(paper: &El, track: usize, id: Id, width: f32) -> El {
    let empty = paper
        .clone()
        .key(format!("empty-{id}"))
        .on_secondary_press_local(move |w: &mut Window, event, tx| {
            select::context(w, track, event, tx);
        })
        .on_drag(move |window: &mut Window, drag, tx| select::paper(window, track, drag, tx));
    el().key(format!("lane-{id}")).size(width, ROW).child(empty)
}

const HELP: &str = "Drag an edge to trim. Hold Command or Ctrl and drag the middle to slip.";

/// The clip owns both resize edges. In between, the move cursor
/// covers the same interval the drag handler uses.
fn middle(width: f32) -> El {
    let edge = handle_width(width);
    el().absolute(edge, 0.0)
        .size(width - edge * 2.0, ROW)
        .cursor(Cursor::Pointer)
}

/// What a screen reader says of a clip: its track, what it is, where, for how long, and
/// what of it isn't there.
fn spoken(
    window: &Window,
    (track, at): Placed,
    clip: &Clip,
    is_missing: bool,
    lost: Option<&str>,
) -> Option<String> {
    let mut name = format!(
        "{}, {} at {}, {}{}",
        window.labels.tracks.get(track)?,
        clip.name,
        exact_point(at.at, window.studio.meters()),
        span(at.at, at.length, window.studio.meters()),
        window.labels.placement_tag(track)
    );
    if is_missing {
        name.push_str(", sound missing");
    }
    if let Some(lost) = lost {
        name.push_str(", ");
        name.push_str(lost);
    }
    Some(name)
}

/// One clip, with its notes drawn small.
fn block(
    window: &Window,
    placed: Placed,
    selected: bool,
    away: bool,
    theme: &Theme,
    captions: &mut caption::Captions<'_>,
) -> Option<El> {
    let project = window.studio.project();
    let (track, at) = placed;
    let clip = project.clips.get(at.clip as usize)?;
    let beat = window.arranged.beat();
    let (x, width) = (beats(at.at) * beat, beats(at.length) * beat);
    let is_missing = waves::is_missing(&window.studio, clip);
    let lost = waves::lost(&window.studio, clip, &at);
    let name = spoken(window, placed, clip, is_missing, lost.as_deref())?;
    // What isn't heard is only outlined, and what can't be is not even that whole.
    let paint = window.paint(Some(track), theme);
    let is_heard = !away && window.sounding.contains(&at.id);
    let (fill, drawn) = if away || is_missing {
        (theme.ground, paint.signal)
    } else if is_heard {
        (paint.over_idle, theme.text)
    } else {
        (paint.idle, paint.drawn)
    };
    // Keep a strip of the track visible inside even a very short slice.
    let (bold, line) = if selected {
        ((width * 0.22).clamp(0.75, 2.0), theme.text)
    } else if away {
        (1.0, paint.over_idle)
    } else if is_heard {
        (1.5, paint.signal)
    } else {
        (1.0, theme.ground)
    };
    let (top, room) = (17.0, ROW - 25.0);
    let wave = waves::view(window, clip, &at, beat, (top, room), (fill, drawn));
    let uses = window.parts.uses(at.clip);
    let caption = captions.of(clip, (uses, lost), width);
    // Defer the drawing until the clip comes into view. Keep exactly
    // the version the caption and placement refer to.
    let notes = if clip.notes.is_empty() {
        None
    } else {
        let held = project.clips.hold(at.clip as usize)?;
        Some(small_notes(held, &at, beat, width, drawn))
    };
    let shown = width.max(3.0);
    let block = el()
        .key(format!("placed-{}", at.id))
        .role("option")
        .label(name)
        .a11y_selected(selected)
        .focusable(true)
        .on_focus_change_any(move |focused, tx| {
            if focused && tx.focus_visible() {
                tx.scroll_into_view(format!("placed-{}", at.id));
            }
        })
        .focus_ring(1.5, 0.0, theme.text)
        .absolute(x, 1.0)
        .size(shown, ROW - 3.0)
        .radius(theme.edge(2.0))
        .fill(fill)
        .cursor(Cursor::ResizeEw)
        .clip_rounded(theme.edge(2.0))
        .children(wave)
        .children(notes)
        .child(caption.words)
        .children(caption.count.into_iter().flatten())
        .child(middle(shown))
        .on_key(move |window: &mut Window, key, _| {
            if key.key != Key::Enter || (selected && !key.mods.shift) {
                return false;
            }
            select::choose(window, placed, key.mods.shift);
            true
        })
        .on_secondary_press(move |w: &mut Window, at, tx| actions::context(w, placed, at, tx))
        .on_drag(move |window: &mut Window, drag, tx| take(window, placed, drag, tx));
    let block = describe(block, &clip.name, uses, &caption.help);
    // A split will go exactly here. The small caps distinguish
    // the edit point from the playhead that moves through the whole song.
    let start = window
        .arranged
        .transients
        .as_ref()
        .map_or_else(|| window.studio.start(), transients::Preview::at);
    let cut = start.minus(at.at).ok();
    let mark = cut.filter(|&cut| selected && cut > Quarters::ZERO && cut < at.length);
    let block = block.children(mark.map(|cut| {
        let at = beats(cut) * beat;
        let path = "M0 3 H9 M4.5 3 V42 M0 42 H9";
        canvas(Shape::new().stroke_svg(path, 1.5, LineCap::Butt, theme.text))
            .absolute(at - 4.5, 0.0)
            .size(9.0, ROW)
            .a11y_hidden()
    }));
    Some(if is_missing {
        block.child(shape::broken((shown, ROW - 3.0), bold, theme.quiet))
    } else {
        block.border(bold, line)
    })
}

fn describe(block: El, name: &str, uses: usize, help: &str) -> El {
    if uses > 1 {
        let linked = format!("{name} · Linked in {uses} places");
        let tip = if help.is_empty() {
            linked
        } else {
            format!("{linked} · {}", help.trim_end())
        };
        block.help(tip).description(format!(
            "Linked in {uses} places. Make independent in Clips to edit this one. {help}{HELP}"
        ))
    } else if help.is_empty() {
        block.description_static(HELP)
    } else {
        block
            .help(format!("{name} · {}", help.trim_end()))
            .description(format!("{help}{HELP}"))
    }
}
