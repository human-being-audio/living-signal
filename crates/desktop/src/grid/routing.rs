//! The controls in a Launcher column and beside the Arrangement's device chain
//! operate on the same track. Opening either view is just a layout change.

use super::{ROW, SCENES, TRACK, first, name, small};
use crate::{
    Window, inputs,
    mixer::{Knob, fader},
    shape,
    theme::Theme,
    transport::button,
    window::{Menu, Showing, Stage},
};
use project::Edit;
use rune::{El, ScrollSpec, Tx, col, el, row, text};
use studio::Command;

#[derive(Default)]
pub(crate) struct Routing {
    io: bool,
    /// Until the player chooses, reveal sends when a return first appears.
    sends: Option<bool>,
    strip: bool,
}

fn tab(key: &str, label: &str, title: &str, selected: bool, t: &Theme) -> El {
    let ink = if selected { t.well } else { t.text };
    button(key, label, t)
        .press_on_return()
        .px(4.)
        .checked(selected)
        .fill(if selected { t.text } else { t.control })
        .hover_fill(if selected { t.text } else { t.over_control })
        .child(text(title).font(t.label()).color(ink))
}

pub(super) fn tabs(w: &Window, sends: bool, t: &Theme) -> Option<El> {
    if w.stage != Stage::Play {
        return None;
    }
    let io = tab("io", "Inputs and outputs", "I/O", w.routing.io, t)
        .w(29.)
        .help("MIDI, audio, monitoring and output")
        .on_press(|w: &mut Window, tx: &mut Tx| {
            w.routing.io = !w.routing.io;
            if w.routing.io {
                tx.scroll_into_view("outputs");
            }
        });
    let targets = tab("sends", "Sends", "Sends", sends, t)
        .w(44.)
        .help("Show sends and add a return")
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            w.routing.sends = Some(!sends);
            if !sends {
                tx.scroll_into_view("new-return");
            }
        });
    Some(row().gap(2.).child(io).child(targets))
}

pub(super) fn reveal(w: &mut Window, track: usize, tx: &mut Tx) {
    if w.showing == Showing::Arrangement {
        w.show_devices(track);
        w.routing.strip = true;
        tx.scroll_into_view(format!("track-{}", w.track_id(track)));
    } else {
        w.routing.io = true;
        w.routing.sends = Some(true);
        tx.scroll_into_view(format!("output-{}", w.track_id(track)));
    }
}

fn midi(w: &Window, track: usize, t: &Theme) -> El {
    let on = w.studio.plays_on() == Some(track);
    let title = if on { "All inputs" } else { "Off" };
    let help = "Play this track from all MIDI inputs and channels. Only one track takes the keys.";
    let key = format!("midi-{}", w.track_id(track));
    let label = format!("MIDI input of {}", w.labels.tracks[track]);
    tab(&key, &label, title, on, t)
        .w(TRACK)
        .a11y_value(title)
        .help(help)
        .description(help)
        .border(1., t.ground)
        .on_press(move |w: &mut Window| w.act(Command::PlayOn((!on).then_some(track))))
}

fn monitor(w: &Window, track: usize, t: &Theme) -> El {
    let enabled = w.studio.listens_to(track).is_some();
    let on = w.studio.is_monitoring(track);
    let help = if enabled {
        "Hear this input through the track. The input is recorded during playback even with monitoring off."
    } else {
        "Choose an audio input first. Playback records the input even with monitoring off."
    };
    let words = w.monitor_state(track);
    let key = format!("hear-{}", w.track_id(track));
    let label = format!("Monitor {}", w.labels.tracks[track]);
    let ink = if on { t.text } else { t.quiet };
    small(&key, &label, shape::monitor(ink), t)
        .press_on_return()
        .gap(5.)
        .w(TRACK)
        .checked(on)
        .disabled(!enabled)
        .help(help)
        .description(help)
        .a11y_value(words.as_str())
        .fill(if on { t.on } else { t.control })
        .child(name(&words, enabled, t))
        .on_press(move |w: &mut Window| {
            if w.studio.listens_to(track).is_some() {
                w.act(Command::Monitor { track, on: !on });
            }
        })
}

fn output(w: &Window, track: usize, t: &Theme) -> El {
    let project = w.studio.project();
    let into = project.tracks[track].into.map(|at| at as usize);
    let (called, mix, numbered) = into
        .and_then(|i| {
            let label = w.labels.tracks.get(i)?;
            let to = project.tracks.get(i)?;
            let numbered = (label != &to.name).then_some((i + 1, &to.name));
            Some((label.as_str(), to.mix, numbered))
        })
        .unwrap_or(("Mix", project.master.mix, None));
    // Give the space of the arrow to Muted. For names that need a track
    // number, keep the number outside the part that can be cut short.
    let destination = if mix.muted {
        format!("Muted · {called}")
    } else {
        called.to_owned()
    };
    let (first, rest) = match (mix.muted, numbered) {
        (true, Some((number, plain))) => (
            text(format!("Muted · {number}"))
                .font(t.label())
                .color(t.text),
            Some(name(plain, false, t)),
        ),
        (true, None) => (name(&destination, false, t), None),
        (false, _) => (shape::later(t.quiet), Some(name(called, false, t))),
    };
    small(
        &format!("output-{}", w.track_id(track)),
        &format!("{} goes into", w.labels.tracks[track]),
        first,
        t,
    )
    .press_on_return()
    .px(4.)
    .gap(4.)
    .children(rest)
    .w(TRACK)
    .a11y_value(destination.as_str())
    .help(destination.as_str())
    .expanded(w.menu == Some(Menu::Output(track)))
    .on_press(move |w: &mut Window| w.menu = Some(Menu::Output(track)))
}

fn tag(words: &str, width: f32, t: &Theme) -> El {
    row()
        .w(width)
        .h(ROW)
        .px(7.)
        .items_center()
        .child(name(words, false, t))
}

fn source(w: &Window, track: usize, t: &Theme) -> El {
    let help = "Choose an input to open it. Playback records it. Choose No input to close it.";
    inputs::button(w, track, TRACK, t)
        .help(help)
        .description(help)
}

pub(super) fn io(w: &Window, t: &Theme) -> Vec<El> {
    let project = w.studio.project();
    let count = project.tracks.len();
    let all = w.stage == Stage::Play && w.routing.io;
    let mut rows = Vec::new();
    let mut line = |key: &str, words: &str, control: fn(&Window, usize, &Theme) -> El| {
        rows.push(
            row()
                .key(key)
                .h(ROW)
                .fill(t.ground)
                .child(first(t).child(tag(words, SCENES, t)))
                .children((0..count).map(|track| control(w, track, t))),
        );
    };
    if all {
        line("midi-inputs", "MIDI From", midi);
    }
    if all || inputs::are_shown(w) {
        line("inputs-of-tracks", "Audio From", source);
    }
    if all {
        line("monitors", "Monitor", monitor);
    }
    if all
        || (w.stage == Stage::Edit && w.open.is_none())
        || project.tracks.iter().any(|track| track.into.is_some())
    {
        line("outputs", "Audio To", output);
    }
    rows
}

fn add_return(width: f32, t: &Theme) -> El {
    let mut add = small("new-return", "New return", shape::add(t.text), t)
        .w(width)
        .help("New return");
    if width > ROW {
        add = add.gap(5.).child(name("New return", true, t));
    }
    add.press_on_return()
        .on_press(|w: &mut Window, tx: &mut Tx| {
            // The first return moves the button out of the empty sends row.
            let visible = tx.focus_visible();
            w.act(Command::Edit(Edit::AddReturn));
            tx.focus("new-return", visible);
            tx.scroll_into_view("new-return");
        })
}

fn send(w: &Window, from: usize, to: usize, t: &Theme) -> El {
    let before = w
        .studio
        .project()
        .send(from, to)
        .is_some_and(|s| s.before_volume);
    let detail = if before {
        "Before volume and pan"
    } else {
        "After volume and pan"
    };
    fader(w, Some(from), Knob::Send(to), TRACK, t)
        .description(detail)
        .help(format!("{} · {detail}", w.labels.send(from, to)))
}

/// A row for each return. An empty cell would feed the track back into itself.
pub(super) fn sends(w: &Window, t: &Theme) -> Vec<El> {
    let project = w.studio.project();
    let mut rows = vec![];
    let play = w.stage == Stage::Play;
    if play && w.routing.sends == Some(false) {
        return rows;
    }
    for to in project.returns() {
        let add = (play && rows.is_empty()).then(|| add_return(ROW, t));
        let width = if add.is_some() { SCENES - ROW } else { SCENES };
        let heading = tag(&w.labels.tracks[to], width, t);
        let mut sends = row()
            .key(format!("sends-{}", w.track_id(to)))
            .h(ROW)
            .fill(t.ground)
            .child(first(t).child(heading).children(add));
        for (track, is_reached) in project.reached_from(to).into_iter().enumerate() {
            sends = sends.child(if is_reached {
                el().w(TRACK).h(ROW)
            } else {
                send(w, track, to, t)
            });
        }
        rows.push(sends);
    }
    if play && rows.is_empty() && w.routing.sends == Some(true) {
        rows.push(
            row()
                .key("sends-empty")
                .h(ROW)
                .child(first(t).child(add_return(SCENES, t)))
                .child(tag("Add a return to share an effect", 220., t)),
        );
    }
    rows
}

const WIDTH: f32 = 208.;
const LABEL: f32 = WIDTH - TRACK - 4.;
const IO: f32 = 34.;
const CHAIN: f32 = 60.;
pub(crate) const TOGGLE: f32 = IO + 2. + CHAIN;

pub(crate) fn shows(w: &Window, track: usize) -> bool {
    w.routing.strip
        && w.showing == Showing::Arrangement
        && w.stage == Stage::Play
        && w.chain == Some(track)
        && track < w.size().0
}

pub(crate) fn strip_button(w: &Window, track: usize, t: &Theme) -> El {
    let key = format!("io-{}", w.track_id(track));
    let label = format!("Inputs and sends of {}", w.labels.tracks[track]);
    let shown = shows(w, track);
    let io = tab(&key, &label, "I/O", shown, t)
        .size(IO, 20.)
        .help("Inputs, monitoring, output and sends")
        .expanded(shown)
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            if shown {
                w.routing.strip = false;
            } else {
                reveal(w, track, tx);
            }
        });
    let key = format!("chain-{}", w.track_id(track));
    let label = format!("Devices of {}", w.labels.tracks[track]);
    let showing = w.chain == Some(track);
    let chain = tab(&key, &label, "Devices", showing, t)
        .size(CHAIN, 20.)
        .expanded(showing);
    row()
        .key(format!("path-{}", w.track_id(track)))
        .w(TOGGLE)
        .gap(2.)
        .child(io)
        .child(super::strips::target(chain, w, track))
}

pub(crate) fn strip(w: &Window, track: usize, t: &Theme) -> (f32, Option<El>) {
    if !shows(w, track) {
        return (0., None);
    }
    let line = |label: &str, control: El| row().h(ROW).child(tag(label, LABEL, t)).child(control);
    let mut body = col()
        .w(WIDTH)
        .child(line("MIDI From", midi(w, track, t)))
        .child(line("Audio From", source(w, track, t)))
        .child(line("Monitor", monitor(w, track, t)))
        .child(line("Audio To", output(w, track, t)))
        .child(line("Sends", add_return(TRACK, t)));
    let project = w.studio.project();
    let would_loop = project.feeding(track);
    for to in project.returns() {
        if !would_loop[to] {
            body = body.child(line(&w.labels.tracks[to], send(w, track, to, t)));
        }
    }
    let strip = el()
        .key(format!("routing-{}", w.track_id(track)))
        .role("group")
        .label(format!("Signal path of {}", w.labels.tracks[track]))
        .h_full()
        .w(WIDTH)
        .shrink_by(0.)
        .fill(t.panel)
        .scroll(ScrollSpec::default())
        .child(body);
    (WIDTH, Some(strip))
}
