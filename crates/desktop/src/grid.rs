mod identity;
mod labels;
mod strips;
mod transfer;

use project::{Does, Edit, Named, Slot};
use rune::{Color, El, HasPopup, Tx, col, el, row, text};
use studio::{Command, Mark, Studio};

use strips::{chains, controls, inputs, most_controls, outputs, pans, sends, stops, volumes};

pub(crate) use labels::Labels;
use transfer::Places;

use crate::{
    Window, drops,
    mixer::Which,
    naming::field,
    shape,
    theme::{self, Theme},
    waves,
    window::{Menu, Stage},
};

const ROW: f32 = 24.0;
pub(crate) const SCENES: f32 = 150.0;
const TRACK: f32 = 118.0;

/// The band of color over a column, and below its name the scope.
const BAND: f32 = 3.0;
const SCOPE: f32 = 40.0;
const TOP: f32 = BAND + ROW + SCOPE;

/// How high the meters are at most, and at least.
const HIGH: f32 = 148.0;
const LOW: f32 = 44.0;

/// The rows that are there whatever is in the song: what stops a track, its pan, and its
/// devices. Below them are two rows of clips that can always be seen.
const FIXED: f32 = ROW * 5.0;

/// How wide the button is that a track's color is chosen with.
const HUE: f32 = 22.0;

/// The Launcher: a column for each track, and a row for each scene.
pub(crate) fn view(window: &Window, height: f32, theme: &Theme) -> El {
    let (_, rows) = window.size();
    let sends = sends(window, theme);
    let outputs = outputs(window, theme);
    let inputs = inputs(window, theme);
    let lanes = most_controls(window);
    let extras = {
        let rows = [&inputs, &outputs].into_iter().flatten().count();
        lanes + sends.len() + rows
    };
    let mut room = Room::of(height, extras);
    if theme.look != theme::Look::Original && room.strips {
        room.align(height, extras, rows);
    }
    let places = (window.stage == Stage::Edit).then(|| Places::of(window));
    let places = places.as_ref();
    let mut grid = col()
        .key("launcher")
        .child(names(window, room, places, theme));
    for row in 0..rows {
        grid = grid
            .child(scene(window, row, places, theme).key(format!("row-{}", window.scene_id(row))));
    }
    if window.stage == Stage::Edit {
        let add = small("new-scene", "New scene", shape::add(theme.text), theme);
        let add = add
            .w(SCENES)
            .on_press(|window: &mut Window| window.act(Command::Edit(Edit::AddScene)));
        let add = row().key("another").h(ROW).child(first(theme).child(add));
        grid = grid.child(add);
    }
    let below = col().key("mixer");
    let below = if room.strips {
        below.sticky_bottom(0.0)
    } else {
        below
    };
    let mut below = below
        .border_sides([1.0, 0.0, 0.0, 0.0], theme.line)
        .child(stops(window, theme).key("stops"))
        .child(volumes(window, room.meter, theme).key("volumes"))
        .child(pans(window, theme).key("pans"))
        .children(sends)
        .children(outputs)
        .children(inputs)
        .child(chains(window, theme).key("chains"));
    for line in 0..lanes {
        let controls = controls(window, line, theme);
        below = below.child(controls.key(format!("controls-{line}")));
    }
    el().key("grid")
        .role("grid")
        .label("Launcher")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll_xy()
        .directional_focus()
        // The strips are always at the bottom, however few rows there are.
        .child(
            grid.min_h_frac(1.0)
                .child(
                    el().grow(1.0).children(
                        window
                            .studio
                            .project()
                            .can_begin_clip()
                            .then(|| el().w(SCENES - 1.0).h_full().fill(theme.panel)),
                    ),
                )
                .child(below),
        )
}

/// What there is room for in the Launcher.
#[derive(Clone, Copy)]
struct Room {
    /// How high the meters are.
    meter: f32,
    /// There is a scope below each name.
    scopes: bool,
    /// The strips stay in sight.
    strips: bool,
}

impl Room {
    /// When the mixer is pinned, fit one more whole scene above it if
    /// doing so keeps the full travel of a short fader.
    fn align(&mut self, height: f32, extras: usize, rows: usize) {
        let top = if self.scopes { TOP } else { TOP - SCOPE };
        let controls = f32::from(u16::try_from(extras + 3).unwrap_or(u16::MAX));
        let free = height - top - controls * ROW - 1.0 - self.meter;
        let count = f32::from(u16::try_from(rows).unwrap_or(u16::MAX));
        if free > 0. && free < count * ROW {
            let more = (free / ROW).ceil() * ROW - free;
            if self.meter - more >= LOW {
                self.meter -= more;
            }
        }
    }

    /// What fits if the Launcher has this much of the window. The scopes go first, and then
    /// the strips have to be scrolled to.
    fn of(height: f32, rows: usize) -> Self {
        let lines = u16::try_from(rows).unwrap_or(u16::MAX);
        let left = height - TOP - FIXED - ROW * f32::from(lines);
        let scopes = left >= LOW;
        let left = if scopes { left } else { left + SCOPE };
        Self {
            meter: (left * 0.6).round().clamp(LOW, HIGH),
            scopes,
            strips: left >= LOW,
        }
    }
}

/// The first cell of a row, which stays in sight.
fn first(theme: &Theme) -> El {
    row().w(SCENES).h(ROW).sticky_left(0.0).fill(theme.ground)
}

/// The top of a column: its color, and below its name what it sounds like.
fn top(window: &Window, which: Which, (width, room): (f32, Room), name: El, theme: &Theme) -> El {
    let paint = window.paint(which, theme);
    let strip = which.map(|track| window.studio.project().tracks[track].id.get());
    let size = (width - 1.0, SCOPE);
    let sound = room.scopes.then(|| {
        window
            .scopes
            .view(strip, size, (window.beats(), paint), theme)
    });
    let number = which.unwrap_or(window.size().0);
    col()
        .key(format!("top-{}", window.track_id(number)))
        .w(width)
        .fill(theme.panel)
        .border_sides([0.0, 1.0, 0.0, 0.0], theme.ground)
        .child(identity::band(width - 1., paint, theme))
        .child(name)
        .children(sound)
}

/// The names of the tracks, which stay in sight. Pressing one has the keys of a
/// controller play it.
fn names(window: &Window, room: Room, places: Option<&Places>, theme: &Theme) -> El {
    let mix = row().w(SCENES).h(ROW).px(8.0).items_center();
    let mix = mix
        .child(name("Mix", true, theme).font(theme.strip_title()))
        .children(places.map(|p| p.header(theme)));
    let mix = top(window, None, (SCENES, room), mix, theme).sticky_left(0.0);
    let height = if room.scopes { TOP } else { TOP - SCOPE };
    let mut names = row()
        .h(height)
        .sticky_top(0.0)
        .fill(theme.ground)
        .child(mix);
    let plays_on = window.studio.plays_on();
    if let Some(places) = places {
        for (index, track) in window.studio.project().tracks.iter().enumerate() {
            let what = Named::Track(index);
            let delete = Edit::RemoveTrack(index);
            let change = changing(
                window,
                what,
                &track.name,
                delete,
                TRACK - HUE,
                places,
                theme,
            );
            let change = row().h(ROW).child(hue(window, index, theme)).child(change);
            names = names.child(top(window, Some(index), (TRACK, room), change, theme));
        }
        let add = small("new-track", "New track", shape::add(theme.text), theme)
            .on_press(|window: &mut Window| window.act(Command::Edit(Edit::AddTrack)));
        let inside = name("Return", true, theme);
        let add_return = small("new-return", "New return", shape::add(theme.text), theme)
            .gap(6.0)
            .child(inside)
            .w(80.0)
            .on_press(|window: &mut Window| window.act(Command::Edit(Edit::AddReturn)));
        return names.child(add).child(add_return);
    }
    for (index, track) in window.studio.project().tracks.iter().enumerate() {
        let on = plays_on == Some(index);
        let header = row()
            .key(format!("track-{}", window.track_id(index)))
            .role("button")
            .label(format!("Keys play {}", window.labels.tracks[index]))
            .help(window.labels.tracks[index].as_str())
            .checked(on)
            .focusable(true)
            .focus_ring(1.5, -1.0, theme.text)
            .w(TRACK)
            .h(ROW)
            .px(8.0)
            .items_center()
            .hover_fill(theme.over_control)
            .fill(if on { theme.on } else { theme.panel })
            .children(identity::header(index, on, theme))
            .child(name(&track.name, true, theme).font(theme.strip_title()))
            .on_press(move |window: &mut Window| {
                let on = window.studio.plays_on() == Some(index);
                window.act(Command::PlayOn((!on).then_some(index)));
            });
        names = names.child(top(window, Some(index), (TRACK, room), header, theme));
    }
    names
}

/// The color of a track, to choose another one.
fn hue(window: &Window, track: usize, theme: &Theme) -> El {
    let project = window.studio.project();
    let (called, hue) = (&window.labels.tracks[track], project.hue(track));
    let key = format!("hue-{}", window.track_id(track));
    small(
        &key,
        &format!("Color of {called}"),
        swatch(hue, theme),
        theme,
    )
    .w(HUE)
    .px(5.0)
    .a11y_value(theme::name_of(hue))
    .has_popup(HasPopup::Menu)
    .expanded(window.menu == Some(Menu::Color(track)))
    .on_press(move |window: &mut Window, tx: &mut Tx| {
        window.open_menu(Menu::Color(track), tx);
    })
}

/// A little of a color.
pub(crate) fn swatch(hue: u16, theme: &Theme) -> El {
    let color = theme.paint(hue).signal;
    el().size(10.0, 10.0).radius(2.0).fill(color)
}

/// A name that can be changed, and a way to be rid of what it names.
fn changing(
    window: &Window,
    what: Named,
    called: &str,
    delete: Edit,
    width: f32,
    places: &Places,
    theme: &Theme,
) -> El {
    if let Some(field) = field(window, what, width, theme) {
        return field;
    }
    let key = window.named_id(what);
    let (label, place): (&str, _) = match what {
        Named::Scene(index) => (&places.scenes[index], places.scene(window, index, theme)),
        Named::Track(index) => (&places.tracks[index], None),
        Named::Clip(_) => (called, None),
    };
    let rename = small(
        &format!("rename-{key}"),
        &format!("Rename {label}"),
        name(called, true, theme),
        theme,
    );
    let rename = rename
        .w(width - if place.is_some() { 2.0 * ROW } else { ROW })
        .press_on_return()
        .on_press(move |window: &mut Window, tx: &mut Tx| window.name(what, tx));
    let delete_it = small(
        &format!("delete-{key}"),
        &format!("Delete {label}"),
        shape::close(theme.quiet),
        theme,
    );
    let delete_it = delete_it.on_press(move |window: &mut Window| {
        window.act(Command::Edit(delete.clone()));
    });
    row()
        .w(width)
        .h(ROW)
        .child(rename)
        .children(place)
        .child(delete_it)
}

/// Something to press while editing.
pub(crate) fn small(key: &str, name: &str, inside: El, theme: &Theme) -> El {
    row()
        .key(key.to_owned())
        .role("button")
        .label(name)
        .focusable(true)
        .focus_ring(1.5, -1.0, theme.text)
        .w(ROW)
        .h(ROW)
        .px(7.0)
        .items_center()
        .radius(theme.mixer_edge())
        .fill(theme.control)
        .hover_fill(theme.over_control)
        .border(1.0, theme.ground)
        .child(inside)
}

pub(crate) fn name(name: &str, loud: bool, theme: &Theme) -> El {
    text(name)
        .font(theme.label())
        .color(if loud { theme.text } else { theme.quiet })
        .truncate()
        .grow(1.0)
}

/// One scene: its own button, and a slot for each track.
fn scene(window: &Window, index: usize, places: Option<&Places>, theme: &Theme) -> El {
    let studio = &window.studio;
    let called = studio.project().scenes[index].name.as_str();
    // Where it would land if it were launched now, so that the moment it
    // becomes too late for the next bar can be seen.
    let lands = studio.now().and_then(|now| *now.lands.get(index)?);
    let does = Does::LaunchScene(short(index));
    let button = Cell {
        key: format!("scene-{}", window.scene_id(index)),
        name: format!("Launch {}", window.labels.scenes[index]),
        width: SCENES,
        does,
    };
    let lands = lands.map_or_default(|at| studio.point(at, false));
    let button = button
        .view(window, theme)
        .child(shape::play(theme.text))
        .child(name(called, true, theme));
    let button = if theme.indexed && index.is_multiple_of(4) {
        button.child(el().absolute(0., 0.).size(SCENES - 2., 1.).fill(theme.line))
    } else {
        button
    };
    let button = if let Some(places) = places {
        let (what, delete) = (Named::Scene(index), Edit::RemoveScene(index));
        changing(window, what, called, delete, SCENES, places, theme)
    } else {
        with_note(button, window, does, (&lands, theme.quiet))
    };
    let button = first(theme).child(button);
    let mut scene = row().h(ROW).role("row").child(button);
    for track in 0..window.size().0 {
        scene = scene.child(slot(window, track, index, places, theme));
    }
    scene
}

pub(crate) fn slot_key(window: &Window, track: usize, scene: usize) -> String {
    let (track, scene) = (window.track_id(track), window.scene_id(scene));
    format!("slot-{track}-{scene}")
}

/// Use the actual slot in the first clip editor. Its launch time, keyboard
/// mapping and progress must stay the same as on the full stage.
pub(crate) fn first_slot(window: &Window, theme: &Theme) -> El {
    let called = title(&window.studio, 0, 0);
    slot(window, 0, 0, None, theme)
        .help(format!("Launch {called}"))
        .description(format!("Launch {called}"))
}

fn slot_mark(
    window: &Window,
    (track, index): (usize, usize),
    mark: Mark,
    ink: Color,
    ready: Color,
    theme: &Theme,
) -> (El, String, String) {
    let studio = &window.studio;
    let play = if window.writing_first_clip() {
        crate::glyph::play
    } else {
        shape::play
    };
    match mark {
        Mark::Empty | Mark::Ready => {
            let ready = match studio.slot(track, index) {
                Slot::BackToArrangement => shape::back(theme.quiet),
                Slot::Clip(_) => play(ready),
                Slot::Stop | Slot::Empty => shape::stop(theme.quiet),
            };
            (ready, String::new(), String::new())
        }
        Mark::Playing => (play(ink), String::new(), "playing".into()),
        Mark::Queued { at, held } => {
            let state = format!("plays at {}", studio.launch_point(track, at, held));
            (shape::queued(theme.text), studio.point(at, false), state)
        }
        Mark::Stopping { at, held } => {
            let state = format!("stops at {}", studio.launch_point(track, at, held));
            (shape::stopping(ink), studio.point(at, false), state)
        }
    }
}

fn slot_name(called: &str, mark: Mark, writing: bool, joined: bool, theme: &Theme) -> El {
    let words = if writing && mark == Mark::Ready {
        text(format!("Launch {called}"))
    } else if joined {
        text(format!("× {called}"))
    } else {
        text(called)
    };
    words
        .font(if writing {
            theme.title()
        } else if theme.indexed {
            theme.label()
        } else {
            theme::label()
        })
        .truncate()
}

fn slot(window: &Window, track: usize, index: usize, places: Option<&Places>, theme: &Theme) -> El {
    let studio = &window.studio;
    let mark = studio.mark(track, index);
    if mark == Mark::Empty {
        let slot = empty(window, track, index, places, theme);
        return drops::on_slot(slot, window, (track, index), theme);
    }
    let called = title(studio, track, index);
    let has_clip = studio.clip(track, index).is_some();
    let paint = window.paint(Some(track), theme);
    let is_on = matches!(mark, Mark::Playing | Mark::Stopping { .. }) && has_clip;
    let ink = if is_on { paint.ink } else { theme.text };
    let (drawn, lands, state) = slot_mark(window, (track, index), mark, ink, paint.drawn, theme);
    let does = Does::LaunchSlot {
        track: short(track),
        row: short(index),
    };
    let place = places
        .filter(|_| has_clip)
        .map(|p| p.clip(window, index, track, called, theme));
    let writing = window.writing_first_clip();
    let (width, height) = if writing {
        (146.0, 34.0)
    } else if place.is_some() {
        (TRACK - ROW, ROW)
    } else {
        (TRACK, ROW)
    };
    let cell = Cell {
        key: slot_key(window, track, index),
        name: window.labels.slot(track, index, called),
        width,
        does,
    };
    // A clip has the color of its track, and in full only while it is heard.
    let clip = studio.clip(track, index);
    let joined = clip.is_some_and(|clip| clip.sounds.iter().any(|cut| cut.crossfade.is_some()));
    let words = slot_name(called, mark, writing, joined, theme);
    let mut slot = cell
        .view(window, theme)
        .h(height)
        .a11y_value(state)
        .child(drawn);
    if writing {
        slot = slot.clip_rounded(theme.edge(6.0)).px(11.0).gap(10.0);
    }
    if joined && window.stage != Stage::Map {
        slot = slot.description_static("Crossfade");
    }
    slot = if is_on {
        let signal = if writing {
            theme.note_ground(paint)
        } else {
            paint.signal
        };
        slot.fill(signal)
            .hover_fill(signal)
            .child(words.color(paint.ink).grow(1.0))
    } else if has_clip {
        identity::idle(slot, theme, paint, height).child(words.color(theme.text).grow(1.0))
    } else {
        slot.child(name(called, mark != Mark::Ready, theme))
    };
    if let Mark::Queued { .. } = mark {
        slot = slot.border(2.0, paint.signal);
    }
    slot = with_note(slot, window, does, (&lands, ink));
    if has_clip {
        // Any other time, the other button opens it.
        slot = slot.on_secondary_press(move |window: &mut Window, _, _| {
            window.open_slot(track, index);
        });
        if window.stage == Stage::Edit {
            slot = slot
                .press_on_return()
                .on_press(move |window: &mut Window| window.open_slot(track, index));
        }
    }
    if clip.is_some_and(|clip| waves::is_missing(studio, clip)) {
        slot = slot.child(shape::broken((width, ROW), 1.0, theme.quiet));
    }
    let on = matches!(mark, Mark::Playing | Mark::Stopping { .. });
    if on && has_clip {
        let progress = el()
            .absolute(0.0, height - 5.0)
            .size(width - 2.0, 3.0)
            .origin(0.0, 0.5)
            .live_w_frac(&window.progress[track])
            .fill(paint.ink);
        slot = slot.child(progress);
    }
    if let Some(place) = place {
        slot = row().size(TRACK, ROW).child(slot).child(place);
    }
    drops::on_slot(slot, window, (track, index), theme)
}

/// An empty slot is only there to be filled.
fn empty(
    window: &Window,
    track: usize,
    index: usize,
    places: Option<&Places>,
    theme: &Theme,
) -> El {
    let Some(places) = places else {
        // It is there to be seen, so that the rows and columns are.
        return el()
            .key(slot_key(window, track, index))
            .w(TRACK)
            .h(ROW)
            .fill(theme.panel)
            .border(1.0, theme.ground);
    };
    let (track_name, scene) = (&places.tracks[track], &places.scenes[index]);
    let cell = Cell {
        key: slot_key(window, track, index),
        name: format!("New clip on {track_name} in {scene}"),
        width: TRACK,
        does: Does::LaunchSlot {
            track: short(track),
            row: short(index),
        },
    };
    cell.view(window, theme)
        .fill(theme.ground)
        .child(shape::add(theme.quiet))
        .on_press(move |window: &mut Window| window.open_slot(track, index))
}

fn title(studio: &Studio, track: usize, index: usize) -> &str {
    match studio.slot(track, index) {
        Slot::Stop => "Stop",
        Slot::BackToArrangement => "Arrangement",
        Slot::Empty | Slot::Clip(_) => studio
            .clip(track, index)
            .map_or("", |clip| clip.name.as_str()),
    }
}

/// Something in the grid that can be pressed.
struct Cell {
    key: String,
    /// For those who can't see it.
    name: String,
    width: f32,
    does: Does,
}

impl Cell {
    /// The gap around a cell is part of it, so that there is nothing between two
    /// of them to hit by mistake.
    fn view(self, window: &Window, theme: &Theme) -> El {
        let Self {
            key,
            name,
            width,
            does,
        } = self;
        let cell = row()
            .key(key)
            .role("button")
            .label(name)
            .focusable(true)
            .press_on_return()
            .focus_ring(1.5, -1.0, theme.text)
            .w(width)
            .h(ROW)
            .px(7.0)
            .gap(6.0)
            .items_center()
            .fill(if theme.look == theme::Look::Folio {
                theme.panel
            } else {
                theme.control
            })
            .hover_fill(theme.over_control)
            .radius(if theme.look == theme::Look::Orbit {
                6.0
            } else {
                0.0
            })
            .border(1.0, theme.ground);
        window.on_stage(cell, does, theme)
    }
}

/// Put something short at the end of a cell. While mapping, that is the pad or
/// knob that does the same.
fn with_note(cell: El, window: &Window, does: Does, (note, color): (&str, Color)) -> El {
    let mapped;
    let note = if window.stage == Stage::Map {
        mapped = window.mapped(does);
        mapped.as_str()
    } else {
        note
    };
    if note.is_empty() {
        return cell;
    }
    cell.child(text(note).font(theme::small()).color(color))
}

/// Files count tracks and scenes with 32 bits.
fn short(index: usize) -> u32 {
    u32::try_from(index).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::Room;

    #[test]
    fn a_control_send_and_output_leave_two_rows_of_clips_in_sight() {
        let full = Room::of(303.0, 3);
        assert!(full.scopes && full.strips);
        let shorter = Room::of(302.0, 3);
        assert!(!shorter.scopes && shorter.strips);
        assert!(Room::of(263.0, 3).strips);
        assert!(!Room::of(262.0, 3).strips);
        assert!(Room::of(262.0, 2).strips);
    }
}
