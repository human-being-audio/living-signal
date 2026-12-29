//! The passes of a loop that a run has left. Each is a version of the song by itself, and a
//! long run can have hundreds, so somebody else cuts them once it is over.

use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

use model::{Performance, Song};
use project::{Id, Memory, OnePass, Pass, Project, Recorded};
use timing::{Occurrence, OutOfRange, Quarters, Route};

use crate::{
    keeper::{Take, refused, restored as restored_with},
    lost::{Heard, offsets},
    takes,
};

/// Capturing one pass changes little, but a jam can go round for hours, and a sound that is
/// held all that time gets a cut for every return. So the newest ones are kept, up to so
/// much in all. `Pass::cost` says what counts.
pub(crate) const MOST: usize = 1 << 18;

/// What a run has left, if anything was played by hand in it.
pub(crate) struct Left {
    pub(crate) take: Take,
    /// If the song has looped, everything that was played.
    pub(crate) looped: Option<Box<Looped>>,
    /// For how many milliseconds the song was played.
    pub(crate) ran: Option<u64>,
}

/// A run as it was played, until it stopped.
pub(crate) struct Looped {
    pub(crate) song: Song,
    pub(crate) performance: Performance,
    /// The first frame of it, and the beat that it stopped on.
    pub(crate) from: Occurrence,
    pub(crate) until: Quarters,
    /// The song with what was removed from it during the run.
    pub(crate) base: Option<Arc<Project>>,
}

/// The passes of a run, the newest first, and the song that they change.
#[derive(Debug, Default)]
pub(crate) struct Passes {
    pub(crate) on: Project,
    /// What its plugins remembered.
    pub(crate) memories: HashMap<u64, Memory>,
    pub(crate) all: Vec<Pass>,
}

/// A run once it was cut.
#[derive(Default)]
pub(crate) struct Cut {
    pub(crate) labels: Vec<OnePass>,
    pub(crate) passes: Arc<Passes>,
    /// Every recording that is in one of them.
    pub(crate) tapes: BTreeSet<Id>,
    /// Either side of a join on any available pass.
    pub(crate) files: BTreeSet<Id>,
    /// What each pass with a recording has of them.
    pub(crate) heard: Vec<(u64, Heard)>,
    /// Why some of them can't be captured.
    pub(crate) failed: Option<String>,
}

impl From<Take> for Left {
    fn from(take: Take) -> Self {
        Self {
            take,
            looped: None,
            ran: None,
        }
    }
}

impl Cut {
    pub(crate) fn failed(why: String) -> Self {
        Self {
            failed: Some(why),
            ..Self::default()
        }
    }
}

impl Looped {
    /// Every pass in which something was played, the newest first, as long as all of them
    /// don't cost more than this.
    pub(crate) fn cut(
        &self,
        on: Project,
        memories: HashMap<u64, Memory>,
        tapes: &BTreeSet<u64>,
        most: usize,
    ) -> Cut {
        let restored = self.base.as_deref();
        let restored = restored.map(|base| restored_with(&self.song, &self.performance, base));
        let restored = match restored.transpose() {
            Ok(restored) => restored,
            Err(why) => return Cut::failed(why),
        };
        let played = restored.as_ref();
        let (song, performance) =
            played.map_or((&self.song, &self.performance), |(song, copy)| (song, copy));
        let all = match performance.passes(song, self.until) {
            Ok(all) => all,
            Err(why) => return Cut::failed(refused(why)),
        };
        let rate = song.tempo().sample_rate();
        let nudges = offsets(&on, rate);
        let recorded = tapes.iter().map(|&tape| (tape, Recorded::tape(tape, rate)));
        let recorded = recorded.collect();
        let mut cut = Cut::default();
        let (mut passes, mut left) = (vec![], most);
        for pass in all.rev() {
            let made = pass.map_err(refused).and_then(|taken| {
                if taken.song == *song {
                    return Ok(None);
                }
                let number = u64::try_from(taken.pass).map_err(refused)?;
                let pass = Pass::of(number, &on, &taken.song, &recorded).map_err(refused)?;
                let turn = performance.route().pass(taken.pass).map_err(refused)?;
                let is_whole = turn.to.is_some_and(|end| end <= self.until);
                let ran = self.ran(performance.route(), turn);
                Ok(Some((pass, taken.song, is_whole, ran.map_err(refused)?)))
            });
            match made {
                Ok(None) => {}
                Ok(Some((pass, song, is_whole, ran))) => {
                    let about = takes::about(&song, &on);
                    let label = OnePass {
                        number: pass.number,
                        length: about.length,
                        milliseconds: about.milliseconds,
                        ran,
                        tracks: about.tracks,
                        lost: None,
                        is_whole,
                        captured: None,
                    };
                    let costs = [pass.cost(), label.cost()];
                    let rest = costs
                        .into_iter()
                        .try_fold(left, |left, cost| left.checked_sub(cost?));
                    let Some(rest) = rest else {
                        cut.failed = Some(format!("only the last {} are kept", passes.len()));
                        break;
                    };
                    left = rest;
                    let heard = takes::tapes(&song, |tape| tapes.contains(&tape));
                    cut.tapes.extend(heard);
                    cut.files.extend(takes::used(&song));
                    let heard = Heard::of(&song, &nudges, |tape| tapes.contains(&tape));
                    cut.heard.extend(heard.map(|heard| (pass.number, heard)));
                    cut.labels.push(label);
                    passes.push(pass);
                }
                Err(why) => cut.failed = Some(why),
            }
        }
        cut.passes = Arc::new(Passes {
            on,
            memories,
            all: passes,
        });
        cut
    }
}

impl Looped {
    /// For how many milliseconds the song was played in a pass.
    fn ran(&self, route: &Route, pass: timing::Pass) -> Result<u64, OutOfRange> {
        let until = pass.to.map_or(self.until, |end| end.min(self.until));
        // The first has no beginning of its own.
        let from = pass.from.map(|from| route.frame_at(from)).transpose()?;
        let from = from.unwrap_or(self.from);
        let frames = route.frame_at(until)?.get() - from.get();
        let rate = u64::from(route.tempo().sample_rate());
        Ok(u64::try_from(frames).unwrap_or(0).saturating_mul(1_000) / rate)
    }
}

/// The pass that capturing the whole take means: the last whole one, or the one under way.
pub(crate) fn own(labels: &[OnePass]) -> Option<u64> {
    let whole = labels.iter().find(|pass| pass.is_whole);
    whole.or_else(|| labels.first()).map(|pass| pass.number)
}

#[cfg(test)]
mod tests {
    use project::Track;
    use timing::Loop;

    use super::*;

    /// One track that records a bar eight times. Each pass has one clip with one cut, in
    /// one place.
    fn looped() -> (Looped, Project) {
        let on = Project {
            tracks: vec![Track::default()].into(),
            ..Project::default()
        };
        let song = on.song(48_000).expect("a song");
        let bar = Loop::new(Quarters::ZERO, Quarters::whole(4)).expect("a bar");
        let performance = Performance::new(&song).in_loop(bar);
        let mut performance = performance.expect("it goes round");
        performance.record(0, 500, Occurrence::new(0));
        let looped = Looped {
            song,
            performance,
            from: Occurrence::new(0),
            until: Quarters::whole(32),
            base: None,
        };
        (looped, on)
    }

    /// Each costs 8: a clip and its name, a cut, a placement, a sound with a name and a file,
    /// and a track in the list. A track with 6,400 letters in its name costs 100 more there.
    #[test]
    fn the_newest_passes_stay_when_there_are_too_many() {
        for (most, letters, first, says) in [
            (64, 0, 0, false),
            (63, 0, 1, true),
            (24, 0, 5, true),
            (7, 0, 8, true),
            (324, 6_400, 5, true),
            (323, 6_400, 6, true),
        ] {
            let (looped, mut on) = looped();
            on.tracks[0].name = "n".repeat(letters);
            let cut = looped.cut(on, HashMap::new(), &[500].into(), most);
            let numbers: Vec<_> = cut.labels.iter().map(|pass| pass.number).collect();
            assert_eq!(numbers, (first..8).rev().collect::<Vec<_>>(), "{most}");
            let kept: Vec<_> = cut.passes.all.iter().map(|pass| pass.number).collect();
            assert_eq!(kept, numbers);
            assert_eq!(cut.failed.is_some(), says, "{:?}", cut.failed);
        }
    }

    /// After two beats of the ninth pass, at the end of the eighth, and within the first.
    #[test]
    fn capture_means_the_last_whole_pass_or_the_one_under_way() {
        for (quarters, first) in [(34, 7), (32, 7), (3, 0)] {
            let (mut looped, on) = looped();
            looped.until = Quarters::whole(quarters);
            let cut = looped.cut(on, HashMap::new(), &[500].into(), MOST);
            assert_eq!(own(&cut.labels), Some(first), "after {quarters}");
        }
        assert_eq!(own(&[]), None);
    }

    #[test]
    fn only_files_the_passes_play_are_borrowed() {
        use project::{Edit, Onto, Row, Sound};
        let mut on = Project {
            tracks: vec![Track::default()].into(),
            scenes: (0..3).map(|_| Row::default()).collect(),
            ..Project::default()
        };
        for row in 0..3 {
            let name = std::path::Path::new("Clip.wav");
            let source = Sound::new(name, format!("{row:02x}").repeat(32), (48_000, 96_000, 2));
            on.apply(&Edit::AddSound {
                sound: Box::new(source),
                onto: Onto::Slot { track: 0, row },
            });
        }
        let song = on.song(48_000).unwrap();
        let bar = Loop::new(Quarters::ZERO, Quarters::whole(4)).unwrap();
        let mut performance = Performance::new(&song).in_loop(bar).unwrap();
        performance
            .commit(&song, &on.scene(0).unwrap(), Quarters::ZERO)
            .unwrap();
        performance
            .commit(&song, &on.scene(1).unwrap(), Quarters::whole(4))
            .unwrap();
        let looped = Looped {
            song,
            performance,
            from: Occurrence::new(0),
            until: Quarters::whole(8),
            base: None,
        };
        let expected = [on.sounds[0].id, on.sounds[1].id];
        let cut = looped.cut(on, HashMap::new(), &BTreeSet::new(), MOST);
        assert_eq!(cut.failed, None);
        assert_eq!(own(&cut.labels), Some(1));
        assert_eq!(cut.files, BTreeSet::from(expected));
    }
}
