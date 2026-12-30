//! The plugins of the song: what can be asked about them, and what they have to say.

use std::{sync::Arc, time::Duration};

use headless::{ControlTarget as Target, control_target as target};
use project::{Address, Control, Device, Edit, LaneEdit, Memory, Project, Step, Within};
use timing::Quarters;

use super::{Studio, edits::scenes, for_stage};
use crate::{
    format::plain,
    problems::About,
    rack::{Condition, GivenUp, Heard, Listed, Press, Setting, Wanted},
    show::{Ask, Edited},
};

/// One resolved address. A fader has the same controls as our
/// devices but has no plugin to ask.
#[derive(Clone, Copy)]
struct Resolved<'a> {
    lane: &'a Control,
    device: Option<&'a Device>,
    target: Target,
}

impl<'a> Resolved<'a> {
    fn at(project: &'a Project, lane: &'a Control, place: Option<(usize, Within)>) -> Self {
        let what = &lane.turns.what;
        let device = place.and_then(|(track, part)| match part {
            Within::Device(slot) => project.strip(track)?.devices.get(slot),
            _ => None,
        });
        let fader = place.and_then(|(_, part)| part.fader(what).or_else(|| part.amount(what)));
        let target = fader.map_or_else(|| target(device, what), Target::Device);
        Self {
            lane,
            device,
            target,
        }
    }
}

/// How long a new control waits for its plugin to say where it is.
const READ: Duration = Duration::from_secs(1);

/// How long saving waits for plugins to say what they remember.
pub(super) const RECALL: Duration = Duration::from_millis(500);

impl Studio {
    /// The plugins that this computer has.
    #[must_use]
    pub fn plugins(&self) -> Arc<[Listed]> {
        self.rack.plugins()
    }

    /// A rehearsal without a host cannot scan installed plugins.
    #[must_use]
    pub fn hosts_plugins(&self) -> bool {
        self.rack.hosts_plugins()
    }

    /// True until the current scan ends, even if some results are ready.
    #[must_use]
    pub fn finding_plugins(&self) -> bool {
        self.rack.is_looking()
    }

    /// What looks like a plugin and could not be used.
    #[must_use]
    pub fn given_up(&self) -> Vec<GivenUp> {
        self.rack.given_up()
    }

    /// Whether anything can happen to plugins by itself.
    #[must_use]
    pub fn has_plugins(&self) -> bool {
        self.rack.is_looking() || !self.project().plugins().is_empty()
    }

    /// How a plugin is doing, if that is what a device is.
    #[must_use]
    pub fn condition(&self, track: usize, device: usize) -> Option<Condition> {
        let number = self.plugged(track, device)?;
        Some(self.rack.condition(number))
    }

    /// A refused edit, including one whose plugin could not save its settings.
    #[must_use]
    pub fn connection_problem(&self) -> Option<&str> {
        self.problems.of(About::Editing, "connections")
    }

    /// Whether a chain can offer any audio connections, including
    /// ones that can still be removed while a plugin is missing.
    #[must_use]
    pub fn has_audio_ports(&self, track: usize) -> bool {
        let song = self.project();
        let Some(owner) = song.strip(track) else {
            return false;
        };
        if owner.inputs.routes().next().is_some() {
            return true;
        }
        let mix = track == song.tracks.len();
        owner.devices.iter().enumerate().any(|(at, device)| {
            if !device.is_plugin() {
                return false;
            }
            if device.inputs.routes().next().is_some() {
                return true;
            }
            if let Some(worker) = self.plugged(track, at).and_then(|n| self.rack.find(n)) {
                let ports = worker.ports();
                if !ports.inputs().is_empty() || !mix && !ports.outputs().is_empty() {
                    return true;
                }
            }
            !mix && song
                .tracks
                .iter()
                .any(|t| t.inputs.routes().any(|wire| wire.part == device.id))
        })
    }

    /// The panel of the current worker, including unused ports.
    #[must_use]
    pub fn audio_ports(&self, track: usize, device: usize) -> Option<headless::AudioPorts> {
        let number = self.plugged(track, device)?;
        Some(self.rack.find(number)?.ports().clone())
    }

    /// What a song can turn on this device.
    #[must_use]
    pub fn settings(&self, track: usize, device: usize) -> Arc<[Setting]> {
        if let Some(number) = self.plugged(track, device) {
            return self.rack.settings(number);
        }
        let Some(on) = self
            .project()
            .strip(track)
            .and_then(|strip| strip.devices.get(device))
        else {
            return Arc::default();
        };
        on.parameters().iter().copied().map(Setting::from).collect()
    }

    /// The setting that somebody has turned last in a plugin's window.
    #[must_use]
    pub fn touched(&self, track: usize, device: usize) -> Option<u32> {
        self.rack.touched(self.plugged(track, device)?)
    }

    /// What a control turns, and how far. As long as nobody knows, that is as far as
    /// its lane goes.
    #[must_use]
    pub fn knob(&self, control: usize) -> Setting {
        let control = self.control(control);
        control.map_or_default(|on| self.knob_of(on))
    }

    fn control(&self, control: usize) -> Option<Resolved<'_>> {
        let project = self.project();
        let lane = project.controls.get(control)?;
        Some(Resolved::at(
            project,
            lane,
            project.part_at(lane.turns.part),
        ))
    }

    fn target_of(&self, control: usize) -> Option<Target> {
        Some(self.control(control)?.target)
    }

    /// Whether a lane has only two positions on one of our devices.
    #[must_use]
    pub fn is_switch(&self, control: usize) -> bool {
        matches!(self.target_of(control), Some(Target::Device(s)) if s.is_switch())
    }

    /// A lane with an address that cannot turn this device.
    #[must_use]
    pub fn is_inactive(&self, control: usize) -> bool {
        self.target_of(control) == Some(Target::Inactive)
    }

    fn knob_of(&self, on: Resolved<'_>) -> Setting {
        let Resolved {
            lane: control,
            device,
            target,
        } = on;
        match target {
            // Record the physical position. A switch decides which
            // side it is on after the lane has been read.
            Target::Device(knob) => {
                return Setting {
                    steps: 0,
                    ..knob.into()
                };
            }
            Target::Plugin(id) => {
                if let Some(number) = device.and_then(Device::plugged)
                    && let Some(known) = self
                        .rack
                        .settings(number)
                        .iter()
                        .find(|setting| setting.id == id)
                {
                    return known.clone();
                }
            }
            Target::Inactive => {}
        }
        let values = || control.steps.iter().map(|step| step.value);
        Setting {
            id: control.setting().unwrap_or_default(),
            name: control.name.clone(),
            least: values().fold(0.0, f64::min),
            most: values().fold(1.0, f64::max),
            ..Setting::default()
        }
    }

    /// Where a control is, or would start. `None` if only its plugin knows.
    #[must_use]
    pub fn control_value(&self, control: usize) -> Option<f64> {
        let now = self.now.as_ref();
        let now = now.and_then(|now| *now.controls.get(control)?);
        let still = || {
            let control = self.project().controls.get(control)?;
            self.project().control_at(control, self.position())
        };
        now.or_else(still)
    }

    /// What a value of a control is called.
    #[must_use]
    pub fn control_words(&self, control: usize, value: f64) -> String {
        let Some(Resolved { target, device, .. }) = self.control(control) else {
            return String::new();
        };
        let id = match target {
            Target::Inactive => return format!("{} inactive", plain(value)),
            Target::Device(knob) => return crate::parameter_text(knob, value),
            Target::Plugin(id) => id,
        };
        let number = device.and_then(Device::plugged);
        let words = number.and_then(|number| self.rack.words(number, id, value));
        let words = words.filter(|words| !words.is_empty());
        words.unwrap_or_else(|| plain(value))
    }

    /// The value of a control that somebody means who has typed this. Only its plugin
    /// knows what that says, and it can be in another unit.
    #[must_use]
    pub fn understand(&self, control: usize, typed: &str) -> Option<f64> {
        let Resolved { target, device, .. } = self.control(control)?;
        let value = match target {
            Target::Inactive => typed.parse().ok(),
            Target::Device(knob) => return crate::parse_parameter(knob, typed),
            Target::Plugin(id) => {
                let number = device?.plugged()?;
                self.rack.understand(number, id, typed, READ)
            }
        };
        let knob = self.knob(control);
        value.map(|value: f64| knob.at(knob.share(value)))
    }

    /// Whether a plugin that runs has something to show.
    #[must_use]
    pub fn has_editor(&self, track: usize, device: usize) -> bool {
        let number = self.plugged(track, device);
        number.is_some_and(|number| self.rack.has_editor(number))
    }

    /// Whether the window of any plugin is open.
    #[must_use]
    pub fn is_showing(&self) -> bool {
        self.rack.is_showing()
    }

    /// The plugin that has left the most gaps in the sound since the song began to
    /// play, because it was not ready in time, and how many.
    #[must_use]
    pub fn gaps(&self) -> Option<(&str, u32)> {
        let (name, gaps) = self.gaps.as_ref()?;
        Some((name, *gaps))
    }

    fn count_gaps(&mut self) {
        let project = self.history.now();
        let gaps = project.plugins().into_iter().map(|plugin| {
            let before = self.missed_before.get(&plugin.number).copied();
            let missed = self.rack.missed(plugin.number);
            (
                plugin.name.to_owned(),
                missed.saturating_sub(before.unwrap_or(0)),
            )
        });
        let most = gaps.max_by_key(|&(_, gaps)| gaps);
        let gaps = most.filter(|&(_, gaps)| gaps > 0);
        if gaps != self.gaps {
            self.gaps = gaps;
            self.news += 1;
        }
    }

    /// The keys that were pressed in plugins which had no use for them.
    pub fn take_presses(&mut self) -> Vec<Press> {
        std::mem::take(&mut self.presses)
    }

    /// The number of the plugin in a place.
    pub(super) fn plugged(&self, track: usize, device: usize) -> Option<u64> {
        self.project().plugged(track, device)
    }

    /// What a plugin is called.
    fn called(&self, number: u64) -> Option<String> {
        let mut plugins = self.project().plugins().into_iter();
        let plugin = plugins.find(|plugin| plugin.number == number)?;
        Some(plugin.name.to_owned())
    }

    pub(super) fn automate(&mut self, track: usize, device: usize, setting: u32) {
        let settings = self.settings(track, device);
        let Some(known) = settings.iter().find(|known| known.id == setting) else {
            return;
        };
        let strip = self.project().strip(track);
        let Some(on) = strip.and_then(|strip| strip.devices.get(device)) else {
            return;
        };
        if let Some(knob) = on.parameters().iter().find(|knob| knob.id == setting) {
            self.apply(&Edit::Automate {
                at: Address::new(on.id, knob.key),
                name: knob.name.into(),
                value: knob.base(&on.settings),
                line: !knob.is_switch(),
            });
            return;
        }
        let at = Address::new(on.id, setting);
        if let Some(edit) = self.plugin_lane(on.plugged(), at, known) {
            self.apply(&edit);
        }
    }

    /// Creating a lane from either Automate or X/Y starts at precisely
    /// the value the plugin reports, even when its default is different.
    pub(super) fn plugin_lane(
        &mut self,
        number: Option<u64>,
        at: Address,
        known: &Setting,
    ) -> Option<Edit> {
        let now = number.and_then(|n| self.rack.value(n, known.id, READ));
        let Some(value) = now.filter(|now| now.is_finite()) else {
            let why = format!("The plugin didn't say where {} is", known.name);
            self.problems.say(About::Editing, why);
            return None;
        };
        Some(Edit::Automate {
            at,
            name: known.name.clone(),
            value,
            line: known.steps == 0,
        })
    }

    /// Change the step of a lane that is in force where the song would start, because
    /// it isn't playing.
    pub(super) fn turn_at_rest(&mut self, on: usize, value: f64) {
        if let Some(edit) = self.turned_at_rest(on, value) {
            self.apply(&edit);
        }
    }

    pub(super) fn turned_at_rest(&self, on: usize, value: f64) -> Option<Edit> {
        let control = self.project().controls.get(on)?;
        let step = control.step_at(self.start);
        let edit = match step {
            Some(i)
                if control.steps[i].line
                    && control.steps[i].at < self.start
                    && i + 1 < control.steps.len() =>
            {
                LaneEdit::Jump {
                    at: self.start,
                    value,
                }
            }
            Some(step) => LaneEdit::Change {
                step,
                at: control.steps[step].at,
                value,
            },
            None => LaneEdit::Add(Step::new(Quarters::ZERO, value)),
        };
        let is_new = self
            .project()
            .control_at(control, self.start)
            .is_none_or(|at| at.to_bits() != value.to_bits());
        let edit = Edit::Lane {
            control: control.id,
            edit,
        };
        (is_new && value.is_finite()).then_some(edit)
    }

    pub(super) fn show_plugin(&mut self, track: usize, device: usize) {
        let mut plugins = self.project().plugins().into_iter();
        let plugin = plugins.find(|plugin| (plugin.track, plugin.device) == (track, device));
        if let Some(plugin) = plugin {
            let Some(strip) = self.project().strip(track) else {
                return;
            };
            let mut path = vec![strip.name.clone()];
            for (at, slot) in strip.ancestry(strip.devices[device].layer) {
                if let Some(rack) = &strip.devices[at].rack {
                    let name = &rack.layers[slot].name;
                    path.push(format!("Rack {} · {} {name}", at + 1, slot + 1));
                }
            }
            let name = if path.len() == 1 {
                plugin.name.to_owned()
            } else {
                format!("{} {}", plugin.name, device + 1)
            };
            path.push(name);
            self.rack.show(plugin.number, &path.join(", "));
        }
    }

    /// What each control of a version of the song turns.
    pub(super) fn knobs_of(&self, project: &Project) -> Vec<Setting> {
        let places = project.parts_at();
        let controls = project.controls.iter();
        let knobs = controls.map(|control| {
            let at = places.get(&control.turns.part).copied();
            self.knob_of(Resolved::at(project, control, at))
        });
        knobs.collect()
    }

    /// The plugins of the song, with what they remember.
    pub(super) fn wanted(&self, rate: u32) -> Vec<Wanted> {
        let song = self.project();
        let mut patches = song.patches();
        let plugins = song.plugins().into_iter();
        let wanted = plugins.map(|plugin| Wanted {
            patch: song
                .strip(plugin.track)
                .and_then(|t| patches.remove(&t.devices[plugin.device].id))
                .unwrap_or_default(),
            number: plugin.number,
            format: plugin.format,
            id: plugin.id.to_owned(),
            memory: self.memories.get(&plugin.number).cloned(),
            rate,
        });
        wanted.collect()
    }

    /// A different set of active ports needs a fresh instance.
    /// Bring along settings from the editor, even on Undo or Redo.
    /// Changing a source, a tap or the number of listeners on one
    /// output can use the running instance.
    pub(super) fn keep_settings(&mut self, next: &Project) -> Result<(), String> {
        let song = self.project();
        let previous = song.patches();
        let following = next.patches();
        if previous == following {
            return Ok(());
        }
        let none = project::Patch::default();
        let mut changed = vec![];
        for plugin in song.plugins() {
            let Some(strip) = song.strip(plugin.track) else {
                continue;
            };
            let part = strip.devices[plugin.device].id;
            let old = previous.get(&part).unwrap_or(&none);
            let new = following.get(&part).unwrap_or(&none);
            if !old.agrees(new, plugin.format)
                && next.device(part).and_then(Device::plugged) == Some(plugin.number)
                && self.rack.condition(plugin.number) == Condition::Running
            {
                changed.push(plugin.number);
            }
        }
        if changed.is_empty() {
            return Ok(());
        }
        let (memories, silent) = self.rack.before_rewiring(&changed, RECALL);
        let absent = changed
            .iter()
            .find(|n| silent.contains(n) || !memories.iter().any(|(saved, _)| saved == *n));
        for (number, memory) in memories {
            self.remember(number, memory);
        }
        if let Some(name) = absent.and_then(|&n| self.called(n)) {
            return Err(format!(
                "{name} did not return its settings. The connections are unchanged."
            ));
        }
        Ok(())
    }

    pub(super) fn say_connections(&mut self, lost: Vec<headless::Unheard>) {
        let mut lost = lost.into_iter().filter(|item| {
            !item.device.is_some_and(|(track, device)| {
                self.condition(track, device) == Some(Condition::Starting)
            })
        });
        let words = lost.next().map(|first| {
            let first = first.name;
            match lost.count() {
                0 => format!("Missing {first}"),
                1 => format!("Missing {first} and one more connection"),
                n => format!("Missing {first} and {n} more connections"),
            }
        });
        if let Some(words) = words {
            self.problems.say_of(About::Plugin, "audio ports", words);
        } else {
            self.problems.forget_of(About::Plugin, "audio ports");
        }
    }

    /// Hear what has happened to the plugins.
    pub(super) fn listen(&mut self) {
        let mut has_changed = false;
        for heard in self.rack.news() {
            match heard {
                Heard::Listed | Heard::Said(_) => {}
                Heard::Pressed(press) => {
                    // A returned key is input. Only what it does can change the song.
                    self.presses.push(press);
                    continue;
                }
                Heard::Changed(_) => has_changed = true,
                Heard::Stopped(number, why) => {
                    has_changed = true;
                    if let Some(name) = self.called(number) {
                        let again = match self.rack.condition(number) {
                            Condition::Stopped(_) | Condition::Missing => "",
                            Condition::Starting | Condition::Running => " and is starting again",
                        };
                        let words = format!("{name} stopped{again}: {why}");
                        let which = number.to_string();
                        self.problems.say_of(About::Plugin, &which, words);
                    }
                }
                Heard::Remembers(number, memory) => self.remember(number, memory),
            }
            self.news += 1;
        }
        if has_changed {
            self.refit();
        }
        if self.is_playing() {
            self.count_gaps();
        }
    }

    /// A plugin has been set up differently. One that was deleted can still come
    /// back.
    fn remember(&mut self, number: u64, memory: Memory) {
        if self.memories.get(&number) != Some(&memory) {
            self.is_turned |= self.called(number).is_some();
            self.instrument_changed(number);
            self.memories.insert(number, memory);
        }
    }

    /// Ask the plugins what they remember. Returns the names of those that didn't
    /// answer.
    pub(super) fn recall(&mut self) -> Vec<String> {
        let (memories, silent) = self.rack.recall(RECALL);
        for (number, memory) in memories {
            self.remember(number, memory);
        }
        silent
            .into_iter()
            .filter_map(|number| self.called(number))
            .collect()
    }

    /// A print can see a new value before its notification reaches
    /// the song. Keep that answer entirely within the print.
    pub(super) fn for_render(&mut self, rate: u32) -> (Vec<Wanted>, Vec<u64>) {
        // Include edits already handed to the song, even between
        // window frames. Only the fresh answers below belong to the print.
        self.listen();
        let (memories, silent) = self.rack.snapshot(RECALL);
        let mut fresh: std::collections::HashMap<_, _> = memories.into_iter().collect();
        let mut wanted = self.wanted(rate);
        for plugin in &mut wanted {
            if let Some(memory) = fresh.remove(&plugin.number) {
                plugin.memory = Some(memory);
            }
        }
        (wanted, silent)
    }

    /// Play the same song on devices that have changed by themselves.
    pub(super) fn refit(&mut self) {
        self.describe();
        if let Err(why) = self.replace_devices() {
            self.problems.say(About::Editing, why);
        }
    }

    pub(super) fn replace_devices(&mut self) -> Result<(), String> {
        let is_ready = self.on.as_ref().is_some_and(|line| line.is_ready);
        if self.on.is_some() && !is_ready && !self.is_playing() {
            return self.try_ready();
        }
        let (now, rate) = (self.project(), self.venue.sample_rate());
        let Some(line) = &self.on else {
            self.ready_launches();
            return Ok(());
        };
        let built = for_stage(
            now,
            rate,
            self.slowest,
            (&*self.rack, &self.library.finder(now)),
            &self.inputs.monitors,
            &|r| self.library.sample(r),
        )?;
        let song = now.song(rate).map_err(|error| error.to_string())?;
        let scenes = scenes(now);
        let pads = now.pads();
        let start = (!self.is_playing()).then_some(self.start);
        let pages = self.library.launches(now, &song, &scenes, &pads, start);
        let _over = line.asks.send(Ask::Edit(Box::new(Edited {
            song,
            base: self.take_base.clone(),
            scenes,
            pads,
            pages,
            moved: (0..now.scenes.len()).map(Some).collect(),
            rig: Some(Box::new(built.rig)),
            bases: headless::Bases::of(now),
            looping: now.looping(),
            knobs: self.knobs_of(now),
            start: self.start,
        })));
        Ok(())
    }
}
