//! The notes of the open clips, to draw and change.

pub(crate) mod actions;
mod chords;
pub(crate) mod groove;
mod layers;
mod pages;
mod pins;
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

use project::{Clip, Edit, Hit, Named, Note, Project};
use rune::{El, LineCap, Live, Shape, Tx, canvas, col, el, row, text};
use studio::{Command, key_name, length};
use timing::{Meter, Quarters};

use crate::{
    Window, drops, naming,
    selection::key,
    shape,
    theme::{self, Theme},
    transport::{button, word},
    waves,
};

/// How much of the window the notes have, without what is under them.
const HEIGHT: f32 = 250.0;
const TOP: f32 = 30.0;
pub(crate) const KEYS: f32 = 44.0;
const KEY: f32 = 14.0;
const COUNT: u8 = touch::KEYS;

/// The active clip, its companions and their shared selection.
pub(crate) struct Open {
    pub(crate) clip: usize,
    pub(crate) cursor: Quarters,
    actions: bool,
    pages: pages::Pages,
    pub(crate) timing: Option<quantize::Preview>,
    pub(crate) beat: f32,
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
    pub(crate) fn new(clip: usize) -> Self {
        Self {
            clip,
            cursor: Quarters::ZERO,
            actions: false,
            pages: pages::Pages::default(),
            timing: None,
            beat: 88.0,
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
        (row_of(middle) + center - (HEIGHT - TOP) / 2.0).max(0.0)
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

fn row_of(key: f32) -> f32 {
    (f32::from(COUNT - 1) - key) * KEY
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
pub(crate) fn height(window: &Window) -> f32 {
    let clips = &window.studio.project().clips;
    let clip = window.open.as_ref().and_then(|open| clips.get(open.clip));
    clip.map_or(0.0, |clip| {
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
                    .size(width - edge, f32::from(COUNT) * KEY)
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
                    .size(1.0, f32::from(COUNT) * KEY)
                    .fill(color)
                    .a11y_hidden(),
            );
        }
    }
    sheet
}

pub(crate) fn view(window: &Window, open: &Open, clip: &Clip, available: f32, theme: &Theme) -> El {
    let project = window.studio.project();
    let longest = open
        .layers(project)
        .map(|one| one.length)
        .max()
        .unwrap_or(clip.length);
    let (width, meter) = (beats(longest) * open.beat, window.clip_meter());
    let paper = paper(clip, width, open.beat, meter, window.note_step(), theme).on_drag(draw);
    let mut sheet = el()
        .key("sheet")
        .size(width, f32::from(COUNT) * KEY)
        .child(paper);
    let page = open.pages.visible(available);
    let (shown, span) = shown(window, open, clip, meter, page, theme);
    sheet = boundaries(sheet, open, project, clip, width, theme);
    for i in 0..shown.len() {
        sheet = sheet.child(note_view(&shown, i, open, theme));
    }
    if let Some(Held::Marquee(area)) = open.held {
        sheet = sheet.child(area.outline(theme));
    }
    let head = head(open, f32::from(COUNT) * KEY, theme);
    let cursor = ruler::cursor(open, f32::from(COUNT) * KEY, theme);
    let sounds = waves::lane(window, open, clip, theme);
    let pins = pins::lane(open, &shown, (width, meter), theme);
    let controls = bar(window, open, clip, span, available, theme);
    let scroll = el()
        .key("notes")
        .role("listbox")
        .multiselectable(true)
        .label(format!("Notes of {}", clip.name))
        .description_static(if open.sources.len() > 1 {
            "Clip time. Draw in the active clip. Shift+Enter adds or removes a note on any track."
        } else {
            "Enter selects a note. Shift+Enter adds it to the selection or removes it."
        })
        // Return moves focus here. Select All now means notes, even if the
        // placement above is still highlighted.
        .on_key(|window: &mut Window, key, tx| {
            key.is_command('a') && window.press_on_notes(key)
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
                        .child(piano(theme))
                        .child(sheet.child(head).child(cursor)),
                )
                .child(pins),
        );
    let editor = col()
        .key("editor")
        .w_full()
        .h(height(window))
        .min_h(0.0)
        .shrink()
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.line)
        .child(controls)
        .child(scroll);
    drops::on_clip(editor, open.clip)
}

/// Where the clip is, while it plays.
pub(crate) fn head(open: &Open, height: f32, theme: &Theme) -> El {
    el().absolute(0.0, 0.0)
        .size(1.0, height)
        .fill(theme.progress)
        .live_offset(&open.head)
}

/// Clip, grid, note values and zoom.
fn bar(
    window: &Window,
    open: &Open,
    clip: &Clip,
    span: (i32, i32),
    available: f32,
    theme: &Theme,
) -> El {
    let (index, bars, meter) = (open.clip, clip.length, window.clip_meter());
    let bar = meter.bar();
    let resize = move |by: i64| {
        move |window: &mut Window| {
            let by = bar.times(by).unwrap_or_default();
            let length = bars.plus(by).unwrap_or(bars);
            if length >= bar {
                window.act(Command::Edit(Edit::Length {
                    clip: index,
                    length,
                }));
            }
        }
    };
    let small = |key: &str, name: &str, words: &str| {
        button(key, name, theme).child(text(words).font(theme::label()).color(theme.text))
    };
    let named = Named::Clip(index);
    let compact = available < 1040.0;
    let gap = if compact { 3.0 } else { 8.0 };
    let separate = !clip.sounds.is_empty() && available < 1340.0;
    let limit = if compact { 172.0 } else { 240.0 };
    let name = button("clip-name", &format!("Rename {}", clip.name), theme)
        .max_w(limit)
        .help(&clip.name)
        .child(
            text(&clip.name)
                .font(theme::label())
                .color(theme.text)
                .shrink()
                .truncate(),
        );
    let name = if open.sources.len() > 1 {
        sources::chooser(window, open, compact, theme)
    } else {
        name.on_press(move |window: &mut Window, tx: &mut Tx| window.name(named, tx))
    };
    let tools = row()
        .h(TOP)
        .px(3.0)
        .gap(gap)
        .items_center()
        .child(naming::field(window, named, limit.min(160.0), theme).unwrap_or(name))
        .child(word(&length(bars, meter), theme))
        .child(small("shorter", "One bar shorter", "−").on_press(resize(-1)))
        .child(small("longer", "One bar longer", "+").on_press(resize(1)))
        .child(crate::edit_grid::button(window, true, theme))
        .child(
            small(
                "sound",
                &format!("Choose a sound for {}", clip.name),
                "Sound",
            )
            .on_press(move |_: &mut Window, tx: &mut Tx| drops::choose(tx, index)),
        )
        .children(crate::sound_edits::opener(clip, theme))
        .children(crate::anchors::opener(clip, compact, theme))
        .children((!clip.sounds.is_empty()).then(|| {
            if window.studio.project().take_lanes(clip.id).is_some() {
                return small(
                    "open-lanes",
                    &format!("Take lanes for {}", clip.name),
                    "Take lanes",
                )
                .has_popup(rune::HasPopup::Dialog)
                .help("Choose phrases from the recorded passes")
                .on_press(crate::comping::source);
            }
            let called = format!("Delete sound from {}", clip.name);
            small("remove-sound", &called, "Delete sound").on_press(move |window: &mut Window| {
                window.act(Command::Edit(Edit::RemoveSounds(index)));
            })
        }));
    let lane = row()
        .items_center()
        .gap(gap)
        .child(pins::controls(open, span, compact, theme))
        .child(crate::zoom::clip_buttons(compact && !separate, theme));
    if separate {
        // Give the waveform actions the whole strip. A long source
        // name must not push the note controls out of reach.
        col()
            .w_full()
            .child(tool_strip(window, tools, gap, theme))
            .child(lane.px(8.0).h(TOP))
    } else {
        tool_strip(window, tools.child(lane), gap, theme)
    }
}

/// Leave the way out in sight even while the other controls scroll.
fn tool_strip(window: &Window, tools: El, gap: f32, theme: &Theme) -> El {
    row()
        .w_full()
        .h(TOP)
        .items_center()
        .px(5.0)
        .gap(gap)
        .child(
            el().key("clip-tools")
                .h_full()
                .grow(1.0)
                .min_w(0.0)
                .scroll_x()
                .child(tools),
        )
        .children(groove::shortcut(window, theme))
        .child(
            button("close-notes", "Close notes", theme)
                .child(shape::close(theme.text))
                .on_press(|window: &mut Window| window.open = None),
        )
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
                .absolute(8.0, row_of(key.into()))
                .font(theme::small())
                .color(theme.quiet),
        );
    }
    piano
}

/// The empty sheet: a line for every beat, and a darker row for every black key.
fn paper(clip: &Clip, width: f32, scale: f32, meter: Meter, step: Quarters, theme: &Theme) -> El {
    let height = f32::from(COUNT) * KEY;
    let mut black = String::new();
    for key in (0..COUNT).filter(|key| matches!(key % 12, 1 | 3 | 6 | 8 | 10)) {
        let y = row_of(key.into());
        // Writing to text can't fail.
        let _always = write!(black, "M0 {y} H{width} V{} H0 Z ", y + KEY);
    }
    let shape = Shape::new().fill_svg(&black, theme.control);
    let shape = crate::edit_grid::grid_lines(shape, (width, height), scale, step, theme);
    canvas(ruled(shape, (width, height), meter, scale, theme))
        .key("paper")
        .role("img")
        .label(format!("Empty sheet of {}", clip.name))
        .size(width, height)
        .hit()
}

/// A line for every beat, and a stronger one for every bar.
pub(crate) fn ruled(
    shape: Shape,
    (width, height): (f32, f32),
    meter: Meter,
    scale: f32,
    theme: &Theme,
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
        .stroke_svg(&lines, 1.0, LineCap::Butt, theme.over_control)
        .stroke_svg(&bars, 1.0, LineCap::Butt, theme.quiet)
}
