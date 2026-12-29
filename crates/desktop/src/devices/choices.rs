//! What can be chosen from a list, and the search in it.

mod kinds;

use project::{Address, Device, Edit, HUES, read_beat};
use rune::{
    Align, El, Key, KeyEvent, ScrollSpec, Side, TextEdit, Tx, col, el, row, text, text_input,
};
use serde_json::Value;
use studio::{Command, GivenUp, Listed, Setting};
use timing::Meter;

use super::long;
use crate::{
    Window,
    grid::swatch,
    shape, signature,
    theme::{self, Theme},
    transport::{button, list, word},
    window::{Menu, Showing},
};

/// How long an echo can be made here, in beats.
const ECHOES: [&str; 9] = ["1/4", "1/3", "1/2", "2/3", "3/4", "1", "3/2", "2", "4"];

/// The field to look for a device in.
const SEARCH: &str = "search";

/// How many devices are drawn at once. Whoever wants another one types.
pub(crate) const ROWS: usize = 200;

/// Something that can be chosen from a list.
struct Choice {
    pub(super) name: String,
    /// What tells it from others of the same name: who made it, first of all.
    pub(super) beside: Vec<String>,
    /// It is what is there now.
    pub(super) on: bool,
    pub(super) command: Command,
    /// Track choices keep the title on screen and use its spoken name for the reader.
    track: Option<usize>,
    /// The color that it is.
    hue: Option<u16>,
}

/// What can be chosen, and how many more there are.
#[derive(Default)]
struct Choices {
    pub(super) shown: Vec<Choice>,
    pub(super) more: usize,
}

impl From<Vec<Choice>> for Choices {
    fn from(shown: Vec<Choice>) -> Self {
        Self { shown, more: 0 }
    }
}

impl Choice {
    fn new(name: String, on: bool, command: Command) -> Self {
        Self {
            name,
            beside: vec![],
            on,
            command,
            track: None,
            hue: None,
        }
    }

    /// What it is called where nobody can see what is beside it.
    fn whole(&self, window: &Window) -> String {
        if let Some(track) = self.track {
            return window.labels.tracks[track].clone();
        }
        let beside = self.beside.iter().map(String::as_str);
        let parts: Vec<_> = [self.name.as_str()].into_iter().chain(beside).collect();
        parts.join(", ")
    }
}

/// What stands beside the name of a plugin: its maker, and its format only if the
/// same one is there in the other format too. If there are still several, they are
/// counted. `all` is sorted by name.
fn beside(all: &[Listed], index: usize) -> Vec<String> {
    let (before, rest) = all.split_at(index);
    let Some((one, after)) = rest.split_first() else {
        return vec![];
    };
    let (name, vendor) = (one.name.to_lowercase(), one.vendor.to_lowercase());
    let has_name = |other: &&Listed| other.name.to_lowercase() == name;
    let is_twin = |other: &&Listed| {
        other.is_instrument == one.is_instrument && other.vendor.to_lowercase() == vendor
    };
    let before = before.iter().rev().take_while(has_name).filter(is_twin);
    let after = after.iter().take_while(has_name).filter(is_twin);
    let mut twins = before.clone().chain(after);
    let has_both = twins.any(|twin| twin.format != one.format);
    let same = before.filter(|twin| twin.format == one.format).count();
    let format = has_both.then(|| one.format.name().to_owned());
    let number = (same > 0).then(|| (same + 1).to_string());
    let vendor = Some(one.vendor.clone()).filter(|vendor| !vendor.is_empty());
    vendor.into_iter().chain(format).chain(number).collect()
}

/// The group of a setting, unless that is what its name begins with already.
fn around(setting: &Setting) -> Option<String> {
    let last = setting.group.rsplit('/').next().unwrap_or_default();
    let is_said = setting
        .name
        .to_lowercase()
        .starts_with(&last.to_lowercase());
    (!is_said).then(|| setting.group.replace('/', " / "))
}

impl Window {
    /// Open a list of things to choose from.
    pub(crate) fn open_menu(&mut self, menu: Menu, tx: &mut Tx) {
        self.menu = Some(menu);
        self.search = TextEdit::default();
        if menu.is_searched() {
            tx.focus(SEARCH, false);
        }
    }

    /// Show the devices that can be added to the chain, as if this had been typed.
    pub fn show_choices(&mut self, words: &str) {
        self.menu = Some(Menu::Add);
        self.search = TextEdit::new(words);
    }

    /// The list of controls on the mixer strip, for a still.
    pub fn show_mix_choices(&mut self, track: usize) {
        self.show_devices(track);
        self.menu = Some(Menu::Mixer);
        self.search = TextEdit::default();
    }

    /// Whether letters go into the search.
    pub(crate) fn is_searching(&self) -> bool {
        self.menu.is_some_and(Menu::is_searched)
    }

    fn choose(&mut self, command: Command, tx: &mut Tx) {
        self.menu = None;
        let project = self.studio.project();
        let owner = match &command {
            Command::Automate { track, .. } => Some(*track),
            Command::Edit(Edit::Automate { at, .. }) => project.part_at(at.part).map(|p| p.0),
            _ => None,
        };
        if let Some(track) = owner.and_then(|index| project.strip(index)) {
            self.arranged.closed.remove(&track.id);
        }
        if let Command::Edit(Edit::Automate { at, .. }) = &command
            && project.controls.iter().any(|c| c.turns == *at)
        {
            return;
        }
        let addition = match &command {
            Command::Edit(Edit::Rack(project::RackEdit::Add { rack, .. })) => {
                let count = project
                    .device(*rack)
                    .and_then(|d| d.rack.as_deref())
                    .map(|r| r.layers.len());
                count.map(|n| (*rack, n))
            }
            _ => None,
        };
        if let Command::Pad(studio::Pad::Assign { part, axis, .. }) = &command {
            tx.focus(super::pad::key(*part, *axis), tx.focus_visible());
        }
        self.act(command);
        if let Some((id, count)) = addition {
            super::racks::added(self, id, count, tx);
        }
    }

    /// What can be turned, as far as it fits the search. What somebody has
    /// touched last in its window comes first.
    fn turnable(&self, device: usize, axis: Option<project::Axis>) -> Choices {
        let Some((track, devices)) = self.shown() else {
            return Choices::default();
        };
        let Some(on) = devices.get(device) else {
            return Choices::default();
        };
        let search = Search::of(&self.search.text);
        let settings = self.studio.settings(track, device);
        let touched = self.studio.touched(track, device);
        let is_touched = |setting: &Setting| Some(setting.id) == touched;
        let first = settings.iter().filter(|setting| is_touched(setting));
        let rest = settings.iter().filter(|setting| !is_touched(setting));
        let fits = |setting: &&Setting| {
            (axis.is_none() || (setting.steps != 1 && setting.most > setting.least))
                && search.fits(&[&setting.name, &setting.group])
        };
        let pair = on.axes();
        let mut all = first.chain(rest).filter(fits);
        let controls = &self.studio.project().controls;
        let choice = |setting: &Setting| {
            let knob = on.parameters().iter().find(|knob| knob.id == setting.id);
            let at = knob.map_or_else(
                || Address::new(on.id, setting.id),
                |knob| Address::new(on.id, knob.key),
            );
            let has_lane = controls.iter().any(|control| control.turns == at);
            if let Some(axis) = axis {
                let mut beside: Vec<_> = around(setting).into_iter().collect();
                if !has_lane && on.is_plugin() {
                    beside.push("Add lane".into());
                }
                let selected = pair[axis.index()].as_ref() == Some(&at.what);
                let cmd = studio::Pad::Assign {
                    part: on.id,
                    axis,
                    what: Some(at.what),
                };
                return Choice {
                    beside,
                    ..Choice::new(setting.name.clone(), selected, Command::Pad(cmd))
                };
            }
            let command = Command::Automate {
                track,
                device,
                setting: setting.id,
            };
            Choice {
                beside: around(setting).into_iter().collect(),
                ..Choice::new(setting.name.clone(), has_lane, command)
            }
        };
        let mut shown: Vec<_> = all.by_ref().take(ROWS).map(choice).collect();
        let more = all.count();
        if let Some(axis) = axis
            && search.fits(&["Unassigned"])
        {
            let cmd = studio::Pad::Assign {
                part: on.id,
                axis,
                what: None,
            };
            shown.push(Choice::new(
                "Unassigned".into(),
                pair[axis.index()].is_none(),
                Command::Pad(cmd),
            ));
        }
        Choices { shown, more }
    }

    fn faders(&self) -> Choices {
        use project::parameter::{MUTED, PAN, SEND, VOLUME};
        let Some((track, _)) = self.shown() else {
            return Choices::default();
        };
        let project = self.studio.project();
        let Some(strip) = project.strip(track) else {
            return Choices::default();
        };
        let search = Search::of(&self.search.text);
        let mut choices = vec![];
        let mut offer = |id, knob: project::Parameter, name: String, value| {
            if search.fits(&[&name]) {
                let on = self.labels.faders.lane(id, knob.key).is_some();
                let edit = Edit::Automate {
                    at: Address::new(id, knob.key),
                    name: name.clone(),
                    value,
                    line: !knob.is_switch(),
                };
                choices.push(Choice::new(name, on, Command::Edit(edit)));
            }
        };
        let mix = strip.mix;
        for (knob, value) in [
            (VOLUME, f64::from(mix.volume)),
            (PAN, f64::from(mix.pan)),
            (MUTED, f64::from(mix.muted)),
        ] {
            offer(strip.id, knob, knob.name.into(), value);
        }
        let mut totals = std::collections::HashMap::new();
        for send in &strip.sends {
            let counts = totals.entry(send.to).or_insert((0, 0));
            counts.0 += 1;
        }
        for send in &strip.sends {
            let Some(name) = self.labels.tracks.get(send.to as usize) else {
                continue;
            };
            let Some((total, n)) = totals.get_mut(&send.to) else {
                continue;
            };
            *n += 1;
            let which = if *total > 1 {
                format!(" {n}")
            } else {
                String::new()
            };
            let before = if send.before_volume {
                ", before volume"
            } else {
                ""
            };
            offer(
                send.id,
                SEND,
                format!("Send{which} to {name}{before}"),
                f64::from(send.volume),
            );
        }
        let more = choices.len().saturating_sub(ROWS);
        choices.truncate(ROWS);
        Choices {
            shown: choices,
            more,
        }
    }

    /// The usual time signatures.
    fn signatures(&self) -> Choices {
        let usual = signature::USUAL.into_iter();
        let usual = usual.filter_map(|(beats, unit)| Meter::new(beats, unit));
        let choice = |meter| {
            let (words, on) = (studio::signature(meter), self.has_meter(meter));
            Choice::new(words, on, self.signed(meter))
        };
        usual.map(choice).collect::<Vec<_>>().into()
    }

    /// The colors that a track can have.
    fn colors(&self, track: usize) -> Choices {
        let now = self.studio.project().hue(track);
        let choice = |hue| {
            let edit = Edit::Hue {
                track,
                hue: Some(hue),
            };
            Choice {
                hue: Some(hue),
                ..Choice::new(theme::name_of(hue).into(), hue == now, Command::Edit(edit))
            }
        };
        HUES.into_iter().map(choice).collect::<Vec<_>>().into()
    }

    fn choices(&self, menu: Menu) -> Choices {
        if let Menu::Output(track) = menu {
            return self.outputs(track);
        }
        if let Menu::Input(track) = menu {
            return self.listens(track);
        }
        if menu == Menu::Signature {
            return self.signatures();
        }
        if menu == Menu::Mixer {
            return self.faders();
        }
        if let Menu::Setting(at) = menu {
            return self.turnable(at, None);
        }
        if let Menu::Color(track) = menu {
            return self.colors(track);
        }
        let Some((track, devices)) = self.shown() else {
            return Choices::default();
        };
        let set = |at: usize, name: &str, value: Option<Value>| {
            let at = devices.get(at).map(|on| Address::new(on.id, name));
            let at = at.unwrap_or_default();
            Command::Edit(Edit::Set { at, value })
        };
        match menu {
            Menu::Project
            | Menu::Output(_)
            | Menu::Input(_)
            | Menu::Signature
            | Menu::Mixer
            | Menu::Automation(_)
            | Menu::Controls(_)
            | Menu::Connections(_)
            | Menu::Racks(_)
            | Menu::Setting(_)
            | Menu::Color(_) => Choices::default(),
            Menu::Axis(part, axis) => devices
                .iter()
                .position(|d| d.id == part)
                .map_or_default(|at| self.turnable(at, Some(axis))),
            Menu::Instrument | Menu::Voice(_) | Menu::Add => self.kinds(menu),
            Menu::Echo(at) => {
                let now = devices
                    .get(at)
                    .and_then(|device| device.settings.get("beats"));
                let choice = |beats: &&str| {
                    let shown = read_beat(beats).map_or_default(long);
                    let on = now.and_then(Value::as_str) == Some(beats);
                    Choice::new(shown, on, set(at, "beats", Some((*beats).into())))
                };
                ECHOES.iter().map(choice).collect::<Vec<_>>().into()
            }
            Menu::Listen(at) => {
                let now = devices.get(at).and_then(Device::listens_to);
                let nothing = Choice::new("Nothing".into(), now.is_none(), set(at, "by", None));
                let project = self.studio.project();
                let downstream = project.reached_from(track);
                let tracks = project.tracks.iter().enumerate();
                let others = tracks.filter(|&(index, _)| !downstream[index]);
                let others = others.map(|(index, other)| {
                    let on = now.is_some_and(|now| now as usize == index);
                    let by = set(at, "by", Some(index.into()));
                    Choice {
                        track: Some(index),
                        ..Choice::new(other.name.clone(), on, by)
                    }
                });
                let all = [nothing].into_iter().chain(others);
                all.collect::<Vec<_>>().into()
            }
        }
    }
}

impl Window {
    /// Nothing, or any of the inputs that there were when the list was opened.
    fn listens(&self, track: usize) -> Choices {
        let now = self.studio.listens_to(track);
        let to = |choice| Command::Listen { track, choice };
        let none = Choice::new("No input".into(), now.is_none(), to(None));
        let all =
            self.inputs.offered.iter().map(|input| {
                Choice::new(input.name(), now == Some(input), to(Some(input.clone())))
            });
        [none].into_iter().chain(all).collect::<Vec<_>>().into()
    }

    /// Everything that a track can go into without going round in a circle.
    fn outputs(&self, track: usize) -> Choices {
        let project = self.studio.project();
        let now = project.tracks.get(track).and_then(|track| track.into);
        let now = now.map(|now| now as usize);
        let into = |into| Command::Edit(Edit::Into { track, into });
        let mix = Choice::new("Mix".into(), now.is_none(), into(None));
        let tracks = project.tracks.iter().enumerate();
        let feeding = project.feeding(track);
        let others = tracks.filter(|&(other, _)| !feeding[other]);
        let others = others.map(|(other, called)| Choice {
            track: Some(other),
            ..Choice::new(called.name.clone(), now == Some(other), into(Some(other)))
        });
        let group = Command::Edit(Edit::Group(vec![track]));
        let group = Choice::new("New group".into(), false, group);
        let all = [mix].into_iter().chain(others).chain([group]);
        all.collect::<Vec<_>>().into()
    }
}

/// Hearing the input is independent of which channels are chosen.
fn monitor(window: &Window, track: usize, theme: &Theme) -> El {
    let on = window.studio.is_monitoring(track);
    let color = if on { theme.text } else { theme.quiet };
    let mut state = String::from(if on { "On" } else { "Off" });
    if on && let Some(delay) = window.monitor_delay(track) {
        state.push_str(" · ");
        state.push_str(&delay.detail());
    }
    button("monitor", "Monitor", theme)
        .role("menuitemcheckbox")
        .checked(on)
        .a11y_value(state.as_str())
        .w_full()
        .gap(6.0)
        .fill(if on { theme.on } else { theme.control })
        .child(shape::monitor(color))
        .child(text("Monitor").font(theme::label()).color(theme.text))
        .child(el().grow(1.0))
        .child(word(&state, theme).shrink().truncate())
        .on_press(move |window: &mut Window, tx: &mut Tx| {
            window.choose(Command::Monitor { track, on: !on }, tx);
        })
}

/// The list that is open under a button of a device.
pub(crate) fn menu(window: &Window, menu: Menu, height: f32, theme: &Theme) -> El {
    let (under, name) = match menu {
        Menu::Project => ("project".to_owned(), "Project"),
        Menu::Instrument => ("instrument".into(), "Instruments"),
        Menu::Add => ("add-device".into(), "New device"),
        Menu::Echo(at) => (format!("echo-{at}"), "Length of the echo"),
        Menu::Listen(at) => (format!("listen-{at}"), "Tracks to listen to"),
        Menu::Output(track) => (
            format!("output-{}", window.track_id(track)),
            "Where it goes",
        ),
        Menu::Input(track) => (
            format!("input-{}", window.track_id(track)),
            "What it listens to",
        ),
        Menu::Signature => (signature::FIELD.into(), "Time signatures"),
        Menu::Automation(_) => return crate::automation::view(window, height, theme),
        Menu::Racks(page) => return super::racks::panel(window, page, height, theme),
        Menu::Voice(_) => ("racks".into(), "Instrument for the new chain"),
        Menu::Connections(page) => return super::ports::panel(window, page, height, theme),
        Menu::Controls(id) => return super::controls::panel(window, id, theme),
        Menu::Mixer => ("automate-mix".into(), "What to automate in the mix"),
        Menu::Setting(at) => (format!("automate-{at}"), "What to automate"),
        Menu::Axis(id, axis) => (
            super::pad::key(id, axis),
            if axis == project::Axis::X {
                "Horizontal control"
            } else {
                "Vertical control"
            },
        ),
        Menu::Color(track) => (format!("hue-{}", window.track_id(track)), "Colors"),
    };
    // Devices are at the bottom of the window, and the transport is at the top.
    let is_above = matches!(menu, Menu::Input(_)) && window.showing == Showing::Arrangement;
    let side = if is_above || matches!(menu, Menu::Signature | Menu::Color(_)) {
        Side::Bottom
    } else {
        Side::Top
    };
    let mut whole = list("choices", &under, (side, Align::Start), theme)
        .max_h(if matches!(menu, Menu::Add | Menu::Instrument) {
            328.
        } else {
            300.0
        })
        .modal(true, |window: &mut Window| window.menu = None);
    let Choices { shown, more } = window.choices(menu);
    // It stays in sight while the rest is scrolled.
    let search = menu
        .is_searched()
        .then(|| search(&window.search, shown.first(), theme));
    let mut rows = col()
        .key("rows")
        .role("menu")
        .label(name)
        .w_full()
        .gap(2.0)
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .focus_group();
    if let Menu::Input(track) = menu
        && window.studio.listens_to(track).is_some()
    {
        whole = whole.min_w(256.0);
        rows = rows.child(monitor(window, track, theme));
    }
    for (index, choice) in shown.into_iter().enumerate() {
        let Choice { on, .. } = choice;
        let is_alone = choice.beside.is_empty();
        let beside = (!is_alone).then(|| word(&choice.beside.join(" "), theme));
        let item = button(&format!("choice-{index}"), &choice.whole(window), theme)
            .role("menuitemradio")
            .checked(on)
            .w_full()
            .justify_start()
            .gap(12.0)
            .fill(if on { theme.on } else { theme.control })
            .children(choice.hue.map(|hue| swatch(hue, theme)))
            .child(
                text(choice.name.as_str())
                    .font(theme::label())
                    .color(theme.text),
            )
            .child(el().grow(1.0))
            .children(beside)
            .on_press(move |window: &mut Window, tx: &mut Tx| {
                window.choose(choice.command.clone(), tx);
            });
        rows = rows.child(item);
    }
    if more > 0 {
        let more = word(&format!("{more} more"), theme);
        rows = rows.child(line().child(more));
    }
    if matches!(menu, Menu::Add | Menu::Instrument | Menu::Voice(_)) {
        rows = rows.children(given_up(window, theme));
    }
    let browser =
        matches!(menu, Menu::Add | Menu::Instrument).then(|| crate::library::browse(theme));
    whole.children(search).child(rows).children(browser)
}

/// A line of a list with nothing to choose.
pub(super) fn line() -> El {
    let line = row().w_full().h(24.0).px(8.0);
    line.gap(12.0).items_center()
}

/// The words that somebody looks for, in small letters.
pub(crate) struct Search(Vec<String>);

impl Search {
    pub(crate) fn of(typed: &str) -> Self {
        let words = typed.split_whitespace();
        Self(words.map(str::to_lowercase).collect())
    }

    /// Whether every word is somewhere in these.
    pub(crate) fn fits(&self, parts: &[&str]) -> bool {
        // This is asked for thousands of plugins each time the list is drawn.
        self.0.is_empty() || {
            let whole = parts.join(" ").to_lowercase();
            self.0.iter().all(|word| whole.contains(word.as_str()))
        }
    }
}

/// The field to look for a device in. `Return` takes the first that fits.
fn search(edit: &TextEdit, first: Option<&Choice>, theme: &Theme) -> El {
    let first = first.map(|choice| choice.command.clone());
    text_input(edit, theme::label())
        .key(SEARCH)
        .label("Search")
        .single_line()
        .w_full()
        .h(24.0)
        .shrink_by(0.0)
        .px(7.0)
        .py(3.5)
        .fill(theme.ground)
        .border(1.0, theme.line)
        .color(theme.text)
        .on_edit(|window: &mut Window| &mut window.search)
        .on_submit(move |window: &mut Window, tx| {
            if let Some(first) = first.clone() {
                window.choose(first, tx);
            }
        })
        .on_input_key(|window: &mut Window, key: &KeyEvent, _| {
            let is_done = key.key == Key::Escape;
            if is_done {
                window.menu = None;
            }
            is_done
        })
}

/// The plugins that did not work and why, and another try for them. New ones turn
/// up that way too.
fn given_up(window: &Window, theme: &Theme) -> Vec<El> {
    let search = Search::of(&window.search.text);
    let given_up = window.studio.given_up().into_iter();
    let given_up = given_up.filter(|file| search.fits(&[&file.name]));
    let given_up = given_up.map(|GivenUp { name, why }| {
        line()
            .role("group")
            .label(format!("{name}, {why}"))
            .child(word(&name, theme))
            .child(el().grow(1.0))
            .child(word(&why, theme))
    });
    if !window.studio.hosts_plugins() {
        return given_up.collect();
    }
    let scanning = window.studio.finding_plugins();
    let action = if scanning {
        "Finding plugins…"
    } else {
        "Find plugins again"
    };
    let again = button("find-plugins", action, theme)
        .disabled(scanning)
        .w_full()
        .justify_start()
        .child(text(action).font(theme::label()).color(theme.text))
        .on_press(|window: &mut Window| window.act(Command::FindPlugins));
    given_up.chain([again]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_is_named_where_the_name_does_not_say_it() {
        let around = |group: &str, name: &str| {
            around(&Setting {
                group: group.into(),
                name: name.into(),
                ..Setting::default()
            })
        };
        assert_eq!(around("Filter 1", "Filter 1 Freq"), None);
        assert_eq!(around("Voice/filter", "Filter Freq"), None);
        assert_eq!(around("", "Mix"), None);
        assert_eq!(around("Filter 1", "Freq"), Some("Filter 1".into()));
        assert_eq!(around("Osc/A", "Level"), Some("Osc / A".into()));
    }
}
