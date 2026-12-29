mod buffers;
mod clock;
mod keys;
mod outputs;

use std::cmp::Reverse;

pub(crate) use buffers::Buffers;

use project::Does;
use rune::{Align, Cx, El, HasPopup, ScrollSpec, Side, Tx, col, el, row, text};
use studio::{Command, Studio, latency};

use crate::{
    Window, glyph, inputs, shape, takes,
    theme::{self, Look, Theme},
    window::{self, Menu, Showing, Stage},
};

pub(crate) const HEIGHT: f32 = 50.0;

/// How many tracks the list of devices goes into. The slowest come first.
const MOST: usize = 4;

/// The part of the strip that nothing else has taken.
const FREE: &str = "free";

/// How wide that has to be for a sentence. With less there is too little left of it to
/// say what is wrong.
const SENTENCE: f32 = 160.0;

/// Where an export says how far it is or where it went.
const EXPORT: &str = "export-place";

/// How wide that has to be for `Exporting 100%`. With less it has a word or a number.
const WORDS: f32 = 108.0;

/// The strip along the top: where the song is, what has gone wrong, and the song
/// itself.
pub(crate) fn view(window: &Window, cx: &Cx<Window>, theme: &Theme) -> El {
    let theme = &theme.instrument();
    let studio = &window.studio;
    let wide = cx.window_size().0 >= 1200.0;
    // The room that the system takes for closing the window and so on.
    let inset = cx.titlebar_inset();
    let is_free = cx.layout_with(FREE, |rect| rect[2] >= SENTENCE);
    let has_room = is_free.unwrap_or(false);
    let sentence = has_room.then(|| problem_button(window, true, theme));
    let sentence = row()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .items_center()
        .justify_end()
        .children(sentence.flatten());
    let mark = (!has_room).then(|| problem_button(window, false, theme));
    row()
        .key("transport")
        .role("toolbar")
        .label("Transport")
        .on_secondary_press(transport_actions)
        .w_full()
        .h(HEIGHT)
        .pl(inset + 5.0)
        .pr(8.0)
        .gap(2.5)
        .items_center()
        .fill(theme.panel)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.line)
        .child(crate::library::opener(
            window,
            cx.window_size().0 >= 1520.,
            theme,
        ))
        .children(clock::place(window, cx, theme))
        .child(
            row()
                .key("select-view")
                .px(2.0)
                .py(2.0)
                .gap(1.0)
                .fill(if theme.look == Look::Folio {
                    theme.panel
                } else {
                    theme.ground
                })
                .radius(theme.edge(7.0))
                .children(views(window, wide, theme)),
        )
        .children(crate::arrangement::slicing::opener(window, theme))
        .child(takes::beside(window, capture(window, theme), theme))
        .children(inputs::status(window, theme))
        // Last, so that nothing moves away under a finger.
        .children(news(studio, theme))
        // What is in it takes no room from the rest, so a problem moves nothing either.
        .child(el().key(FREE).h_full().grow(1.0).child(sentence))
        .children(jobs(studio, cx, theme))
        .children(song(window, wide, theme))
        .children(mark.flatten())
}

/// What the song has to say while it plays. In a small window all of it makes room, and so do
/// the gaps in between.
fn news(studio: &Studio, theme: &Theme) -> Option<El> {
    let all = [
        ("held", studio.held()),
        ("late", late(studio)),
        ("gaps", gaps(studio)),
    ];
    let all = all.into_iter();
    let all = all.filter_map(|(key, words)| Some(status(key, &words?, theme)));
    let all: Vec<_> = all.collect();
    let place = row().min_w(0.0).shrink().gap(6.0).items_center();
    (!all.is_empty()).then(|| place.children(all))
}

/// That something is wrong, and what if there is room for a sentence. Otherwise it stands
/// under the name of the song and says how many problems there are. It is at the edge of the
/// strip, so it can be seen even if the strip has more in it than fits.
fn problem_button(window: &Window, has_room: bool, theme: &Theme) -> Option<El> {
    let problem = window.studio.problem()?;
    let count = window.studio.problems().len();
    let (short, whole) = match count {
        1 => ("Problem".to_owned(), problem.to_owned()),
        count => {
            let short = format!("{count} problems");
            let whole = format!("{short}: {problem}");
            (short, whole)
        }
    };
    let button = button("problem", "Problem", theme)
        .description(whole.as_str())
        .expanded(window.problem_open)
        .on_press(|window: &mut Window| window.problem_open = !window.problem_open);
    Some(if has_room {
        let words = text(whole.as_str()).font(theme.label()).color(theme.text);
        button.shrink().child(words.truncate())
    } else {
        let words = text(short.as_str()).font(theme::tiny()).color(theme.panel);
        button
            .pin(None, Some(37.0), Some(8.0), None)
            .h(12.0)
            .px(4.0)
            .fill(theme.text)
            .child(words)
    })
}

/// The pad can be chosen before there is a take.
fn capture(window: &Window, theme: &Theme) -> El {
    let enabled = window.stage == Stage::Map || window.studio.can_capture();
    let ink = if enabled { theme.text } else { theme.quiet };
    let capture = button("capture", "Capture", theme)
        .px(5.0)
        .gap(5.0)
        .radius(theme.edge(5.0))
        .fill(theme.panel)
        .press_fill(theme.on)
        .child(glyph::capture(ink));
    if window.stage != Stage::Map && !window.studio.can_capture() {
        return capture.disabled(true).child(word("Capture", theme));
    }
    let capture = capture.child(text("Capture").font(theme.label()).color(theme.text));
    let capture = window.on_stage(capture, Does::Capture, theme);
    if window.stage == Stage::Map {
        let mapped = window.mapped(Does::Capture);
        capture.gap(6.0).child(word(&mapped, theme))
    } else {
        capture
    }
}

/// The two views of the song.
fn views(window: &Window, wide: bool, theme: &Theme) -> [El; 2] {
    let view = |name: &str, showing: Showing| {
        let on = window.showing == showing;
        let (fill, ink) = match (theme.look, on) {
            (Look::Relay | Look::Orbit, true) => (theme.text, theme.well),
            (Look::Folio, active) => (theme.panel, if active { theme.text } else { theme.quiet }),
            (_, true) => (theme.on, theme.text),
            (_, false) => (theme.ground, theme.quiet),
        };
        button(&format!("show-{name}"), &format!("Show {name}"), theme)
            .h(30.0)
            .px(if wide { 8.0 } else { 4.0 })
            .gap(7.0)
            .radius(theme.edge(5.0))
            .checked(on)
            .fill(fill)
            .hover_fill(if on { fill } else { theme.over_control })
            .press_fill(if on { fill } else { theme.on })
            .children((on && theme.look == Look::Folio).then(|| {
                el().pin(Some(6.), None, Some(6.), Some(0.))
                    .h(2.)
                    .fill(theme.text)
                    .a11y_hidden()
            }))
            .children(wide.then(|| match showing {
                Showing::Launcher => glyph::launcher(ink),
                Showing::Arrangement => glyph::arrangement(ink),
            }))
            .child(text(name).font(theme.label()).color(ink))
            .on_press(move |window: &mut Window, tx: &mut Tx| {
                window.show(showing);
                crate::notes::first::focus(window, tx);
            })
    };
    [
        view("Launcher", Showing::Launcher),
        view("Arrangement", Showing::Arrangement),
    ]
}

fn switch(key: &str, name: &str, on: bool, theme: &Theme) -> El {
    button(key, name, theme)
        .help(name)
        .size(31.0, 32.0)
        .px(0.0)
        .radius(theme.edge(6.0))
        .checked(on)
        .fill(if on {
            theme.text
        } else {
            match theme.look {
                Look::Relay => theme.control,
                Look::Orbit => theme.ground,
                _ => theme.panel,
            }
        })
        .hover_fill(if on {
            theme.over_key()
        } else {
            theme.over_control
        })
        .press_fill(if on { theme.quiet } else { theme.on })
}

/// The song's name, and what can be done to it.
fn song(window: &Window, wide: bool, theme: &Theme) -> [El; 5] {
    let studio = &window.studio;
    let called = studio.name();
    let name = if studio.is_unsaved() {
        format!("{called} (unsaved)")
    } else {
        called.clone()
    };
    let mapping = window.stage == Stage::Map;
    let mode = |name: &str, on, icon: fn(_) -> El| {
        let ink = if on { theme.well } else { theme.text };
        switch(&name.to_lowercase(), name, on, theme)
            .h(24.0)
            .w(if wide { 57.0 } else { 35.0 })
            .gap(5.0)
            .children(wide.then(|| icon(ink)))
            .child(text(name).font(theme.label()).color(ink))
    };
    let map = mode("Map", mapping, glyph::map)
        .on_press(|window: &mut Window| window.map(window.stage != Stage::Map));
    let edit =
        mode("Edit", window.stage == Stage::Edit, glyph::edit).on_press(|window: &mut Window| {
            window.set_stage(if window.stage == Stage::Edit {
                Stage::Play
            } else {
                Stage::Edit
            });
        });
    let step = |name: &str, what: Option<&str>, command: Command| {
        let color = if what.is_some() {
            theme.text
        } else {
            theme.quiet
        };
        let shape = if name == "Undo" {
            glyph::undo
        } else {
            glyph::redo
        };
        button(&name.to_lowercase(), name, theme)
            .size(28.0, 32.0)
            .radius(theme.edge(5.0))
            .px(0.0)
            .fill(theme.panel)
            .press_fill(theme.on)
            .help(name)
            .description(what.unwrap_or_default())
            .child(shape(color))
            .disabled(what.is_none())
            .on_press(move |window: &mut Window| window.act(command.clone()))
    };
    let (undo, redo) = (studio.undo_name(), studio.redo_name());
    let project = button("project", "Project", theme)
        .h(24.0)
        .radius(theme.edge(5.0))
        .press_fill(theme.on)
        .description(called.as_str())
        .help("Project")
        .has_popup(HasPopup::Menu)
        .expanded(window.menu == Some(Menu::Project))
        .shrink()
        .min_w(42.0)
        // A long title must not displace the cause of a delay or the
        // progress of an export. The menu keeps the full title.
        .max_w(208.0)
        .gap(2.0)
        .pl(8.0)
        .pr(6.0)
        .child(
            text(name.as_str())
                .font(theme.label())
                .color(theme.text)
                .min_w(0.0)
                .shrink()
                .truncate(),
        )
        .child(shape::unfolded(theme.text))
        .on_press(|window: &mut Window| window.menu = Some(Menu::Project));
    [
        step("Undo", undo, Command::Undo),
        step("Redo", redo, Command::Redo),
        edit,
        map,
        project,
    ]
}

/// What can be done to all of the song.
pub(crate) fn project(window: &Window, height: f32, theme: &Theme) -> El {
    let item = |name: &str, act: fn(&mut Window, &mut Tx)| {
        button(&format!("project-{name}"), name, theme)
            .role("menuitem")
            .press_on_return()
            .w_full()
            .justify_start()
            .child(text(name).font(theme.label()).color(theme.text))
            .on_press(move |window: &mut Window, tx: &mut Tx| {
                window.menu = None;
                act(window, tx);
            })
    };
    list("project-menu", "project", (Side::Bottom, Align::End), theme)
        .role("menu")
        .label("Project menu")
        .max_h((height - HEIGHT - 12.).max(54.))
        .scroll(ScrollSpec::default())
        .focus_group()
        .modal(true, |window: &mut Window| window.menu = None)
        .child(item("New", |window, _| window::begin_anew(window)))
        .child(item("Open", window::open))
        .child(item("Save", |window, tx| window::save(window, tx, false)))
        .child(item("Save As", |window, tx| {
            window::save(window, tx, true);
        }))
        .child(item("Find sounds", crate::finding::open))
        .child(item(
            "Load rack on new track",
            crate::devices::racks::new_track,
        ))
        .child(item("Automation", crate::automation::open))
        .child(item("Export", |_, tx| window::export(tx)))
        .child(item("Takes", |window, tx| window.switch_takes(true, tx)))
        .children((window.studio.problems().len() > 0).then(|| {
            // What says so in a narrow strip is lower than anything else that is pressed.
            item("Problems", |window, _| window.problem_open = true)
        }))
}

/// Both jobs fit in one column even while recording. Show which
/// is which in a narrow window and keep the full words for a reader.
fn jobs(studio: &Studio, cx: &Cx<Window>, theme: &Theme) -> Option<El> {
    let room = cx
        .layout_with(EXPORT, |rect| rect[2] >= WORDS)
        .unwrap_or(false);
    let bounce = studio.bounce_progress().map(|words| {
        let companion = studio.exporting().is_some() || studio.export_notice().is_some();
        let short = if companion {
            "Bounce"
        } else {
            words.strip_prefix("Bouncing ").unwrap_or("Waits")
        };
        said(("stop-bounce", "Stop bounce"), &words, short, room, theme)
            .on_press(|window: &mut Window| window.act(Command::StopBounce))
    });
    let export = export(studio, bounce.is_some(), room, theme);
    let both = bounce.is_some() && export.is_some();
    let width = if bounce.is_some() { 50.0 } else { 37.5 };
    if bounce.is_none() && export.is_none() {
        return None;
    }
    let buttons = bounce.into_iter().chain(export).map(El::w_full);
    // Ask for the same width with short words, so the choice stays put.
    let place = col()
        .key(EXPORT)
        .shrink_by(1_000.0)
        .min_w(width)
        .child(el().w(WORDS + 6.0).h(0.0))
        .child(
            col()
                .w_full()
                .gap(if both { 1.0 } else { 0.0 })
                .children(buttons),
        );
    Some(place)
}

fn export(studio: &Studio, both: bool, room: bool, theme: &Theme) -> Option<El> {
    let button = if let Some(words) = studio.export_progress() {
        let short = if both {
            "Export"
        } else {
            words.strip_prefix("Exporting ").unwrap_or("Waits")
        };
        said(("export", "Stop export"), &words, short, room, theme)
            .on_press(|window: &mut Window| window.act(Command::StopExport))
    } else {
        let notice = studio.export_notice()?;
        said(("exported", "Dismiss export"), notice, "Done", room, theme)
            .on_press(|window: &mut Window| window.act(Command::DismissExport))
    };
    Some(button)
}

/// A button that has its words cut where the room ends, or others if there is too little.
fn said((key, name): (&str, &str), words: &str, short: &str, has_room: bool, theme: &Theme) -> El {
    let button = button(key, name, theme).description(words);
    if has_room {
        let words = text(words).font(theme.label()).color(theme.text);
        button.child(words.truncate())
    } else {
        let short = text(short).font(theme::small()).color(theme.text);
        button.px(4.0).child(short)
    }
}

/// How long each monitored input takes. The song has a latency of its own.
pub(crate) fn latencies(window: &Window, buffers: Buffers, height: f32, theme: &Theme) -> El {
    let studio = &window.studio;
    let rate = studio.sample_rate();
    let line = |name: &str, time: &str| {
        row()
            .w_full()
            .h(20.0)
            .gap(16.0)
            .items_center()
            .justify_between()
            .child(
                text(name)
                    .font(theme.label())
                    .color(theme.text)
                    .shrink()
                    .truncate(),
            )
            .child(word(time, theme))
    };
    // The outputs need their room as well while they are shown.
    let most = if window.outputs.is_some() {
        500.0
    } else {
        410.0
    };
    let tall = (height - HEIGHT - 8.0).clamp(180.0, most);
    let panel = list("latencies", "latency", (Side::Bottom, Align::Start), theme)
        .role("group")
        .label("Buffer size and latency")
        .w(330.0)
        .gap(8.0)
        .max_h(tall)
        .child(buffers.view(theme))
        .child(outputs::view(window, tall, theme))
        .child(el().w_full().h(1.0).fill(theme.line));
    let mut list = col()
        .key("latency-list")
        .role("list")
        .label("Latency")
        .w_full()
        .gap(2.0)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default());
    let mut monitors: Vec<_> = window.monitors().collect();
    if !monitors.is_empty() {
        list = list.child(word("Monitor", theme));
        monitors.sort_by(|(_, a), (_, b)| b.ms.total_cmp(&a.ms));
        for (track, delay) in monitors {
            let name = match &delay.device {
                Some(device) => format!("{track} · {device}"),
                None => track.to_owned(),
            };
            list = list.child(line(&name, &delay.time()));
        }
    }
    list = list.child(line("Song latency", &latency(studio.latency(), rate)));
    let tracks = studio.project().strips().zip(studio.latencies());
    let mut tracks: Vec<_> = tracks.filter(|(_, chain)| !chain.is_empty()).collect();
    tracks.sort_by_key(|(_, chain)| {
        Reverse(
            chain
                .iter()
                .map(|(_, latency)| u64::from(latency.get()))
                .sum::<u64>(),
        )
    });
    for (track, chain) in tracks.into_iter().take(MOST) {
        list = list.child(word(&track.name, theme));
        for (device, frames) in chain {
            list = list.child(line(device, &latency(*frames, rate)));
        }
    }
    panel.child(list)
}

/// All of what has gone wrong. There is hardly ever room for that in the strip.
pub(crate) fn problem(window: &Window, theme: &Theme) -> Option<El> {
    let problems = window.studio.problems();
    if !window.problem_open || problems.len() == 0 {
        return None;
    }
    let words = |problem| {
        let words = text(problem).font(theme.label()).color(theme.text);
        words.w_full().wrap()
    };
    // Whoever presses it has seen all that are here.
    let dismiss = word_button("Dismiss", true, theme, |window, _| {
        let count = window.studio.problems().len();
        for _ in 0..count {
            window.act(Command::Dismiss);
        }
    });
    let all = col()
        .key("all-problems")
        .w_full()
        .gap(8.0)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .children(problems.map(words));
    let whole = list("problems", "problem", (Side::Bottom, Align::End), theme)
        .w(360.0)
        .max_h(240.0)
        .gap(8.0)
        .child(all)
        .child(row().child(dismiss));
    Some(whole)
}

/// Something that opens beside a button.
pub(crate) fn list(key: &str, by: &str, (side, align): (Side, Align), theme: &Theme) -> El {
    col()
        .key(key.to_owned())
        .anchored(by.to_owned(), side, align, 4.0)
        .padding(10.0)
        .gap(2.0)
        .radius(theme.edge(3.0))
        .fill(theme.control)
        .border(1.0, theme.line)
}

fn status(key: &str, words: &str, theme: &Theme) -> El {
    text(words)
        .key(key.to_owned())
        .role("status")
        .font(if theme.look == Look::Orbit {
            theme.number()
        } else {
            theme.label()
        })
        .color(theme.text)
        .shrink()
        .truncate()
}

/// The plugin whose sound was not there in time most often.
fn gaps(studio: &Studio) -> Option<String> {
    let (name, gaps) = studio.gaps()?;
    let gaps = match gaps {
        1 => "1 gap".to_owned(),
        gaps => format!("{gaps} gaps"),
    };
    Some(format!("{name} {gaps}"))
}

/// Notes that this computer was too slow for.
fn late(studio: &Studio) -> Option<String> {
    match studio.now()?.late {
        0 => None,
        1 => Some("1 late note".into()),
        late => Some(format!("{late} late notes")),
    }
}

pub(crate) fn word(words: &str, theme: &Theme) -> El {
    text(words).font(theme.label()).color(theme.quiet)
}

/// Something to press, with a name for those who can't see it.
pub(crate) fn button(key: &str, name: &str, theme: &Theme) -> El {
    row()
        .key(key.to_owned())
        .role("button")
        .label(name)
        .focusable(true)
        .focus_ring(1.5, 1.0, theme.text)
        .h(24.0)
        .px(8.0)
        .radius(theme.edge(3.0))
        .fill(theme.control)
        .hover_fill(theme.over_control)
        .items_center()
        .justify_center()
}

fn word_button(name: &str, enabled: bool, theme: &Theme, press: fn(&mut Window, &mut Tx)) -> El {
    let color = if enabled { theme.text } else { theme.quiet };
    button(&name.to_lowercase(), name, theme)
        .child(text(name).font(theme.label()).color(color))
        .disabled(!enabled)
        .on_press(press)
}

fn transport_actions(w: &mut Window, at: rune::PointerPress, tx: &mut Tx) {
    let mut p = crate::context::Popup::new("Transport", "play");
    let state = |on| if on { "On" } else { "Off" };
    p.item("Loop", state(w.studio.project().region.on), true, |w, _| {
        w.switch_loop();
    });
    p.item(
        "Metronome",
        state(w.studio.has_metronome()),
        true,
        |w, _| w.switch_metronome(),
    );
    p.add("Buffer size and latency…", |w, _| w.show_latency(true));
    p.add("Takes…", |w, tx| w.switch_takes(true, tx));
    p.open(w, at, tx);
}
