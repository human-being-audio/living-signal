//! The strips below the Launcher: what stops each track, how loud it is, where it goes and
//! what it is played through.

use model::Source;
use project::Does;
use rune::{El, el, row, text};

use super::{Cell, ROW, SCENES, TRACK, first, name, short, small, with_note};
use crate::{
    Window, inputs,
    meters::strip,
    mixer::{Knob, fader, over, switch},
    shape,
    theme::{self, Theme},
    window::{Menu, Stage},
};

/// What can be done to each track.
pub(super) fn stops(window: &Window, theme: &Theme) -> El {
    let button = |key: String, name: String, width: f32, does, mark| {
        let cell = Cell {
            key,
            name,
            width: width / 2.0,
            does,
        };
        let face = cell.view(window, theme).child(mark);
        let face = if theme.indexed && window.stage != Stage::Map {
            face.justify_center()
        } else {
            face
        };
        with_note(face, window, does, ("", theme.text))
    };
    let all = first(theme)
        .child(button(
            "stop-all".into(),
            "Stop all".into(),
            SCENES,
            Does::StopAll,
            shape::stop(theme.text),
        ))
        .child(button(
            "back-all".into(),
            "All back to Arrangement".into(),
            SCENES,
            Does::BackToArrangement(None),
            shape::back(theme.text),
        ));
    let mut stops = row().h(ROW).fill(theme.ground).child(all);
    let now = window.studio.now();
    for (index, name) in window.labels.tracks.iter().enumerate() {
        let on = now.and_then(|now| now.tracks.get(index));
        let away = on.is_some_and(|on| on.source != Source::Arrangement);
        let track = short(index);
        // A repeated track number belongs to the strip, outside both
        // transport targets. Mapping needs the full width for pad names.
        let width = if theme.indexed && window.stage != Stage::Map {
            let signal = window.paint(Some(index), theme).signal;
            // A plain label passes pointer presses to the clip scrolled
            // behind it. Absorb both launch and open without a new control.
            let number = row()
                .on_press(|_: &mut Window| {})
                .on_secondary_press(|_: &mut Window, _, _| {})
                .role("group")
                .focusable(false)
                .a11y_hidden()
                .size(30., ROW)
                .pl(8.)
                .items_center()
                .fill(theme.panel)
                .child(el().absolute(7., 0.).size(16., 2.).fill(signal))
                .children(super::identity::header(index, false, theme));
            stops = stops.child(number);
            TRACK - 30.
        } else {
            TRACK
        };
        let stop = button(
            format!("stop-{}", window.track_id(index)),
            format!("Stop {name}"),
            width,
            Does::StopTrack(track),
            shape::stop(theme.quiet),
        );
        let back = button(
            format!("back-{}", window.track_id(index)),
            format!("{name} back to Arrangement"),
            width,
            Does::BackToArrangement(Some(track)),
            shape::back(if away { theme.text } else { theme.quiet }),
        );
        stops = stops.child(stop).child(back);
    }
    stops
}

pub(super) fn volumes(window: &Window, height: f32, theme: &Theme) -> El {
    let whole = strip(window, None, (SCENES, height), theme).sticky_left(0.0);
    let mut volumes = row().h(height).fill(theme.ground).child(whole);
    for track in 0..window.size().0 {
        volumes = volumes.child(strip(window, Some(track), (TRACK, height), theme));
    }
    volumes
}

pub(super) fn pans(window: &Window, theme: &Theme) -> El {
    const SWITCH: f32 = 28.0;
    let whole = first(theme)
        .child(fader(window, None, Knob::Pan, SCENES / 2.0, theme))
        .child(switch(window, None, false, SWITCH, theme))
        .child(over(window, SCENES / 2.0 - SWITCH, theme));
    let mut pans = row().h(ROW).fill(theme.ground).child(whole);
    for track in 0..window.size().0 {
        let which = Some(track);
        pans = pans
            .child(fader(window, which, Knob::Pan, TRACK - 2.0 * SWITCH, theme))
            .child(switch(window, which, false, SWITCH, theme))
            .child(switch(window, which, true, SWITCH, theme));
    }
    pans
}

/// A row for each return, with how much each track gives it.
pub(super) fn sends(window: &Window, theme: &Theme) -> Vec<El> {
    let project = window.studio.project();
    let mut rows = vec![];
    for to in project.returns() {
        let called = row().px(8.0).h(ROW).items_center();
        let called = called.child(name(&project.tracks[to].name, false, theme));
        let mut sends = row()
            .key(format!("sends-{}", window.track_id(to)))
            .h(ROW)
            .fill(theme.ground)
            .child(first(theme).child(called));
        for (track, is_reached) in project.reached_from(to).into_iter().enumerate() {
            sends = sends.child(if is_reached {
                // It would hear itself.
                el().w(TRACK).h(ROW)
            } else {
                fader(window, Some(track), Knob::Send(to), TRACK, theme)
            });
        }
        rows.push(sends);
    }
    rows
}

/// Where each track goes, if any goes somewhere else than into the mix. While
/// editing it is always there, unless notes need the room.
pub(super) fn outputs(window: &Window, theme: &Theme) -> Option<El> {
    let project = window.studio.project();
    let is_plain = project.tracks.iter().all(|track| track.into.is_none());
    let is_editing = window.stage == Stage::Edit && window.open.is_none();
    if is_plain && !is_editing {
        return None;
    }
    let mut outputs = row()
        .key("outputs")
        .h(ROW)
        .fill(theme.ground)
        .child(first(theme));
    for (index, track) in project.tracks.iter().enumerate() {
        let into = track.into.map(|into| into as usize);
        let shown = into
            .and_then(|to| project.tracks.get(to))
            .map_or("Mix", |to| to.name.as_str());
        let said = into
            .and_then(|to| window.labels.tracks.get(to))
            .map_or("Mix", String::as_str);
        let inside = name(shown, false, theme);
        let output = small(
            &format!("output-{}", window.track_id(index)),
            &format!("{} goes into", window.labels.tracks[index]),
            shape::later(theme.quiet),
            theme,
        );
        let output = output
            .gap(6.0)
            .child(inside)
            .w(TRACK)
            .a11y_value(said)
            .expanded(window.menu == Some(Menu::Output(index)))
            .on_press(move |window: &mut Window| window.menu = Some(Menu::Output(index)));
        outputs = outputs.child(output);
    }
    Some(outputs)
}

/// What each track listens to, if any does. While editing it is always there as well.
pub(super) fn inputs(window: &Window, theme: &Theme) -> Option<El> {
    let tracks = 0..window.studio.project().tracks.len();
    inputs::are_shown(window).then(|| {
        row()
            .key("inputs-of-tracks")
            .h(ROW)
            .fill(theme.ground)
            .child(first(theme))
            .children(tracks.map(|track| inputs::button(window, track, TRACK, theme)))
    })
}

/// What each track plays through, and the whole mix. Pressing it shows more.
pub(super) fn chains(window: &Window, theme: &Theme) -> El {
    let project = window.studio.project();
    let whole = chain(window, project.tracks.len(), "Mix", SCENES, theme);
    let mut chains = row()
        .h(ROW)
        .fill(theme.ground)
        .child(first(theme).child(whole));
    for (index, label) in window.labels.tracks.iter().enumerate() {
        chains = chains.child(chain(window, index, label, TRACK, theme));
    }
    chains
}

fn chain(window: &Window, index: usize, whose: &str, width: f32, theme: &Theme) -> El {
    {
        let called = window.chain_of(index);
        let on = window.chain == Some(index);
        let words = if called.is_empty() && theme.look != theme::Look::Original {
            "Devices"
        } else {
            &called
        };
        let inside = name(words, on && theme.look != theme::Look::Original, theme);
        let key = format!("chain-{}", window.track_id(index));
        small(&key, &format!("Devices of {whose}"), inside, theme)
            .on_secondary_press(move |w: &mut Window, point, tx| {
                let mut p =
                    crate::context::Popup::new("Devices", format!("chain-{}", w.track_id(index)));
                super::gestures::devices(&mut p, index);
                p.open(w, point, tx);
            })
            .w(width)
            .a11y_value(called.as_str())
            .checked(on)
            .fill(if on { theme.on } else { theme.control })
            .children((theme.look != theme::Look::Original).then(|| {
                if on {
                    shape::unfolded(theme.text)
                } else {
                    shape::folded(theme.quiet)
                }
            }))
            .on_press(move |window: &mut Window| {
                if window.chain == Some(index) {
                    window.chain = None;
                } else {
                    window.show_devices(index);
                }
            })
    }
}

/// How many there are on the track with the most, or on the mix.
pub(super) fn most_controls(window: &Window) -> usize {
    let tracks = 0..=window.size().0;
    let counts = tracks.map(|track| window.extra_controls(track).count());
    counts.max().unwrap_or(0)
}

/// One line of the controls that the tracks have.
pub(super) fn controls(window: &Window, line: usize, theme: &Theme) -> El {
    let studio = &window.studio;
    let tracks = &studio.project().tracks;
    let whole = window.extra_controls(tracks.len()).nth(line);
    let whole = whole.map(|on| fader(window, None, Knob::Control(on), SCENES, theme));
    let whole = first(theme).children(whole);
    let mut controls = row().h(ROW).fill(theme.ground).child(whole);
    for index in 0..tracks.len() {
        let Some(control) = window.extra_controls(index).nth(line) else {
            controls = controls.child(el().w(TRACK).h(ROW));
            continue;
        };
        if !studio.is_switch(control) {
            let knob = Knob::Control(control);
            controls = controls.child(fader(window, Some(index), knob, TRACK, theme));
            continue;
        }
        let called = &studio.project().controls[control].name;
        let on = studio.control_value(control);
        let on = on.is_some_and(|value| value >= 0.5);
        let does = Does::Turn(short(control));
        let cell = Cell {
            key: format!("control-{}", window.control_id(control)),
            name: window.control_name(control),
            width: TRACK,
            does,
        };
        let mark = if on {
            shape::on(theme.text)
        } else {
            shape::off(theme.quiet)
        };
        let held = studio.is_held(control);
        let cell = crate::automation::held(cell.view(window, theme), held)
            .role("switch")
            .checked(on)
            .children(held.then(|| text("H").font(theme::tiny()).color(theme.text)))
            .child(mark)
            .child(name(called, on, theme));
        controls = controls.child(with_note(cell, window, does, ("", theme.text)));
    }
    controls
}
