//! What a track plays through, from left to right.

mod choices;
mod controls;
mod gestures;
pub(crate) mod pad;
mod path;
pub(crate) mod ports;
pub(crate) mod racks;
pub(crate) use controls::Adjustment;

use project::{Chain, Device, Edit, read_beat};
use rune::{El, Tx, col, el, row, text};
use serde_json::Value;
use studio::{Command, Condition, latency, length};
use timing::{Latency, Meter, Quarters};

use crate::{
    Window,
    dragging::Destination,
    shape,
    theme::{self, Look, Theme},
    transport::{button, word},
    window::Menu,
};
use path::Place;

pub(crate) use choices::{ROWS, Search, menu};

const WIDTH: f32 = 164.0;

/// How high the line over the devices is, and what a device needs for its controls.
const TOP: f32 = 34.0;
// Three rows of 24, two gaps of 4 and room for 6 above and below.
const COMPACT: f32 = 92.0;
const CONTROLS: f32 = COMPACT + 98.;

#[derive(Clone, Copy)]
struct Size {
    width: f32,
    body: f32,
    scope: f32,
}

impl Size {
    fn of(d: &Device, whole: f32, tight: bool) -> Self {
        Self {
            width: pad::width(d, whole >= 480., tight),
            body: body(whole),
            scope: scope(whole),
        }
    }
}

const fn body(whole: f32) -> f32 {
    if whole >= 480. { CONTROLS } else { COMPACT }
}

/// How high the scope behind each device is, in a window that has room for it.
const SCOPE: f32 = 44.0;
const ROOMY: f32 = 560.0;

/// A window that is at least this wide has the spectrum even if some devices have to be
/// scrolled to then.
const WIDE: f32 = 1_400.0;

/// How wide the spectrum is, which is always beside the devices.
const SPECTRUM: f32 = 260.0;

impl Window {
    /// Show what a track plays through.
    pub fn show_devices(&mut self, track: usize) {
        self.open = None;
        self.chain = Some(track);
        self.layer = None;
    }

    /// The devices of a track by name, for a glance.
    pub(crate) fn chain_of(&self, track: usize) -> String {
        let names = self.studio.names().get(track);
        let names = names.into_iter().flatten().map(|(name, _)| name.as_str());
        names.collect::<Vec<_>>().join(", ")
    }

    /// The track that is shown, while there is one.
    fn shown(&self) -> Option<(usize, &[Device])> {
        let track = self.chain?;
        // The mix comes after the last track.
        let devices = &self.studio.project().strip(track)?.devices;
        Some((track, devices))
    }
}

/// How high the scopes are in a window of this height. Without room there are none.
const fn scope(height: f32) -> f32 {
    if height >= ROOMY { SCOPE } else { 0.0 }
}

/// How much of a window of this height it takes.
pub(crate) fn height(window: &Window, whole: f32) -> f32 {
    let own = TOP + body(whole) + scope(whole) + 10.0;
    window.shown().map_or(0.0, |_| own)
}

/// The chain of one track.
pub(crate) fn view(window: &Window, (width, whole): (f32, f32), theme: &Theme) -> Option<El> {
    let (track, devices) = window.shown()?;
    let tracks = &window.studio.project().tracks;
    let is_mix = track == tracks.len();
    let called = if is_mix { "Mix" } else { &tracks[track].name };
    let path = window.path(track);
    let (inset, strip) = crate::grid::routing::strip(window, track, theme);
    let width = (width - inset).max(0.);
    let (chain, across) = cards(window, (width, whole), track, devices, &path, theme);
    let spectrum = spectrum(window, (width, whole), track, across, theme);
    let add = racks::add_button(&path, theme);
    let name = path.names.last().map_or(called, String::as_str);
    let label = window
        .labels
        .tracks
        .get(track)
        .map_or("Mix", String::as_str);
    let context = if path.names.is_empty() {
        format!("{label} chain")
    } else {
        format!("{label} chain · {}", path.names.join(" · "))
    };
    let top = row()
        .w_full()
        .h(30.0)
        .px(8.0)
        .gap(8.0)
        .items_center()
        .child(
            text(name)
                .font(if theme.look == Look::Original {
                    theme::label()
                } else {
                    theme.title()
                })
                .color(theme.text)
                .truncate()
                .shrink(),
        )
        .children(racks::parent(&path, theme))
        .children(crate::library::clip(window, track, theme))
        .child(add)
        .child(racks::button_for(window, theme))
        .child(opens(
            "automate-mix",
            &format!("Automate mix on {called}"),
            "Automate mix",
            Menu::Mixer,
            theme,
        ))
        .children(ports::button_for(window, track, theme))
        .child(el().grow(1.0))
        .child(
            button("close-devices", "Close devices", theme)
                .child(shape::close(theme.text))
                .on_press(|window: &mut Window| window.chain = None),
        );
    let panel = col()
        .key("devices")
        .role("region")
        .label(context)
        .w_full()
        .h(height(window, whole))
        .fill(theme.ground)
        .child(
            el().w_full()
                .h(2.0)
                .fill(window.paint(Some(track), theme).signal),
        )
        .child(top)
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .children(strip)
                .child(chain)
                .children(spectrum),
        );
    Some(panel)
}

fn cards(
    window: &Window,
    (width, whole): (f32, f32),
    track: usize,
    devices: &[Device],
    path: &path::Path,
    theme: &Theme,
) -> (El, f32) {
    let mut chain = row().h_full().px(8.0).gap(3.0);
    let inputs = ports::Sidechains::new(window, track, body(whole) == CONTROLS);
    if path.can_play && path.instrument.is_none() {
        let pick = opens(
            "instrument",
            "Instrument",
            "Instrument",
            Menu::Instrument,
            theme,
        );
        chain = chain.child(crate::library::instrument(pick, window, track, theme));
    }
    let full: f32 = path
        .places
        .iter()
        .map(|p| Size::of(&devices[p.at], whole, false).width + 3.)
        .sum();
    let tight = full + 16. > width;
    let mut across = 0.;
    for &place in &path.places {
        let one = &devices[place.at];
        let size = Size::of(one, whole, tight);
        across += size.width + 3.;
        chain = chain
            .child(device(window, place, one, size, &inputs, theme))
            .children(crate::library::marker(window, track, place.at, theme));
    }
    if path.places.is_empty()
        && let Some(id) = path.layer
    {
        chain = chain.child(racks::empty(id, path.notes_only, theme));
    }
    if !path.notes_only {
        chain = chain.children(crate::library::end(window, track, theme));
    }
    let chain = chain_scroll(chain, track);
    (chain, across)
}

fn spectrum(
    window: &Window,
    (width, whole): (f32, f32),
    track: usize,
    across: f32,
    theme: &Theme,
) -> Option<El> {
    let takes = across + SPECTRUM + 40.0;
    let has_room = scope(whole) > 0.0 && (takes <= width || width >= WIDE);
    window.spectra.is_shown.set(has_room);
    has_room.then(|| {
        let color = window.paint(Some(track), theme).signal;
        let size = (SPECTRUM, CONTROLS + SCOPE);
        let spectrum = window.spectra.view(size, color, theme);
        el().px(8.0).shrink_by(0.0).child(spectrum)
    })
}

/// A length in quarter notes, which is what a tempo counts in any time signature.
fn long(beats: Quarters) -> String {
    length(beats, Meter::default())
}

/// A button that opens a list.
fn opens(key: &str, name: &str, words: &str, menu: Menu, theme: &Theme) -> El {
    button(key, name, theme)
        .justify_start()
        .child(text(words).font(theme.label()).color(theme.text).truncate())
        .on_press(move |window: &mut Window, tx: &mut Tx| window.open_menu(menu, tx))
}

fn device(
    window: &Window,
    place: Place,
    device: &Device,
    size: Size,
    inputs: &ports::Sidechains,
    theme: &Theme,
) -> El {
    let Place {
        track,
        at,
        instrument: is_instrument,
        ..
    } = place;
    let studio = &window.studio;
    let made = studio.names().get(track).and_then(|names| names.get(at));
    let missing = studio.missing().contains(&(track, at));
    let is_plugin = studio.condition(track, at).is_some();
    let (title, delay) = match made {
        Some((name, delay)) if !missing || is_plugin => (name.as_str(), *delay),
        _ => (device.kind.as_str(), Latency::ZERO),
    };
    let called = format!("{title} {}", at + 1);
    let name = device_name(device, at, &called, title, is_instrument, theme);
    let top = heading(place, name, &called, theme);
    let mut box_ = col()
        .key(format!("device-{at}"))
        .focusable(true)
        .on_secondary_press(move |w: &mut Window, point, tx| {
            gestures::device(w, track, at, point, tx);
        })
        .role("group")
        .label(called.as_str())
        .w_full()
        .h(size.body)
        .padding(6.0)
        .gap(4.0)
        .child(top);
    let pad = (size.body == CONTROLS && !missing)
        .then(|| pad::view(window, (track, at), device, &called, theme))
        .flatten();
    let (mut sound, loud) = behind(window, track, device, size, theme);
    let shown_delay = if size.body == CONTROLS && pad.is_none() {
        Latency::ZERO
    } else {
        delay
    };
    let status = doing(window, (track, at), &called, (missing, shown_delay), theme);
    let turn = on_device(window, (track, at), device, &called, theme);
    // Echo and Ducker need all three rows. Their level shares the
    // middle row, so it never covers Controls or Automate.
    let custom = setting(window, at, device, &called, theme);
    if size.body == CONTROLS {
        let source = source(window, inputs, device, &called, custom, theme);
        let info = with_level(status, loud).h(24.);
        let strip = if let Some(source) = source {
            if size.scope > 0. {
                sound = el()
                    .size(size.width, size.scope)
                    .child(sound)
                    .child(info.absolute(0., 0.).px(6.));
                source
            } else {
                row()
                    .w_full()
                    .h(24.)
                    .items_center()
                    .child(source.shrink())
                    .child(info.shrink())
            }
        } else {
            info
        };
        box_ = box_
            .child(pad.unwrap_or_else(|| empty(delay, window, theme)))
            .child(strip)
            .children(turn);
    } else if let Some(setting) = custom {
        box_ = box_
            .child(with_level(Some(setting.w(88.0)), loud))
            .children(turn)
            .children(status);
    } else {
        box_ = box_.children(turn).child(with_level(status, loud));
    }
    let unavailable = missing || studio.condition(track, at) == Some(Condition::Missing);
    let card = enclosure(box_, sound, size, unavailable, theme);
    let target = Destination::Device {
        track,
        index: at,
        after: false,
    };
    crate::dragging::target(card, window, target, theme)
}

fn source(
    window: &Window,
    inputs: &ports::Sidechains,
    device: &Device,
    called: &str,
    custom: Option<El>,
    theme: &Theme,
) -> Option<El> {
    if device.is_plugin() {
        inputs.pick(window, device.id, called, theme)
    } else {
        custom.map(|pick| {
            let what = if device.kind == "ducker" {
                "Sidechain"
            } else {
                "Length"
            };
            row()
                .h(24.)
                .items_center()
                .gap(4.)
                .w_full()
                .child(text(what).font(theme::small()).color(theme.quiet))
                .child(
                    pick.grow(1.)
                        .shrink()
                        .px(4.)
                        .child(shape::unfolded(theme.quiet)),
                )
        })
    }
}

fn heading(
    Place {
        track,
        at,
        instrument: is_instrument,
        earlier: back,
        later: next,
    }: Place,
    name: El,
    called: &str,
    theme: &Theme,
) -> El {
    let press = |what: &str, mark: El, enabled: bool, change: Chain| {
        button(&format!("{what}-{at}"), &format!("{what} {called}"), theme)
            .px(6.0)
            .fill(if theme.look == Look::Original {
                theme.control
            } else {
                theme.panel
            })
            .child(mark)
            .disabled(!enabled)
            .on_press(move |window: &mut Window| {
                let change = change.clone();
                window.act(Command::Edit(Edit::Chain { track, change }));
            })
    };
    let color = |enabled| if enabled { theme.text } else { theme.quiet };
    let (earlier, later) = (back.is_some(), next.is_some());
    let mut top = device_header(name, at, is_instrument, theme);
    if !is_instrument {
        top = crate::dragging::source(top, crate::dragging::Source::Device { track, index: at });
        let to = back.unwrap_or(at);
        top = top
            .child(press(
                "Move back",
                shape::earlier(color(earlier)),
                earlier,
                Chain::Move { from: at, to },
            ))
            .child(press(
                "Move on",
                shape::later(color(later)),
                later,
                Chain::Move {
                    from: at,
                    to: next.unwrap_or(at),
                },
            ))
            .child(press(
                "Delete",
                shape::close(theme.text),
                true,
                Chain::Remove(at),
            ));
    }
    top
}

fn empty(delay: Latency, w: &Window, t: &Theme) -> El {
    let face = col()
        .w_full()
        .h(94.)
        .radius(t.edge(4.))
        .fill(t.well)
        .justify_center()
        .items_center()
        .gap(4.);
    if delay == Latency::ZERO {
        return face;
    }
    face.child(
        text(format!("{} frames", delay.get()))
            .font(theme::small())
            .color(t.quiet),
    )
    .child(
        text(latency(delay, w.studio.sample_rate()))
            .font(t.heading())
            .color(t.text),
    )
}

fn enclosure(controls: El, sound: El, size: Size, missing: bool, t: &Theme) -> El {
    let height = size.body + size.scope;
    col()
        .w(size.width)
        .h(height)
        .fill(t.panel)
        .clip_rounded(t.edge(3.0))
        .child(controls)
        .child(sound)
        .children(
            (missing && t.look != Look::Original)
                .then(|| shape::broken((size.width, height), 1., t.quiet)),
        )
}

fn device_name(
    device: &Device,
    at: usize,
    called: &str,
    title: &str,
    is_instrument: bool,
    theme: &Theme,
) -> El {
    if device.is_rack() {
        racks::chains(device.id, at, called, title, theme)
    } else if is_instrument {
        opens(
            "instrument",
            &format!("Change {called}"),
            title,
            Menu::Instrument,
            theme,
        )
        .shrink()
    } else {
        text(title)
            .font(theme.device_title())
            .color(theme.text)
            .truncate()
            .shrink()
    }
}

fn device_header(name: El, at: usize, instrument: bool, t: &Theme) -> El {
    let header = row().w_full().h(24.).gap(2.).items_center();
    let number = || {
        text(format!("{:02}", at + 1))
            .font(t.index())
            .color(t.quiet)
            .a11y_hidden()
    };
    match t.look {
        _ if t.indexed || t.look == Look::Relay => header
            .child(number().w(15.))
            .child(name)
            .child(el().grow(1.)),
        Look::Orbit if instrument => header
            .child(name)
            .child(shape::unfolded(t.quiet))
            .child(el().grow(1.)),
        _ => header.child(name).child(el().grow(1.)),
    }
}

fn with_level(info: Option<El>, level: Option<El>) -> El {
    row()
        .w_full()
        .items_center()
        .gap(2.0)
        .children(info)
        .child(el().grow(1.0))
        .children(level)
}

/// The sound that comes out of the device and how loud it is there.
fn behind(
    window: &Window,
    track: usize,
    device: &Device,
    size: Size,
    theme: &Theme,
) -> (El, Option<El>) {
    let (sound, words) = window.scopes.behind(
        device.id.get(),
        (size.width, size.scope),
        (window.beats(), window.paint(Some(track), theme)),
        theme,
    );
    let loud = words.map(|words| {
        text("")
            .live_text_reflow(&words)
            .font(theme::small())
            .color(theme.quiet)
    });
    (sound, loud)
}

/// What can be turned and what has a window of its own.
fn on_device(
    window: &Window,
    (track, at): (usize, usize),
    device: &Device,
    called: &str,
    theme: &Theme,
) -> Option<El> {
    let studio = &window.studio;
    let turns = !studio.settings(track, at).is_empty();
    let automate = turns.then(|| {
        opens(
            &format!("automate-{at}"),
            &format!("Automate {called}"),
            "Automate",
            Menu::Setting(at),
            theme,
        )
    });
    let open = studio.has_editor(track, at).then(|| {
        button(&format!("open-{at}"), &format!("Open {called}"), theme)
            .child(text("Open").font(theme::label()).color(theme.text))
            .on_press(move |window: &mut Window| {
                window.act(Command::ShowPlugin { track, device: at });
            })
    });
    let knobs = (!device.parameters().is_empty()).then(|| {
        opens(
            &format!("knobs-{}", device.id.get()),
            &format!("Controls on {called}"),
            "Controls",
            Menu::Controls(device.id),
            theme,
        )
    });
    let has_any = open.is_some() || automate.is_some() || knobs.is_some();
    has_any.then(|| {
        row()
            .gap(4.0)
            .children(open)
            .children(knobs)
            .children(automate)
    })
}

/// How a device is doing, if there is anything to say: whether it runs, or else by
/// how much it delays.
fn doing(
    window: &Window,
    (track, device): (usize, usize),
    called: &str,
    (missing, delay): (bool, Latency),
    theme: &Theme,
) -> Option<El> {
    match window.studio.condition(track, device) {
        Some(Condition::Starting) => Some(word("Starting", theme)),
        Some(Condition::Stopped(why)) => {
            let name = format!("Start {called} again");
            let words = text("Start again").font(theme::label()).color(theme.text);
            let again = button(&format!("start-{device}"), &name, theme)
                .description(why)
                .child(words)
                .on_press(move |window: &mut Window| {
                    window.act(Command::StartAgain { track, device });
                });
            Some(again)
        }
        Some(Condition::Running | Condition::Missing) | None if missing => {
            Some(word("Missing", theme))
        }
        Some(Condition::Running | Condition::Missing) | None => (delay > Latency::ZERO)
            .then(|| word(&latency(delay, window.studio.sample_rate()), theme)),
    }
}

/// What can be set on a device, if anything can.
fn setting(window: &Window, at: usize, device: &Device, called: &str, theme: &Theme) -> Option<El> {
    match device.kind.as_str() {
        "echo" => {
            let beats = device.settings.get("beats").and_then(Value::as_str);
            let words = beats.and_then(read_beat).map_or_default(long);
            let name = format!("{called} length");
            Some(
                opens(&format!("echo-{at}"), &name, &words, Menu::Echo(at), theme)
                    .a11y_value(words.as_str()),
            )
        }
        "ducker" => {
            let place = device
                .listens_to()
                .map(|by| by as usize)
                .filter(|&i| i < window.studio.project().tracks.len());
            let short = place.and_then(|i| window.numbered_source(i));
            let said = place
                .and_then(|by| window.labels.tracks.get(by))
                .map_or("Nothing", String::as_str);
            // Whose sound it is can be seen from the color, as everywhere.
            let color = window.paint(place, theme).signal;
            let color = el().size(8.0, 8.0).radius(2.0).fill(color);
            let name = format!("{called} listens to");
            Some(
                opens(
                    &format!("listen-{at}"),
                    &name,
                    short.as_deref().unwrap_or(said),
                    Menu::Listen(at),
                    theme,
                )
                .gap(6.0)
                .children(place.is_some().then_some(color))
                .help(said)
                .a11y_value(said),
            )
        }
        _ => None,
    }
}

fn chain_scroll(chain: El, track: usize) -> El {
    el().key("chain")
        .on_secondary_press(move |w: &mut Window, point, tx| gestures::chain(w, track, point, tx))
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .scroll_x()
        .child(chain)
}
