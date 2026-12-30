use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    thread,
    time::{Duration, Instant},
};

use headless::Outside;
use plugins::{Plugin, Report, Trouble, Wanted as Start};
use project::Memory;
use studio::{Condition, Heard, Press, Setting, Wanted};

use crate::{
    library::{Library, Place},
    ports::{Notice, Source},
    spoken::{self, Spoken},
};

#[cfg(test)]
mod tests;

/// How long one may take to start. Some read a lot of samples.
const STARTS: Duration = Duration::from_secs(60);

/// How long it may take to say what it remembers, when nobody waits for that.
const RECALLS: Duration = Duration::from_secs(10);

/// How long it may take to open its window.
const SHOWS: Duration = Duration::from_secs(20);

/// How long it may take to read something out. Nothing depends on that.
const READS: Duration = Duration::from_millis(500);

/// How often it is looked after.
const TICK: Duration = Duration::from_millis(50);

/// The same while its window is open, because keys pressed there can be meant for
/// the song.
const GLANCE: Duration = Duration::from_millis(5);

/// How long it must leave its settings alone before they are asked for, and how
/// long they may go on changing.
const RESTS: Duration = Duration::from_secs(1);
const AT_LAST: Duration = Duration::from_secs(10);

/// How long it may leave sound waiting before it is given up.
const STUCK: Duration = Duration::from_secs(3);

/// A plugin that stops is started again once in this long. If it can't even
/// stand that, somebody has to decide.
const OFTEN: Duration = Duration::from_secs(60);

/// How much of its sound is remembered, for engines that catch up.
const REMEMBERS: u32 = 5;

/// A thread that starts a plugin, and minds it for as long as somebody wants it.
#[derive(Debug)]
pub(crate) struct Minder {
    pub(crate) wanted: Wanted,
    pub(crate) source: Source,
    tell: Sender<Ask>,
    state: Arc<Mutex<State>>,
}

#[derive(Debug)]
struct State {
    condition: Condition,
    outside: Option<Arc<Outside>>,
    window: Pane,
    /// What can be turned on it, and the last that somebody turned in its window.
    settings: Arc<[Setting]>,
    touched: Option<u32>,
    /// What it calls the values that were asked for.
    spoken: Spoken,
    /// How often it was too late, over every time it was started.
    missed: u32,
    is_wanted: bool,
    /// There is nobody left to bring it back.
    is_over: bool,
}

impl State {
    fn unused(&self) -> bool {
        // Only this state owns the output once the last engine lets go.
        !self.is_wanted
            && self
                .outside
                .as_ref()
                .is_none_or(|o| Arc::strong_count(o) == 1)
    }
}

/// The window that a plugin draws itself in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pane {
    None,
    Closed,
    Open,
}

impl Pane {
    /// Consult the current window. It may have opened or closed since
    /// the last wait, including earlier in this same batch of reports.
    fn returned(self, key: plugins::Press) -> Option<Press> {
        if self != Self::Open || key.text.len() > 4 || key.text.chars().count() != 1 {
            return None;
        }
        Some(Press {
            text: key.text,
            command: key.command,
            shift: key.shift,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum For {
    Song,
    Render,
}

/// What a minder can be asked.
enum Ask {
    Recall(For, Sender<(u64, Memory)>),
    /// Say what a value of a setting is called.
    Words(u32, f64),
    /// Say where a setting is, or which value somebody means who has typed this.
    Value(u32, Option<String>, Sender<f64>),
    /// Show it in a window of this name.
    Show(String),
    StartAgain,
}

impl Minder {
    pub(crate) fn new(
        wanted: Wanted,
        library: Library,
        is_offline: bool,
        news: Sender<Notice>,
    ) -> Self {
        let (minder, mut mind) = Self::pair(wanted, library, is_offline, news);
        thread::spawn(move || {
            mind.mind();
            lock(&mind.state).is_over = true;
        });
        minder
    }

    fn pair(
        wanted: Wanted,
        library: Library,
        is_offline: bool,
        news: Sender<Notice>,
    ) -> (Self, Mind) {
        let (tell, asked) = channel();
        let state = Arc::new(Mutex::new(State {
            condition: Condition::Starting,
            outside: None,
            window: Pane::None,
            settings: Arc::default(),
            touched: None,
            spoken: Spoken::default(),
            missed: 0,
            is_wanted: true,
            is_over: false,
        }));
        let source = Source::default();
        let mind = Mind {
            source: source.clone(),
            memory: wanted.memory.clone(),
            wanted: wanted.clone(),
            library,
            is_offline,
            news,
            asked,
            state: Arc::clone(&state),
        };
        let minder = Self {
            wanted,
            source,
            tell,
            state,
        };
        (minder, mind)
    }

    pub(crate) fn condition(&self) -> Condition {
        lock(&self.state).condition.clone()
    }

    pub(crate) fn outside(&self) -> Option<Arc<Outside>> {
        lock(&self.state).outside.clone()
    }

    /// Ask what it remembers. `false` if it isn't running, so that there is
    /// nothing new to say.
    pub(crate) fn recall(&self, for_what: For, to: Sender<(u64, Memory)>) -> bool {
        let is_running = self.condition() == Condition::Running;
        is_running && self.tell.send(Ask::Recall(for_what, to)).is_ok()
    }

    pub(crate) fn settings(&self) -> Arc<[Setting]> {
        Arc::clone(&lock(&self.state).settings)
    }

    pub(crate) fn touched(&self) -> Option<u32> {
        lock(&self.state).touched
    }

    /// What a value is called, as far as that is known. If it isn't, it is asked for.
    pub(crate) fn words(&self, setting: u32, value: f64) -> Option<String> {
        let mut state = lock(&self.state);
        // Looking it up marks it as asked for, so only do that if we can ask.
        if state.condition != Condition::Running {
            return None;
        }
        let (words, asks) = state.spoken.look_up(setting, value);
        drop(state);
        if asks {
            let _over = self.tell.send(Ask::Words(setting, value));
        }
        words
    }

    pub(crate) fn value(&self, setting: u32, longest: Duration) -> Option<f64> {
        self.ask_for(|tell| Ask::Value(setting, None, tell), longest)
    }

    pub(crate) fn understand(&self, setting: u32, typed: &str, longest: Duration) -> Option<f64> {
        self.ask_for(
            |tell| Ask::Value(setting, Some(typed.to_owned()), tell),
            longest,
        )
    }

    fn ask_for(&self, ask: impl FnOnce(Sender<f64>) -> Ask, longest: Duration) -> Option<f64> {
        if self.condition() != Condition::Running {
            return None;
        }
        let (tell, told) = channel();
        self.tell.send(ask(tell)).ok()?;
        told.recv_timeout(longest).ok()
    }

    pub(crate) fn missed(&self) -> u32 {
        lock(&self.state).missed
    }

    pub(crate) fn has_editor(&self) -> bool {
        lock(&self.state).window != Pane::None
    }

    pub(crate) fn is_shown(&self) -> bool {
        lock(&self.state).window == Pane::Open
    }

    pub(crate) fn show(&self, title: &str) {
        let _over = self.tell.send(Ask::Show(title.to_owned()));
    }

    pub(crate) fn start_again(&self) {
        let _over = self.tell.send(Ask::StartAgain);
    }

    /// Nobody wants it any more. It plays on for as long as anyone still listens
    /// to it.
    pub(crate) fn let_go(&self) {
        lock(&self.state).is_wanted = false;
    }

    /// Want it again. `false` if it is too late for that.
    pub(crate) fn take_back(&self) -> bool {
        let mut state = lock(&self.state);
        state.is_wanted = !state.is_over && self.source.current();
        state.is_wanted
    }

    pub(crate) fn is_over(&self) -> bool {
        lock(&self.state).is_over
    }
}

impl Drop for Minder {
    fn drop(&mut self) {
        self.let_go();
    }
}

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the thread has.
struct Mind {
    source: Source,
    wanted: Wanted,
    /// What the plugin was last known to remember.
    memory: Option<Memory>,
    library: Library,
    is_offline: bool,
    news: Sender<Notice>,
    asked: Receiver<Ask>,
    state: Arc<Mutex<State>>,
}

/// Why a plugin runs no more.
enum End {
    /// Nobody wants it.
    Unwanted,
    Stopped(Trouble),
}

impl Mind {
    fn tell(&self, news: Heard) {
        let _nobody_listening = self.news.send(self.source.notice(news));
    }

    fn become_(&self, condition: Condition, outside: Option<Arc<Outside>>) {
        let mut state = lock(&self.state);
        (state.condition, state.outside) = (condition, outside);
        state.window = Pane::None;
        if state.condition != Condition::Running {
            // The next one can be another version of it.
            (state.settings, state.touched) = (Arc::default(), None);
            state.spoken = Spoken::default();
        }
        drop(state);
        self.tell(Heard::Changed(self.wanted.number));
    }

    /// Undo can take back a device right up to this decision. Publish
    /// the decision under the same lock that `take_back` checks.
    fn retire_if_unused(&self) -> bool {
        let mut state = lock(&self.state);
        if state.unused() {
            state.is_over = true;
        }
        state.is_over
    }

    /// Wait for a while, or until somebody says to start again. `false` if nobody
    /// wants it any more.
    fn wait(&self, to_start: impl Fn() -> bool) -> bool {
        while !self.retire_if_unused() {
            match self.asked.recv_timeout(TICK) {
                Ok(Ask::StartAgain) => return true,
                Err(RecvTimeoutError::Timeout) if to_start() => return true,
                // Whoever wants to know what it remembers knows it already.
                Ok(_) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return false,
            }
        }
        false
    }

    /// Wait for a file in the right format, or for the device to go away.
    fn find(&self) -> Option<PathBuf> {
        loop {
            let again = match self.library.place(self.wanted.format, &self.wanted.id) {
                Place::In(path) => {
                    if lock(&self.state).condition == Condition::Missing {
                        self.become_(Condition::Starting, None);
                    }
                    return Some(path);
                }
                Place::Looking => self.wait(|| true),
                Place::Nowhere(news) => {
                    self.become_(Condition::Missing, None);
                    self.wait(|| self.library.news() != news)
                }
            };
            if !again {
                return None;
            }
        }
    }

    fn mind(&mut self) {
        let mut stopped: Option<Instant> = None;
        while let Some(path) = self.find() {
            let state = self.memory.as_ref().and_then(Memory::bytes);
            let start = Start {
                path: &path,
                id: &self.wanted.id,
                rate: self.wanted.rate,
                state: state.as_deref(),
                offline: self.is_offline,
            };
            let ports = crate::ports::patch(&self.wanted.patch);
            let began = Plugin::patched(self.library.worker(), &start, &ports, STARTS);
            let has_begun = began.is_ok();
            let link = began.as_ref().ok().map(Plugin::link);
            let trouble = match began.map(|plugin| self.run(plugin)) {
                Ok(End::Unwanted) => return,
                Ok(End::Stopped(trouble)) | Err(trouble) => trouble,
            };
            // Nobody can hear a render, so it is not patched up either.
            let again = has_begun
                && !self.is_offline
                && stopped.is_none_or(|stopped| stopped.elapsed() > OFTEN);
            stopped = Some(Instant::now());
            let why = trouble.to_string();
            let condition = if again {
                Condition::Starting
            } else {
                Condition::Stopped(why.clone())
            };
            self.become_(condition, None);
            // Whoever still waits for its sound can also ask why there is none now.
            if let Some(link) = link {
                link.give_up();
            }
            self.tell(Heard::Stopped(self.wanted.number, why));
            if !again {
                if !self.wait(|| false) {
                    return;
                }
                self.become_(Condition::Starting, None);
            }
        }
    }

    fn describe(&self, all: &[plugins::Setting]) {
        let settings = spoken::settings(all);
        let mut state = lock(&self.state);
        state.settings = settings;
        state.spoken = Spoken::default();
        state.touched = None;
        drop(state);
        self.tell(Heard::Said(self.wanted.number));
    }

    /// Mind a plugin that has started, until nobody wants it or it stops.
    fn run(&mut self, mut plugin: Plugin) -> End {
        let link = plugin.link();
        let remembers = if self.is_offline { 1 } else { REMEMBERS };
        let remembers = self.wanted.rate.saturating_mul(remembers) as usize;
        let outside = Arc::new(Outside::new(plugin.link(), remembers));
        lock(&self.state).settings = spoken::settings(&plugin.about().settings);
        self.become_(Condition::Running, Some(outside));
        if plugin.about().has_editor {
            lock(&self.state).window = Pane::Closed;
        }
        // When it was set up differently first and last, since that was asked for.
        let mut changed: Option<(Instant, Instant)> = None;
        let mut stuck: Option<Instant> = None;
        let mut later = None;
        let missed_before = lock(&self.state).missed;
        loop {
            let is_open = lock(&self.state).window == Pane::Open;
            let tick = if is_open { GLANCE } else { TICK };
            let ask = later
                .take()
                .map_or_else(|| self.asked.recv_timeout(tick), Ok);
            match ask {
                Ok(ask) => {
                    let is_recall = matches!(ask, Ask::Recall(For::Song, _));
                    if let Err(trouble) = self.answer(&mut plugin, ask, &mut later) {
                        return End::Stopped(trouble);
                    }
                    changed.take_if(|_| is_recall);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => lock(&self.state).is_wanted = false,
            }
            let news = match plugin.news() {
                Ok(news) => news,
                Err(trouble) => return End::Stopped(trouble),
            };
            let now = Instant::now();
            for report in news {
                match report {
                    Report::Settings(all) => {
                        self.describe(&all);
                    }
                    Report::Changed => {
                        let first = changed.map_or(now, |(first, _)| first);
                        changed = Some((first, now));
                    }
                    Report::Latency(_) => self.tell(Heard::Changed(self.wanted.number)),
                    Report::Pressed(key) => {
                        let pane = lock(&self.state).window;
                        if let Some(key) = pane.returned(key) {
                            self.tell(Heard::Pressed(key));
                        }
                    }
                    Report::Touched(setting) => {
                        let is_new = lock(&self.state).touched.replace(setting) != Some(setting);
                        if is_new {
                            self.tell(Heard::Said(self.wanted.number));
                        }
                    }
                    Report::Closed => lock(&self.state).window = Pane::Closed,
                    _ => {}
                }
            }
            lock(&self.state).missed = missed_before.saturating_add(link.missed());
            if link.is_stuck() {
                let since = *stuck.get_or_insert(now);
                if now.duration_since(since) > STUCK {
                    return End::Stopped(plugin.stall_cause());
                }
            } else {
                stuck = None;
            }
            let is_due = |(first, last): (Instant, Instant)| {
                now.duration_since(last) > RESTS || now.duration_since(first) > AT_LAST
            };
            if changed.is_some_and(is_due) {
                changed = None;
                if let Err(trouble) = self.recall(&mut plugin, For::Song) {
                    return End::Stopped(trouble);
                }
            }
            if lock(&self.state).unused() {
                // It may come back with everything else that is undone.
                let _too_bad = self.recall(&mut plugin, For::Song);
                if self.retire_if_unused() {
                    return End::Unwanted;
                }
            }
        }
    }

    /// Do what somebody has asked for. Whatever comes with it and is for another time
    /// is left for `later`.
    ///
    /// # Errors
    /// The plugin can't go on.
    fn answer(
        &mut self,
        plugin: &mut Plugin,
        ask: Ask,
        later: &mut Option<Ask>,
    ) -> Result<(), Trouble> {
        match ask {
            Ask::Show(title) => match plugin.show(&title, SHOWS) {
                Ok(()) => lock(&self.state).window = Pane::Open,
                // It plays on without a window. Not all know before that they have
                // none.
                Err(Trouble::Refused(_)) => {
                    lock(&self.state).window = Pane::None;
                    self.tell(Heard::Listed);
                }
                Err(Trouble::Hangs) => {}
                Err(trouble) => return Err(trouble),
            },
            Ask::Recall(for_what, to) => {
                if let Some(memory) = self.recall(plugin, for_what)? {
                    let _too_late = to.send((self.wanted.number, memory));
                }
            }
            Ask::Value(setting, typed, to) => {
                let said = match typed {
                    Some(typed) => plugin.understand(setting, &typed, READS),
                    None => plugin.read(&[(setting, None)], READS).map(|said| {
                        let said = said.into_iter().flatten().next();
                        said.map(|said| said.value)
                    }),
                };
                match said {
                    Ok(said) => {
                        // Without an answer whoever asked needs not wait any longer.
                        let _too_late = said.map(|said| to.send(said));
                    }
                    Err(Trouble::Refused(_) | Trouble::Hangs) => {}
                    Err(trouble) => return Err(trouble),
                }
            }
            Ask::Words(setting, value) => self.read(plugin, (setting, value), later)?,
            Ask::StartAgain => {}
        }
        Ok(())
    }

    /// Have it say what some values are called: this one, and all that somebody has
    /// asked for right after it. Whatever was asked for next is left for `later`.
    fn read(
        &self,
        plugin: &mut Plugin,
        first: (u32, f64),
        later: &mut Option<Ask>,
    ) -> Result<(), Trouble> {
        let mut values = vec![first];
        for ask in self.asked.try_iter() {
            if let Ask::Words(setting, value) = ask {
                values.push((setting, value));
            } else {
                *later = Some(ask);
                break;
            }
        }
        let wanted: Vec<_> = values
            .iter()
            .map(|&(id, value)| (id, Some(value)))
            .collect();
        let said = match plugin.read(&wanted, READS) {
            Ok(said) => said,
            // They can be asked for again.
            Err(Trouble::Refused(_) | Trouble::Hangs) => vec![],
            Err(trouble) => return Err(trouble),
        };
        let mut said = said.into_iter();
        let mut state = lock(&self.state);
        for (setting, value) in values {
            let words = said.next().flatten().map(|said| said.words);
            state.spoken.learn(setting, value, words.as_deref());
        }
        drop(state);
        self.tell(Heard::Said(self.wanted.number));
        Ok(())
    }

    /// Return only a fresh answer. Keep the last one for a restart even if the
    /// plugin can't answer now.
    fn recall(&mut self, plugin: &mut Plugin, for_what: For) -> Result<Option<Memory>, Trouble> {
        match plugin.save(RECALLS) {
            Ok(state) => {
                let memory = Memory::of(&state);
                self.memory = Some(memory.clone());
                if for_what == For::Song {
                    self.tell(Heard::Remembers(self.wanted.number, memory.clone()));
                }
                Ok(Some(memory))
            }
            // It won't say, or is busy with a menu that is open. If it hangs, its
            // sound tells.
            Err(Trouble::Refused(_) | Trouble::Hangs) => Ok(None),
            Err(trouble) => Err(trouble),
        }
    }
}

#[cfg(test)]
mod editor_keys {
    use super::*;

    #[test]
    fn a_key_must_come_from_an_open_editor_and_be_one_character() {
        let key = |s: &str| plugins::Press {
            text: s.into(),
            command: true,
            shift: true,
        };
        for pane in [Pane::None, Pane::Closed] {
            assert_eq!(pane.returned(key(" ")), None);
        }
        for s in ["", "01", "zxy", "11111"] {
            assert_eq!(Pane::Open.returned(key(s)), None);
        }
        for s in ["2", "é", "𝄞"] {
            let expected = Press {
                text: s.into(),
                command: true,
                shift: true,
            };
            assert_eq!(Pane::Open.returned(key(s)), Some(expected));
        }
    }
}
