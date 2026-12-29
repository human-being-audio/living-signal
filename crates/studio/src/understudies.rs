use std::{
    cell::RefCell,
    collections::HashMap,
    fmt,
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use headless::{EditorGesture, Feedback, Frame, Outside, Piece, Remote, Told};
use project::{Format, Memory};
use timing::Latency;

use crate::{
    Condition, Heard, Listed, Press, Rack, Wanted,
    rack::{GivenUp, NoRack, Setting},
};

/// Stand in for plugins, and let all sound through. For tests and pictures.
#[derive(Clone, Default)]
pub struct Understudies(Rc<RefCell<Inside>>);

#[derive(Default)]
struct Inside {
    listed: Arc<[Listed]>,
    next_scan: Option<Arc<[Listed]>>,
    hold_scans: bool,
    looking: bool,
    scans: usize,
    given_up: Vec<GivenUp>,
    on: HashMap<u64, (Wanted, Arc<Outside>)>,
    editors: HashMap<u64, Arc<Same>>,
    /// How they are doing, unless they run.
    conditions: HashMap<Identity, Condition>,
    panels: HashMap<Identity, headless::AudioPorts>,
    shown: Vec<String>,
    /// Where settings are that somebody has turned, and the last of them.
    turned: HashMap<(Identity, u32), f64>,
    touched: HashMap<Identity, u32>,
    missed: HashMap<Identity, u32>,
    news: Vec<Heard>,
}

/// Which plugin it is. An ID can be in both formats.
type Identity = (Format, String);

fn identity(wanted: &Wanted) -> Identity {
    (wanted.format, wanted.id.clone())
}

impl fmt::Debug for Understudies {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Understudies").finish_non_exhaustive()
    }
}

impl Understudies {
    /// Have some CLAPs by name, which are instruments if they say so. Everyone has
    /// the same maker.
    #[must_use]
    pub fn of(plugins: &[(&str, bool)], given_up: &[(&str, &str)]) -> Self {
        let listed = plugins.iter().map(|&(name, is_instrument)| Listed {
            format: Format::Clap,
            id: format!("test.{name}"),
            name: name.into(),
            vendor: "Tests".into(),
            is_instrument,
        });
        let given_up = given_up.iter().map(|&(name, why)| GivenUp {
            name: name.into(),
            why: why.into(),
        });
        Self::having(listed.collect(), given_up.collect())
    }

    /// Have these plugins.
    #[must_use]
    pub fn having(mut listed: Vec<Listed>, given_up: Vec<GivenUp>) -> Self {
        Listed::sort(&mut listed);
        Self(Rc::new(RefCell::new(Inside {
            listed: listed.into(),
            given_up,
            ..Inside::default()
        })))
    }

    /// Replace the rehearsal catalog on the next explicit scan.
    pub fn next_scan(&self, mut listed: Vec<Listed>) {
        Listed::sort(&mut listed);
        self.0.borrow_mut().next_scan = Some(listed.into());
    }

    /// Keep explicit scans in progress until [`Self::finish_scan`].
    pub fn hold_scans(&self) {
        self.0.borrow_mut().hold_scans = true;
    }

    /// Report that a scan is already running before any explicit rescan.
    pub fn start_scan(&self) {
        let mut inside = self.0.borrow_mut();
        inside.looking = true;
        inside.news.push(Heard::Listed);
    }

    /// Finish the current scan with these plugins and failed files.
    pub fn finish_scan(&self, mut listed: Vec<Listed>, given_up: Vec<GivenUp>) {
        Listed::sort(&mut listed);
        let mut inside = self.0.borrow_mut();
        inside.looking = false;
        inside.listed = listed.into();
        inside.given_up = given_up;
        inside.news.push(Heard::Listed);
    }

    /// How many explicit scans the host was asked to start.
    #[must_use]
    pub fn scans(&self) -> usize {
        self.0.borrow().scans
    }

    /// Give a test plugin a particular layout before starting it.
    pub fn offer_ports(&self, format: Format, name: &str, ports: &headless::AudioPorts) {
        let mut inside = self.0.borrow_mut();
        for which in inside.called(format, name) {
            inside.panels.insert(which, ports.clone());
        }
    }

    /// From now on those with this name are doing like this.
    pub fn set(&self, format: Format, name: &str, condition: &Condition) {
        let mut inside = self.0.borrow_mut();
        for which in inside.called(format, name) {
            let on = inside.on.iter();
            let on = on.filter(|(_, (wanted, _))| identity(wanted) == which);
            let news: Vec<_> = on.map(|(&number, _)| Heard::Changed(number)).collect();
            inside.news.extend(news);
            inside.conditions.insert(which, condition.clone());
        }
    }
}

/// What can be turned on every one of them.
fn settings() -> Arc<[Setting]> {
    let setting = |id, group: &str, name: &str, steps, [least, most, usual]: [f64; 3]| Setting {
        id,
        name: name.into(),
        group: group.into(),
        steps,
        least,
        most,
        usual,
    };
    [
        setting(1, "", "Mix", 0, [0.0, 1.0, 1.0]),
        setting(2, "", "Voices", 7, [1.0, 8.0, 1.0]),
        setting(10, "Filter", "Cutoff", 0, [20.0, 20_000.0, 1_000.0]),
        setting(11, "Filter", "Resonance", 0, [0.0, 1.0, 0.2]),
        setting(20, "Envelope", "Attack", 0, [0.0, 4.0, 0.01]),
        setting(21, "Envelope", "Release", 0, [0.0, 4.0, 0.5]),
    ]
    .into()
}

/// What they call their values.
fn words(setting: u32, value: f64) -> String {
    match setting {
        2 => format!("{value:.0}"),
        10 if value >= 1_000.0 => format!("{:.1} kHz", value / 1_000.0),
        10 => format!("{value:.0} Hz"),
        20 | 21 if value >= 1.0 => format!("{value:.2} s"),
        20 | 21 => format!("{:.0} ms", value * 1_000.0),
        _ => format!("{:.0}%", value * 100.0),
    }
}

impl Understudies {
    /// As if somebody had turned a setting in the window of those with this name.
    pub fn turn(&self, format: Format, name: &str, setting: u32, value: f64) {
        let mut inside = self.0.borrow_mut();
        for which in inside.called(format, name) {
            inside.touched.insert(which.clone(), setting);
            inside.turned.insert((which, setting), value);
        }
        let numbers: Vec<_> = inside.on.keys().copied().collect();
        inside.news.extend(numbers.into_iter().map(Heard::Said));
    }

    /// Report a gesture with the next piece of sound. Only the
    /// named instance can report it.
    pub fn editor(&self, number: u64, events: &[EditorGesture]) {
        if let Some(editor) = self.0.borrow().editors.get(&number) {
            editor
                .1
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend_from_slice(events);
        }
    }

    /// The titles of the windows that somebody wanted to see.
    #[must_use]
    pub fn shown(&self) -> Vec<String> {
        self.0.borrow().shown.clone()
    }

    /// As if those with this name had been late this often so far.
    pub fn miss(&self, format: Format, name: &str, times: u32) {
        let mut inside = self.0.borrow_mut();
        for which in inside.called(format, name) {
            inside.missed.insert(which, times);
        }
    }

    /// As if a key had been pressed in one of their windows.
    pub fn press(&self, text: &str) {
        self.press_with(Press {
            text: text.into(),
            command: false,
            shift: false,
        });
    }

    /// An unused key from the editor, including any modifiers it reported.
    pub fn press_with(&self, press: Press) {
        self.0.borrow_mut().news.push(Heard::Pressed(press));
    }
}

impl Inside {
    /// The plugins of a format with this name.
    fn called(&self, format: Format, name: &str) -> Vec<Identity> {
        let listed = self.listed.iter();
        let called = listed.filter(|one| one.format == format && one.name == name);
        called.map(|one| (format, one.id.clone())).collect()
    }

    fn ports(&self, wanted: &Wanted) -> headless::AudioPorts {
        let Some(ports) = self.panels.get(&identity(wanted)) else {
            return headless::AudioPorts::default();
        };
        let assign = |all: &[headless::AudioPort], needed: &[project::Port]| {
            all.iter()
                .cloned()
                .map(|mut bus| {
                    let seen = project::Port {
                        number: bus.number,
                        name: bus.name.clone(),
                        channels: bus.channels,
                        auxiliary: bus.auxiliary,
                    };
                    bus.connected = needed.iter().any(|p| p.matches(&seen, wanted.format));
                    bus.stays_on &= !bus.connected;
                    bus
                })
                .collect()
        };
        let input = assign(ports.inputs(), &wanted.patch.inputs);
        let output = assign(ports.outputs(), &wanted.patch.outputs);
        headless::AudioPorts::new(input, output).unwrap_or_default()
    }

    fn condition(&self, number: u64) -> Condition {
        let Some((wanted, _)) = self.on.get(&number) else {
            return Condition::Missing;
        };
        let condition = self.conditions.get(&identity(wanted));
        condition.cloned().unwrap_or(Condition::Running)
    }
}

impl Rack for Understudies {
    fn plugins(&self) -> Arc<[Listed]> {
        Arc::clone(&self.0.borrow().listed)
    }

    fn given_up(&self) -> Vec<GivenUp> {
        self.0.borrow().given_up.clone()
    }

    fn look_again(&mut self) {
        let mut inside = self.0.borrow_mut();
        inside.scans += 1;
        if inside.hold_scans {
            inside.looking = true;
            return;
        }
        inside.given_up.clear();
        if let Some(listed) = inside.next_scan.take() {
            inside.listed = listed;
        }
    }

    fn is_looking(&self) -> bool {
        self.0.borrow().looking
    }

    fn run(&mut self, wanted: Vec<Wanted>) {
        let mut inside = self.0.borrow_mut();
        let mut before = std::mem::take(&mut inside.on);
        for wanted in wanted {
            let outside = before
                .remove(&wanted.number)
                .filter(|(old, _)| {
                    identity(old) == identity(&wanted)
                        && old.patch.agrees(&wanted.patch, wanted.format)
                })
                .map(|(_, outside)| outside);
            let new = || {
                let fake = Arc::new(Same(
                    Mutex::default(),
                    Mutex::default(),
                    inside.ports(&wanted),
                ));
                inside.editors.insert(wanted.number, Arc::clone(&fake));
                Arc::new(Outside::new(fake, 1 << 14))
            };
            let outside = outside.unwrap_or_else(new);
            inside.on.insert(wanted.number, (wanted, outside));
        }
        for number in before.keys() {
            inside.editors.remove(number);
        }
    }

    fn find(&self, number: u64) -> Option<Arc<Outside>> {
        let inside = self.0.borrow();
        let is_running = inside.condition(number) == Condition::Running;
        let (_, outside) = inside.on.get(&number).filter(|_| is_running)?;
        Some(Arc::clone(outside))
    }

    fn condition(&self, number: u64) -> Condition {
        self.0.borrow().condition(number)
    }

    fn start_again(&mut self, number: u64) {
        let mut inside = self.0.borrow_mut();
        let which = inside.on.get(&number).map(|(wanted, _)| identity(wanted));
        if which.is_some_and(|which| inside.conditions.remove(&which).is_some()) {
            inside.news.push(Heard::Changed(number));
        }
    }

    fn settings(&self, number: u64) -> Arc<[Setting]> {
        if self.condition(number) == Condition::Running {
            settings()
        } else {
            Arc::default()
        }
    }

    fn words(&self, number: u64, setting: u32, value: f64) -> Option<String> {
        (self.condition(number) == Condition::Running).then(|| words(setting, value))
    }

    fn value(&self, number: u64, setting: u32, _: Duration) -> Option<f64> {
        let inside = self.0.borrow();
        let (wanted, _) = inside.on.get(&number)?;
        let turned = inside.turned.get(&(identity(wanted), setting)).copied();
        let known = settings();
        let mut known = known.iter().filter(|known| known.id == setting);
        turned.or_else(|| Some(known.next()?.usual))
    }

    /// A number is meant in what they call it, such as hertz or percent.
    fn understand(&self, _: u64, setting: u32, typed: &str, _: Duration) -> Option<f64> {
        let typed: f64 = typed.parse().ok()?;
        Some(match setting {
            2 | 10 => typed,
            20 | 21 => typed / 1_000.0,
            _ => typed / 100.0,
        })
    }

    fn touched(&self, number: u64) -> Option<u32> {
        let inside = self.0.borrow();
        let (wanted, _) = inside.on.get(&number)?;
        inside.touched.get(&identity(wanted)).copied()
    }

    fn has_editor(&self, number: u64) -> bool {
        self.condition(number) == Condition::Running
    }

    fn show(&mut self, _: u64, title: &str) {
        self.0.borrow_mut().shown.push(title.into());
    }

    fn is_showing(&self) -> bool {
        !self.0.borrow().shown.is_empty()
    }

    fn missed(&self, number: u64) -> u32 {
        let inside = self.0.borrow();
        let which = inside.on.get(&number).map(|(wanted, _)| identity(wanted));
        let missed = which.and_then(|which| inside.missed.get(&which));
        missed.copied().unwrap_or(0)
    }

    fn news(&mut self) -> Vec<Heard> {
        std::mem::take(&mut self.0.borrow_mut().news)
    }

    fn recall(&mut self, _: Duration) -> (Vec<(u64, Memory)>, Vec<u64>) {
        (vec![], vec![])
    }

    fn before_rewiring(&mut self, numbers: &[u64], _: Duration) -> (Vec<(u64, Memory)>, Vec<u64>) {
        let inside = self.0.borrow();
        let get = |&n| {
            let (wanted, _) = inside.on.get(&n)?;
            Some((n, wanted.memory.clone().unwrap_or_else(|| Memory::of(&[]))))
        };
        (numbers.iter().filter_map(get).collect(), vec![])
    }

    fn snapshot_of(
        &mut self,
        numbers: &[u64],
        longest: Duration,
    ) -> (Vec<(u64, Memory)>, Vec<u64>) {
        self.before_rewiring(numbers, longest)
    }

    fn offline(&self) -> Box<dyn Rack + Send> {
        let inside = self.0.borrow();
        let mut starting: Vec<_> = inside.on.keys().copied().collect();
        starting.retain(|&number| inside.condition(number) == Condition::Starting);
        Box::new(NoRack { starting })
    }
}

/// Says what it hears.
#[derive(Debug, Default)]
struct Same(
    Mutex<HashMap<u32, Vec<Frame>>>,
    Mutex<Vec<EditorGesture>>,
    headless::AudioPorts,
);

impl Remote for Same {
    fn ports(&self) -> &headless::AudioPorts {
        &self.2
    }

    fn ask_all(&self, piece: &Piece, pairs: &[&[Frame]], told: &[Told]) -> Option<u32> {
        self.ask(piece, pairs.first()?, told)
    }

    fn extra(&self, _ticket: u32, index: usize, out: &mut [Frame]) -> bool {
        out.fill([0.0; 2]);
        index < self.2.extra()[1]
    }

    fn gestures(&self, _: u32, reply: &mut Feedback) {
        let mut events = self.1.lock().unwrap_or_else(PoisonError::into_inner);
        for event in events.drain(..) {
            reply.push(event);
        }
    }

    fn latency(&self) -> Latency {
        Latency::ZERO
    }

    fn ask(&self, piece: &Piece, heard: &[Frame], _: &[Told]) -> Option<u32> {
        let ticket = u32::try_from(piece.steady).ok()?;
        let mut said = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        said.insert(ticket, heard.to_vec());
        Some(ticket)
    }

    fn answer(&self, ticket: u32, out: &mut [Frame], _: Duration) -> bool {
        let mut said = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let said = said.remove(&ticket).filter(|said| said.len() == out.len());
        said.is_some_and(|said| {
            out.copy_from_slice(&said);
            true
        })
    }
}
