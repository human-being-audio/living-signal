use std::{
    collections::HashMap,
    fmt,
    sync::{
        Arc,
        mpsc::{Receiver, Sender, channel},
    },
    time::{Duration, Instant},
};

use headless::Outside;
use project::Memory;
use studio::{Condition, GivenUp, Heard, Listed, Rack, Setting, Wanted};

use crate::{
    library::Library,
    minder::{For, Minder},
    ports::Notice,
};

/// The plugins of a song, each in a process of its own.
pub struct Plugins {
    library: Library,
    /// The news of the library that this has heard.
    known: u64,
    is_offline: bool,
    minders: HashMap<u64, Minder>,
    /// Nobody wants these any more, but someone may still hear them.
    leaving: Vec<Minder>,
    tell: Sender<Notice>,
    news: Receiver<Notice>,
    waiting: Vec<Notice>,
}

impl fmt::Debug for Plugins {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Plugins")
            .field("library", &self.library)
            .field("minders", &self.minders)
            .finish_non_exhaustive()
    }
}

impl Plugins {
    #[must_use]
    pub fn new(library: Library) -> Self {
        let (tell, news) = channel();
        Self {
            known: library.news(),
            library,
            is_offline: false,
            minders: HashMap::new(),
            leaving: vec![],
            waiting: vec![],
            tell,
            news,
        }
    }

    #[cfg(test)]
    pub(crate) fn insert_for_test(&mut self, minder: Minder) {
        self.minders.insert(minder.wanted.number, minder);
    }

    #[cfg(test)]
    pub(crate) fn line_for_test(&self) -> Sender<Notice> {
        self.tell.clone()
    }

    #[cfg(test)]
    pub(crate) fn memory_for_test(&self, number: u64) -> Option<Memory> {
        self.minders.get(&number)?.wanted.memory.clone()
    }

    /// A retired worker can have sent a final save just before it
    /// declined Undo. Drain only after that decision. Other instances'
    /// notices must still pass the ordinary lifetime check at delivery.
    fn replace(&mut self, mut one: Wanted) -> Minder {
        let number = one.number;
        let last = self.leaving.iter().find(|left| {
            same_assignment(&left.wanted, &one) && left.source.current() && left.is_over()
        });
        let saved = last.and_then(|left| {
            self.waiting.extend(self.news.try_iter());
            self.waiting
                .iter()
                .rev()
                .find_map(|n| n.saved_by(&left.source, number))
        });
        // A retiring engine may still be playing an older assignment.
        for left in self
            .leaving
            .iter()
            .filter(|left| left.wanted.number == number)
        {
            left.source.retire();
        }
        if let Some(memory) = &saved {
            one.memory = Some(memory.clone());
        }
        let new = Minder::new(
            one,
            self.library.clone(),
            self.is_offline,
            self.tell.clone(),
        );
        if let Some(memory) = saved {
            // The song needs the state too, but only while this new
            // assignment is current. Deliver it before later edits.
            self.waiting
                .push(new.source.notice(Heard::Remembers(number, memory)));
        }
        new
    }

    fn ask_all(
        &self,
        longest: Duration,
        for_what: For,
        only: Option<&[u64]>,
    ) -> (Vec<(u64, Memory)>, Vec<u64>) {
        let until = Instant::now() + longest;
        let (tell, told) = channel();
        let minders = self
            .minders
            .iter()
            .filter(|(n, _)| only.is_none_or(|all| all.contains(n)));
        let asked = minders.filter(|(_, minder)| minder.recall(for_what, tell.clone()));
        let mut silent: Vec<_> = asked.map(|(&number, _)| number).collect();
        drop(tell);
        let mut said = vec![];
        while !silent.is_empty()
            && let left = until.saturating_duration_since(Instant::now())
            && let Ok((number, memory)) = told.recv_timeout(left)
        {
            silent.retain(|&other| other != number);
            said.push((number, memory));
        }
        (said, silent)
    }

    #[must_use]
    pub const fn library(&self) -> &Library {
        &self.library
    }
}

fn same_assignment(old: &Wanted, new: &Wanted) -> bool {
    (old.number, old.format, &old.id, old.rate) == (new.number, new.format, &new.id, new.rate)
        && old.patch.agrees(&new.patch, new.format)
}

impl Rack for Plugins {
    fn plugins(&self) -> Arc<[Listed]> {
        self.library.listed()
    }

    fn given_up(&self) -> Vec<GivenUp> {
        let given_up = self.library.given_up().into_iter();
        let given_up = given_up.map(|(path, why)| {
            let name = path.file_name().unwrap_or_default();
            let name = name.to_string_lossy().into_owned();
            GivenUp { name, why }
        });
        given_up.collect()
    }

    fn look_again(&mut self) {
        self.library.look_again(true);
    }

    fn is_looking(&self) -> bool {
        self.library.is_looking()
    }

    fn run(&mut self, wanted: Vec<Wanted>) {
        let is_unwanted = |_: &u64, minder: &mut Minder| {
            !wanted
                .iter()
                .any(|one| same_assignment(&minder.wanted, one))
        };
        for (_, minder) in self.minders.extract_if(is_unwanted) {
            minder.let_go();
            self.leaving.push(minder);
        }
        for one in wanted {
            if self.minders.contains_key(&one.number) {
                continue;
            }
            let mut leaving = self.leaving.iter();
            let back =
                leaving.position(|left| same_assignment(&left.wanted, &one) && left.take_back());
            let number = one.number;
            let minder = if let Some(back) = back {
                self.leaving.swap_remove(back)
            } else {
                self.replace(one)
            };
            self.minders.insert(number, minder);
        }
    }

    fn find(&self, number: u64) -> Option<Arc<Outside>> {
        self.minders.get(&number)?.outside()
    }

    fn condition(&self, number: u64) -> Condition {
        let minder = self.minders.get(&number);
        minder.map_or(Condition::Missing, Minder::condition)
    }

    fn start_again(&mut self, number: u64) {
        if let Some(minder) = self.minders.get(&number) {
            minder.start_again();
        }
    }

    fn settings(&self, number: u64) -> Arc<[Setting]> {
        let minder = self.minders.get(&number);
        minder.map_or_else(Arc::default, Minder::settings)
    }

    fn words(&self, number: u64, setting: u32, value: f64) -> Option<String> {
        self.minders.get(&number)?.words(setting, value)
    }

    fn value(&self, number: u64, setting: u32, longest: Duration) -> Option<f64> {
        self.minders.get(&number)?.value(setting, longest)
    }

    fn understand(&self, number: u64, setting: u32, typed: &str, longest: Duration) -> Option<f64> {
        self.minders
            .get(&number)?
            .understand(setting, typed, longest)
    }

    fn touched(&self, number: u64) -> Option<u32> {
        self.minders.get(&number)?.touched()
    }

    fn has_editor(&self, number: u64) -> bool {
        self.minders.get(&number).is_some_and(Minder::has_editor)
    }

    fn show(&mut self, number: u64, title: &str) {
        if let Some(minder) = self.minders.get(&number) {
            minder.show(title);
        }
    }

    fn is_showing(&self) -> bool {
        self.minders.values().any(Minder::is_shown)
    }

    fn missed(&self, number: u64) -> u32 {
        self.minders.get(&number).map_or(0, Minder::missed)
    }

    fn news(&mut self) -> Vec<Heard> {
        // A finished worker can send no more messages. Drain its
        // last ones here before a later run can reuse its number.
        self.leaving.retain(|minder| !minder.is_over());
        let mut news: Vec<_> = self
            .waiting
            .drain(..)
            .chain(self.news.try_iter())
            .filter_map(Notice::read)
            .collect();
        let known = self.library.news();
        if known != self.known {
            self.known = known;
            news.push(Heard::Listed);
        }
        news
    }

    fn recall(&mut self, longest: Duration) -> (Vec<(u64, Memory)>, Vec<u64>) {
        self.ask_all(longest, For::Song, None)
    }

    fn before_rewiring(
        &mut self,
        numbers: &[u64],
        longest: Duration,
    ) -> (Vec<(u64, Memory)>, Vec<u64>) {
        self.ask_all(longest, For::Song, Some(numbers))
    }

    fn snapshot(&mut self, longest: Duration) -> (Vec<(u64, Memory)>, Vec<u64>) {
        self.ask_all(longest, For::Render, None)
    }

    fn snapshot_of(
        &mut self,
        numbers: &[u64],
        longest: Duration,
    ) -> (Vec<(u64, Memory)>, Vec<u64>) {
        self.ask_all(longest, For::Render, Some(numbers))
    }

    fn offline(&self) -> Box<dyn Rack + Send> {
        let mut offline = Self::new(self.library.clone());
        offline.is_offline = true;
        Box::new(offline)
    }
}
