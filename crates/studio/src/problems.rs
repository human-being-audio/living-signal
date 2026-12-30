//! What has gone wrong, until somebody has seen it or it isn't so any more.

/// The song was not saved.
pub(crate) const FAILED: &str = "failed";

/// The song was saved without some of its sounds.
pub(crate) const SOUNDS: &str = "sounds";

/// What a problem is about. The most serious comes first: what can cost somebody their
/// work, then what the song sounds without, then what somebody asked for and didn't get.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum About {
    /// Work that is not saved isn't kept either.
    Keeping,
    /// What comes in isn't recorded, or not all of it.
    Recording,
    /// The song was not saved, or something of it wasn't.
    Saving,
    /// Something is not in a song that has been left since.
    Left,
    /// Parts of the song could not be read.
    Damage,
    /// Sounds of the song are not there.
    Sounds,
    /// A plugin of the song has stopped.
    Plugin,
    /// The song can't be heard.
    Playing,
    /// It is heard somewhere else than was asked for.
    Output,
    /// A file was not put into the song.
    Adding,
    Exporting,
    /// Another song was not opened.
    Opening,
    /// The song could not be changed like that.
    Editing,
    /// Whatever the rest of the program says.
    Other,
}

#[derive(Debug)]
struct Problem {
    about: About,
    /// Which one of those, if there can be several.
    which: String,
    words: String,
    take: Option<project::Id>,
}

/// All of them, with the most serious first. Of those that are about the same there is
/// only the last. None of the others ever takes the place of one.
#[derive(Debug, Default)]
pub(crate) struct Problems(Vec<Problem>);

impl Problems {
    pub(crate) fn say(&mut self, about: About, words: impl Into<String>) {
        self.say_of(about, "", words);
    }

    pub(crate) fn say_of(&mut self, about: About, which: &str, words: impl Into<String>) {
        self.put(about, which, words.into(), None);
    }

    /// A problem about one waiting take ends with that take. Two takes
    /// can have exactly the same explanation.
    pub(crate) fn for_take(&mut self, about: About, which: &str, take: project::Id, words: String) {
        self.forget_takes(|id| id == take);
        self.put(about, which, words, Some(take));
    }

    pub(crate) fn forget_takes(&mut self, done: impl Fn(project::Id) -> bool) {
        self.0.retain(|problem| !problem.take.is_some_and(&done));
    }

    fn put(&mut self, about: About, which: &str, words: String, take: Option<project::Id>) {
        self.forget_of(about, which);
        let at = self.0.partition_point(|problem| problem.about <= about);
        let problem = Problem {
            about,
            which: which.to_owned(),
            words,
            take,
        };
        self.0.insert(at, problem);
    }

    /// None of these is so any more.
    pub(crate) fn forget(&mut self, about: About) {
        self.0.retain(|problem| problem.about != about);
    }

    pub(crate) fn forget_of(&mut self, about: About, which: &str) {
        let is_it = |problem: &Problem| problem.about == about && problem.which == which;
        self.0.retain(|problem| !is_it(problem));
    }

    /// What is said about something, if anything is.
    pub(crate) fn of(&self, about: About, which: &str) -> Option<&str> {
        let mut all = self.0.iter();
        let found = all.find(|problem| problem.about == about && problem.which == which);
        found.map(|problem| problem.words.as_str())
    }

    /// Somebody has seen the first. `false` if there is none.
    pub(crate) fn dismiss(&mut self) -> bool {
        let has_any = !self.0.is_empty();
        self.0.drain(..usize::from(has_any));
        has_any
    }

    pub(crate) fn words(&self) -> impl ExactSizeIterator<Item = &str> {
        self.0.iter().map(|problem| problem.words.as_str())
    }

    /// A song is left for another one. What was wrong with it is over, apart from what is
    /// not on disk.
    pub(crate) fn leave(&mut self, (name, from): (&str, &str), to: &str) {
        use About::{Damage, Editing, Left, Opening, Playing, Plugin, Saving, Sounds};
        // Nobody can leave a song that isn't saved, so that has been done since.
        self.forget_of(Saving, FAILED);
        let is_over = [Damage, Sounds, Plugin, Playing, Opening, Editing];
        self.0.retain(|problem| !is_over.contains(&problem.about));
        for problem in &mut self.0 {
            if problem.about == Saving {
                problem.about = Left;
                problem.which = format!("{} {from}", problem.which);
                problem.words = format!("{name}: {}", problem.words);
            }
        }
        // Whoever comes back to a song is told what is missing now.
        self.forget_of(Left, &format!("{SOUNDS} {to}"));
    }
}
