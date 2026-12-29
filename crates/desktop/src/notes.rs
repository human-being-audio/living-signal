//! The notes of the open clips, to draw and change.

pub(crate) mod actions;
mod chords;
mod dial;
mod entry;
pub(crate) mod first;
pub(crate) mod groove;
mod inspector;
mod keyboard;
mod layers;
mod marks;
mod pages;
mod pins;
mod tools;
mod values;
pub use values::NoteLane;
mod pulling;
pub(crate) mod quantize;
pub(crate) mod ruler;
pub(crate) mod sources;

pub(crate) use layers::Shown;
use layers::{note_view, shown};
use pulling::{Marquee, draw};
use std::fmt::Write;

use project::{Clip, Edit, Hit, Note, Project};
use rune::{El, LineCap, Live, Shape, canvas, col, el, row, text};
use studio::{Command, key_name};
use timing::{Meter, Quarters};

use crate::{
    Window, drops,
    selection::key,
    theme::{self, Look, Theme},
    transport::button,
    waves,
};

/// How much of the window the notes have, without what is under them.
const HEIGHT: f32 = 250.0;
const TOP: f32 = 30.0;
pub(crate) const KEYS: f32 = 44.0;
const KEY: f32 = 14.0;
/// In a full-height editor there is room to read a pitch inside its note.
const TALL: f32 = 26.0;
const COUNT: u8 = touch::KEYS;

/// The active clip, its companions and their shared selection.
pub(crate) struct Open {
    pub(crate) clip: usize,
    pub(crate) cursor: Quarters,
    actions: bool,
    pages: pages::Pages,
    pub(crate) timing: Option<quantize::Preview>,
    pub(crate) beat: f32,
    writing: Option<entry::Writing>,
    pub(crate) sources: sources::Sources,
    pub(crate) selected: Vec<Hit>,
    pub(crate) held: Option<Held>,
    /// The next note's length, attack, release and tuning.
    next: Note,
    lane: NoteLane,
    /// A value being typed in the current lane.
    pub(crate) typed: String,
    /// The notes have not been scrolled to yet.
    pub(crate) unseen: bool,
    /// Where the clip is, while it plays.
    pub(crate) head: Live<[f32; 2]>,
}

/// What the pointer is doing. Nothing has changed until it lets go.
#[derive(Clone, Copy)]
pub(crate) enum Held {
    New {
        at: Quarters,
        key: u8,
        by: Quarters,
        minimum: Quarters,
    },
    Move {
        by: Quarters,
        keys: i64,
    },
    Stretch {
        by: Quarters,
        minimum: Quarters,
    },
    Marquee(Marquee),
    /// A common change in the native units of the visible lane.
    Pin {
        by: i64,
        reset: bool,
    },
}

impl Open {
    /// The position in the clip and the scale can change independently.
    pub(crate) fn place_head(&self, studio: &studio::Studio) {
        let x = studio.inside(self.clip).map_or(-10.0, |inside| {
            inside * width(&studio.project().clips[self.clip], self.beat)
        });
        self.head.set([x, 0.0]);
    }

    const fn row_height(&self) -> f32 {
        match &self.writing {
            Some(writing) => writing.row_height(),
            None => KEY,
        }
    }

    pub(crate) fn new(clip: usize) -> Self {
        Self {
            clip,
            cursor: Quarters::ZERO,
            actions: false,
            pages: pages::Pages::default(),
            timing: None,
            beat: 88.0,
            writing: None,
            sources: sources::Sources::default(),
            selected: vec![],
            held: None,
            next: Note::default(),
            lane: NoteLane::Velocity,
            typed: String::new(),
            unseen: true,
            head: Live::new([-10.0, 0.0]),
        }
    }

    /// The first note drawn after changing the grid takes one step.
    pub(crate) fn set_step(&mut self, step: Quarters) {
        self.next.length = step;
    }

    pub(crate) fn select(&mut self, notes: Vec<Hit>) {
        self.held = None;
        self.typed.clear();
        self.timing = None;
        self.selected = notes;
    }

    fn has(&self, note: &Hit) -> bool {
        self.selected.iter().any(|one| key(one) == key(note))
    }

    /// Take one out of the selection. Was it in there?
    fn leave(&mut self, note: &Hit) -> bool {
        let count = self.selected.len();
        self.selected.retain(|one| key(one) != key(note));
        self.selected.len() < count
    }

    /// Fit the chord if possible. With a wide register jump, show the
    /// active instrument when its name is chosen.
    pub(crate) fn top(&self, project: &Project, active: &Clip) -> f32 {
        let span = |(low, high): (u8, u8), note: &Note| (low.min(note.key), high.max(note.key));
        let (low, high) = self
            .layers(project)
            .flat_map(|clip| &clip.notes)
            .fold((u8::MAX, 0), span);
        let (low, high) = if f32::from(high.saturating_sub(low) + 1) * KEY > HEIGHT - TOP {
            active.notes.iter().fold((u8::MAX, 0), span)
        } else {
            (low, high)
        };
        // Middle C, if there is nothing to look at.
        let middle = if low > high {
            60.0
        } else {
            f32::midpoint(low.into(), high.into())
        };
        let center = if self.sources.len() > 1 {
            KEY / 2.0
        } else {
            0.0
        };
        (row_of(middle, KEY) + center - (HEIGHT - TOP) / 2.0).max(0.0)
    }
}

/// How wide a clip is on its sheet.
pub(crate) fn width(clip: &Clip, scale: f32) -> f32 {
    beats(clip.length) * scale
}

/// Even a sixty-fourth needs room for both moving and stretching.
fn edge(width: f32) -> f32 {
    7.0_f32.min(width * 0.4)
}

fn row_of(key: f32, height: f32) -> f32 {
    (f32::from(COUNT - 1) - key) * height
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "a place on screen"
)]
pub(crate) fn beats(at: Quarters) -> f32 {
    let (top, bottom) = at.ratio();
    (top as f64 / bottom as f64) as f32
}

/// How many whole steps fit into some points.
#[expect(clippy::cast_possible_truncation, reason = "a place on screen")]
pub(crate) fn steps_in(points: f32, beat: f32, step: Quarters) -> i64 {
    (points / (beat * beats(step))).floor() as i64
}

impl Window {
    /// What the bars of a clip are like, which begin with the clip wherever that is
    /// played. The song's first are as good as any.
    pub(crate) fn clip_meter(&self) -> Meter {
        self.studio.meters().meter_in(0)
    }

    pub(crate) fn open_clip(&mut self, clip: usize) {
        self.chain = None;
        if self
            .open
            .as_ref()
            .is_none_or(|open| open.clip != clip || open.sources.len() > 1)
        {
            let mut open = Open::new(clip);
            open.set_step(self.note_step());
            self.open = Some(open);
        }
    }

    /// Open the clip in a slot. An empty slot gets a new one.
    pub(crate) fn open_slot(&mut self, track: usize, row: usize) {
        if self.studio.slot(track, row) == project::Slot::Empty {
            self.act(Command::Edit(Edit::NewClip { track, row }));
        }
        if let project::Slot::Clip(clip) = self.studio.slot(track, row) {
            self.open_clip(clip as usize);
        }
    }
}

/// How much of the window it takes.
pub(crate) fn height(window: &Window, room: f32) -> f32 {
    let clips = &window.studio.project().clips;
    let clip = window.open.as_ref().and_then(|open| clips.get(open.clip));
    clip.map_or(0.0, |clip| {
        if window.open.as_ref().is_some_and(|o| o.writing.is_some()) {
            return room.max(0.0);
        }
        let sounds = if clip.sounds.is_empty() {
            0.0
        } else {
            waves::LANE
        };
        HEIGHT + pins::LANE + sounds + ruler::HEIGHT
    })
}

/// The active end limits drawing. Every clip has its own end mark.
fn boundaries(
    mut sheet: El,
    open: &Open,
    project: &Project,
    clip: &Clip,
    width: f32,
    theme: &Theme,
) -> El {
    if open.sources.len() > 1 {
        let edge = beats(clip.length) * open.beat;
        if edge < width {
            sheet = sheet.child(
                el().absolute(edge, 0.0)
                    .size(width - edge, f32::from(COUNT) * open.row_height())
                    .fill(theme.panel.alpha(0.48))
                    .a11y_hidden(),
            );
        }
        for layer in open.layers(project) {
            let edge = (beats(layer.length) * open.beat - 1.0).max(0.0);
            let color = if layer.id == clip.id {
                theme.text
            } else {
                theme.quiet
            };
            sheet = sheet.child(
                el().absolute(edge, 0.0)
                    .size(1.0, f32::from(COUNT) * open.row_height())
                    .fill(color)
                    .a11y_hidden(),
            );
        }
    }
    sheet
}

pub(crate) fn view(
    window: &Window,
    open: &Open,
    clip: &Clip,
    (available, height): (f32, f32),
    theme: &Theme,
) -> El {
    let project = window.studio.project();
    let longest = open
        .layers(project)
        .map(|one| one.length)
        .max()
        .unwrap_or(clip.length);
    let (width, meter) = (beats(longest) * open.beat, window.clip_meter());
    let paper = paper(clip, width, open, meter, window.note_step(), theme)
        .on_secondary_press(actions::context)
        .on_drag(draw);
    let mut sheet = el()
        .key("sheet")
        .size(width, f32::from(COUNT) * open.row_height())
        .child(keyboard::guide(paper, open))
        .children(keyboard::highlight(window, open, width, theme))
        .children(keyboard::preview(window, open, theme));
    let page = open.pages.visible(available);
    let (shown, span) = shown(window, open, clip, meter, page, theme);
    sheet = boundaries(sheet, open, project, clip, width, theme);
    for i in 0..shown.len() {
        sheet = sheet.child(note_view(&shown, i, open, theme));
    }
    sheet = sheet.children(entry::marker(window, open, theme));
    if let Some(Held::Marquee(area)) = open.held {
        sheet = sheet.child(area.outline(theme));
    }
    let head = head(open, f32::from(COUNT) * open.row_height(), theme);
    let cursor = ruler::cursor(open, f32::from(COUNT) * open.row_height(), theme);
    let sounds = waves::lane(window, open, clip, height, theme);
    let pins = pins::lane(open, &shown, (width, meter), theme);
    let scroll = el()
        .key("notes").on_secondary_press(actions::context)
        .role("listbox")
        .multiselectable(true)
        .label(format!("Notes of {}", clip.name))
        .description_static(if open.writing.is_some() {
            "Move with arrows. Enter adds a note. Arrows move selected notes. Shift with Left or Right changes length. Escape clears the selection."
        } else if open.sources.len() > 1 {
            "Clip time. Draw in the active clip. Shift+Enter adds or removes a note on any track."
        } else {
            "Enter selects a note. Shift+Enter adds it to the selection or removes it."
        })
        // Return moves focus here. Select All now means notes, even if the
        // placement above is still highlighted.
        .on_key(|window: &mut Window, key, tx| {
            entry::press(window, key, tx)
                || key.is_command('a') && window.press_on_notes(key)
                || actions::press(window, key, tx, true)
        })
        .on_a11y_action(move |window: &mut Window, key, action, tx| {
            if action != rune::a11y::Action::Click {
                return false;
            }
            let Some(at) = key.strip_prefix("pitch-") else {
                return false;
            };
            let Some(one) = shown.iter().find(|one| one.key == at) else {
                return false;
            };
            window.choose_note(&one.hit, false);
            tx.focus(key, true);
            true
        })
        // When a note goes that had the keys, they stay in here.
        .focusable(true)
        .focus_ring(1.5, -1.0, theme.text)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_magnify(|_: &mut Window, event, tx| crate::zoom::Timeline::Clip.magnify(event, tx))
        .scroll_xy()
        .scroll_margin(KEYS)
        .on_scroll_offset_state(pages::Pages::scroll)
        .child(
            col()
                .child(ruler::ruler(window, open, width, theme))
                .children(sounds)
                .child(
                    row()
                        .child(keyboard::keys(window,open, theme))
                        .child(sheet.child(head).child(cursor)),
                )
                .child(pins),
        );
    let scroll = entry::layout(scroll, window, open);
    editor(window, open, clip, (available, height), span, scroll, theme)
}

fn editor(
    window: &Window,
    open: &Open,
    clip: &Clip,
    (available, height): (f32, f32),
    span: (i32, i32),
    scroll: El,
    theme: &Theme,
) -> El {
    let editor = col()
        .key("editor")
        .w_full()
        .h(height)
        .min_h(0.0)
        .shrink()
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.line);
    let tools = || tools::bar(window, open, clip, span, available, theme);
    let editor = if open.writing.is_some() {
        let beside = clip.sounds.is_empty() && inspector::fits(available, height);
        // Keep both the roll and the value being typed mounted as the
        // controls change sides. Rune keys are local to their parent.
        let (page, controls) = if beside {
            (
                row(),
                inspector::panel(window, open, clip, span, height, theme),
            )
        } else {
            (col(), tools())
        };
        let page = page.key("note-page").w_full().grow(1.0).min_h(0.0);
        let roll = scroll.shrink().min_w(0.0);
        let page = if beside && theme.look == Look::Folio {
            page.child(roll).child(controls)
        } else {
            page.child(controls).child(roll)
        };
        editor
            .children(first::strip(window, open, beside, theme))
            .child(page)
    } else {
        editor.child(tools()).child(scroll)
    };
    drops::on_clip(editor, open.clip)
}

/// Where the clip is, while it plays.
pub(crate) fn head(open: &Open, height: f32, theme: &Theme) -> El {
    el().absolute(0.0, 0.0)
        .size(1.0, height)
        .fill(theme.progress)
        .live_offset(&open.head)
}

/// The names of the keys, which stay in sight.
fn piano(theme: &Theme) -> El {
    let mut piano = el()
        .w(KEYS)
        .h(f32::from(COUNT) * KEY)
        .sticky_left(0.0)
        .fill(theme.ground);
    for octave in 0..=10_u8 {
        let key = octave * 12;
        piano = piano.child(
            text(key_name(key).as_str())
                .absolute(8.0, row_of(key.into(), KEY))
                .font(theme::small())
                .color(theme.quiet),
        );
    }
    piano
}

/// The empty sheet: a line for every beat, and a darker row for every black key.
fn paper(clip: &Clip, width: f32, open: &Open, meter: Meter, step: Quarters, theme: &Theme) -> El {
    let height = f32::from(COUNT) * open.row_height();
    let scale = open.beat;
    let shape = if open.writing.is_some() {
        keyboard::grid(width, open, meter, step, theme)
    } else {
        stripes(width, scale, meter, step, theme)
    };
    canvas(shape)
        .key("paper")
        .role("img")
        .label(if open.writing.is_some() {
            format!("Note grid of {}", clip.name)
        } else {
            format!("Empty sheet of {}", clip.name)
        })
        .size(width, height)
        .hit()
}

fn stripes(width: f32, scale: f32, meter: Meter, step: Quarters, theme: &Theme) -> Shape {
    let height = f32::from(COUNT) * KEY;
    let mut black = String::new();
    for key in (0..COUNT).filter(|key| matches!(key % 12, 1 | 3 | 6 | 8 | 10)) {
        let y = row_of(key.into(), KEY);
        // Writing to text can't fail.
        let _always = write!(black, "M0 {y} H{width} V{} H0 Z ", y + KEY);
    }
    let shape = Shape::new().fill_svg(&black, theme.control);
    let shape = crate::edit_grid::grid_lines(shape, (width, height), scale, step, theme);
    ruled(shape, (width, height), meter, scale, theme)
}

/// A line for every beat, and a stronger one for every bar.
pub(crate) fn ruled(
    shape: Shape,
    (width, height): (f32, f32),
    meter: Meter,
    scale: f32,
    theme: &Theme,
) -> Shape {
    beats_and_bars(
        shape,
        (width, height),
        meter,
        scale,
        [theme.over_control, theme.quiet],
    )
}

fn beats_and_bars(
    shape: Shape,
    (width, height): (f32, f32),
    meter: Meter,
    scale: f32,
    [beat, bar]: [rune::Color; 2],
) -> Shape {
    let (mut lines, mut bars) = (String::new(), String::new());
    let count = steps_in(width, scale, meter.beat());
    for beat in 0..=count {
        let x = beats(meter.beat().times(beat).unwrap_or_default()) * scale;
        let is_bar = beat % i64::from(meter.beats()) == 0;
        let to = if is_bar { &mut bars } else { &mut lines };
        let _always = write!(to, "M{x} 0 V{height} ");
    }
    shape
        .stroke_svg(&lines, 1.0, LineCap::Butt, beat)
        .stroke_svg(&bars, 1.0, LineCap::Butt, bar)
}
