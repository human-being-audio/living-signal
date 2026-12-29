use std::{sync::Arc, time::Duration};

use headless::Outside;
use project::{Device, Format, Memory};

/// Whatever runs the plugins of a song. It never keeps the studio waiting, apart
/// from what says so.
///
/// Each plugin that runs has a number, which belongs to one device for as long as
/// the program runs.
pub trait Rack {
    /// Whether there is a plugin host here, even with no results yet.
    fn hosts_plugins(&self) -> bool {
        true
    }

    /// The plugins that this computer has, sorted by [`Listed::sort`]. There can be
    /// thousands, and this is asked all the time.
    fn plugins(&self) -> Arc<[Listed]>;

    /// What looks like a plugin and could not be used.
    fn given_up(&self) -> Vec<GivenUp>;

    /// Look for new plugins, and give those that were given up another chance.
    fn look_again(&mut self);

    /// Whether it is still finding out what there is.
    fn is_looking(&self) -> bool;

    /// Have these running, and no others. One that runs already plays on,
    /// whatever it is said to remember here.
    fn run(&mut self, wanted: Vec<Wanted>);

    /// The way to the sound of one that is running.
    fn find(&self, number: u64) -> Option<Arc<Outside>>;

    fn condition(&self, number: u64) -> Condition;

    /// Try one again that has stopped.
    fn start_again(&mut self, number: u64);

    /// What can be turned on one that runs.
    fn settings(&self, _number: u64) -> Arc<[Setting]> {
        Arc::default()
    }

    /// What it calls a value of a setting, such as `2.3 kHz`. This never waits, so at
    /// first it is what the last value was called, or `None`. There is news once it
    /// has said more.
    fn words(&self, _number: u64, _setting: u32, _value: f64) -> Option<String> {
        None
    }

    /// Where a setting is now, if it says so within this time.
    fn value(&self, _number: u64, _setting: u32, _longest: Duration) -> Option<f64> {
        None
    }

    /// The value of a setting that somebody means who has typed this, if it says so
    /// within this time.
    fn understand(
        &self,
        _number: u64,
        _setting: u32,
        _typed: &str,
        _longest: Duration,
    ) -> Option<f64> {
        None
    }

    /// The setting that somebody has turned last in its window.
    fn touched(&self, _number: u64) -> Option<u32> {
        None
    }

    /// Whether one that runs has something to show.
    fn has_editor(&self, number: u64) -> bool;

    /// Show it in a window of this name, or bring that to the front.
    fn show(&mut self, number: u64, title: &str);

    /// Whether any of them is shown.
    fn is_showing(&self) -> bool;

    /// How often one didn't have its sound ready in time, since it was first
    /// started.
    fn missed(&self, number: u64) -> u32;

    /// What has happened since the last time.
    fn news(&mut self) -> Vec<Heard>;

    /// Ask all of them what they remember, and wait no longer than this. Returns
    /// what they said, and those that didn't say.
    fn recall(&mut self, longest: Duration) -> (Vec<(u64, Memory)>, Vec<u64>);

    /// Get the current state of the workers that need different
    /// audio ports. A silent answer leaves the old connections in place.
    fn before_rewiring(
        &mut self,
        numbers: &[u64],
        longest: Duration,
    ) -> (Vec<(u64, Memory)>, Vec<u64>) {
        let (mut memories, mut silent) = self.recall(longest);
        memories.retain(|(number, _)| numbers.contains(number));
        silent.retain(|number| numbers.contains(number));
        (memories, silent)
    }

    /// A snapshot for a separate render. Leave every pending notification of
    /// a change in the editor for the song.
    fn snapshot(&mut self, longest: Duration) -> (Vec<(u64, Memory)>, Vec<u64>) {
        self.recall(longest)
    }

    /// A snapshot of just one rack, leaving editor notifications
    /// pending. A host with separate workers only asks these workers.
    fn snapshot_of(
        &mut self,
        numbers: &[u64],
        longest: Duration,
    ) -> (Vec<(u64, Memory)>, Vec<u64>) {
        let (mut memories, mut silent) = self.snapshot(longest);
        memories.retain(|(number, _)| numbers.contains(number));
        silent.retain(|number| numbers.contains(number));
        (memories, silent)
    }

    /// Another one, for a render that nobody listens to.
    fn offline(&self) -> Box<dyn Rack + Send>;
}

/// Something about a plugin that a song can turn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setting {
    /// The plugin's own number for it, which it keeps for ever.
    pub id: u32,
    pub name: String,
    /// What it belongs to, such as `Filter/Envelope`. It can be empty.
    pub group: String,
    /// How many steps it goes in, or 0 if it is smooth.
    pub steps: u32,
    pub least: f64,
    pub most: f64,
    pub usual: f64,
}

impl Setting {
    /// How far along a value is, from 0 to 1.
    #[must_use]
    pub fn share(&self, value: f64) -> f64 {
        let reach = self.most - self.least;
        if reach > 0.0 {
            ((value - self.least) / reach).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The value that is so far along, on one of its steps if it has any.
    #[must_use]
    pub fn at(&self, share: f64) -> f64 {
        let share = share.clamp(0.0, 1.0);
        let share = if self.steps > 0 {
            let steps = f64::from(self.steps);
            let index = (share * steps).round();
            // For an integer scale a plugin can truncate what it gets.
            // Interpolating even one bit low would select its neighbour.
            if self.least.fract() == 0.0 && (self.most - self.least).to_bits() == steps.to_bits() {
                return self.least + index;
            }
            index / steps
        } else {
            share
        };
        // Each part is no more than its end, so this fits.
        self.least.mul_add(1.0 - share, self.most * share)
    }

    /// The end that a value is further away from.
    pub(crate) fn other_end(&self, value: Option<f64>) -> f64 {
        if value.is_some_and(|value| self.share(value) >= 0.5) {
            self.least
        } else {
            self.most
        }
    }
}

/// A plugin that this computer has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub format: Format,
    /// The same on every computer, and only once in a format.
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub is_instrument: bool,
}

impl Listed {
    /// A new one for a track.
    #[must_use]
    pub fn device(&self) -> Device {
        Device::plugin(self.format, &self.id, &self.name, self.is_instrument)
    }

    /// By name, whatever the case, and those of the same name by format.
    pub fn sort(listed: &mut [Self]) {
        listed.sort_by_cached_key(|one| (one.name.to_lowercase(), one.format, one.id.clone()));
    }
}

/// A file that should have been a plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GivenUp {
    /// The name of the file, with its ending. The same plugin can work in another
    /// format.
    pub name: String,
    pub why: String,
}

/// A plugin that a song needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    pub number: u64,
    pub format: Format,
    pub id: String,
    pub memory: Option<Memory>,
    pub patch: project::Patch,
    /// Frames in a second.
    pub rate: u32,
}

/// How a plugin is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Condition {
    Starting,
    Running,
    /// This computer doesn't have it.
    Missing,
    /// It crashed, hung or refused to start, and nobody has tried again.
    Stopped(String),
}

/// What happens to plugins by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// It is in another condition, or delays its sound by another length.
    Changed(u64),
    /// It stopped by itself, and why.
    Stopped(u64, String),
    /// It has been set up differently.
    Remembers(u64, Memory),
    /// There are more plugins to choose from, or fewer.
    Listed,
    /// It has said what some values are called, or somebody has turned something in
    /// its window.
    Said(u64),
    /// A key was pressed in the window of one that had no use for it.
    Pressed(Press),
}

/// A key that somebody has pressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Press {
    /// What is on it.
    pub text: String,
    pub command: bool,
    pub shift: bool,
}

/// Runs nothing.
#[derive(Clone, Debug, Default)]
pub(crate) struct NoRack {
    /// The numbers of those that are still being started, and always will be. Only somebody
    /// who pretends to have plugins has any.
    pub(crate) starting: Vec<u64>,
}

impl Rack for NoRack {
    fn hosts_plugins(&self) -> bool {
        false
    }

    fn plugins(&self) -> Arc<[Listed]> {
        Arc::default()
    }

    fn given_up(&self) -> Vec<GivenUp> {
        vec![]
    }

    fn look_again(&mut self) {}

    fn is_looking(&self) -> bool {
        false
    }

    fn run(&mut self, _: Vec<Wanted>) {}

    fn find(&self, _: u64) -> Option<Arc<Outside>> {
        None
    }

    fn condition(&self, number: u64) -> Condition {
        if self.starting.contains(&number) {
            Condition::Starting
        } else {
            Condition::Missing
        }
    }

    fn start_again(&mut self, _: u64) {}

    fn has_editor(&self, _: u64) -> bool {
        false
    }

    fn show(&mut self, _: u64, _: &str) {}

    fn is_showing(&self) -> bool {
        false
    }

    fn missed(&self, _: u64) -> u32 {
        0
    }

    fn news(&mut self) -> Vec<Heard> {
        vec![]
    }

    fn recall(&mut self, _: Duration) -> (Vec<(u64, Memory)>, Vec<u64>) {
        (vec![], vec![])
    }

    fn offline(&self) -> Box<dyn Rack + Send> {
        Box::new(Self::default())
    }
}

impl From<project::Parameter> for Setting {
    fn from(knob: project::Parameter) -> Self {
        Self {
            id: knob.id,
            name: knob.name.into(),
            steps: u32::from(knob.is_switch()),
            least: knob.least,
            most: knob.most,
            usual: knob.usual,
            ..Self::default()
        }
    }
}
