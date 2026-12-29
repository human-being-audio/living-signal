//! A take that has recordings in it. Its clips need files before it can be captured, and
//! making those can take a moment, so somebody else does it.

mod lanes;
use lanes::Others;

use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        mpsc::{Receiver, TryRecvError, channel},
    },
    thread,
};

use model::Song;
use project::{Checked, Id, LanePlan, Project, Recorded, Sound};
use tape::{Line, Tape};

use super::{Studio, passes::Chosen};
use crate::{
    lost::{Part, in_file, offsets},
    problems::About,
};

/// A take on its way into the song.
#[derive(Debug)]
pub(super) struct Making {
    pub(super) take: Song,
    earlier: Project,
    /// Chosen of the finished ones it is. A run that goes on hands back its own at the end.
    pub(super) of: Option<Chosen>,
    told: Receiver<Result<Made, String>>,
}

/// The sounds that were made for it, by the numbers that it has for them, and where they
/// are, by their hashes.
#[derive(Default)]
struct Made {
    lanes: LanePlan,
    apart: Option<u64>,
    recorded: HashMap<u64, Recorded>,
    files: BTreeMap<String, PathBuf>,
}

/// A failed batch, or one nobody is waiting for, leaves no private copies.
impl Drop for Made {
    fn drop(&mut self) {
        for path in self.files.values() {
            let _it_stays = std::fs::remove_file(path);
        }
    }
}

/// A tape, and from where to where it is needed.
struct Need {
    tape: u64,
    path: PathBuf,
    part: (i64, i64),
    /// What the sound is called.
    name: String,
}

impl Studio {
    /// What a take needs of the tapes.
    fn needs(&self, take: &Song, base: &Project) -> BTreeMap<u64, Need> {
        let nudges = offsets(base, take.tempo().sample_rate());
        let mut needs: BTreeMap<u64, Need> = BTreeMap::new();
        for track in 0..take.track_count() {
            for placed in take.track(track) {
                let Some(clip) = take.clip(placed.clip) else {
                    continue;
                };
                let cuts = clip.cuts();
                for (i, cut) in cuts.iter().enumerate() {
                    let Some(path) = self.inputs.tapes.get(&cut.sound) else {
                        continue;
                    };
                    // Count only up to the next input or the end of this cut. The tape
                    // writer adds room around it only where the tape has real samples.
                    let Some(part) = Part::of(take, placed, cut, cuts.get(i + 1)) else {
                        continue;
                    };
                    // The first samples on a late track can precede
                    // beat zero. Keep them in the file even when the
                    // nudge exceeds the tape writer's extra two seconds.
                    let nudge = nudges.get(&take.track_id(track));
                    let from = if part.at == 0 && nudge == Some(&cut.from) {
                        0
                    } else {
                        cut.from
                    };
                    let part = (from, part.end);
                    let whose = self.project().tracks.iter();
                    let whose = whose
                        .clone()
                        .find(|own| own.id.get() == take.track_id(track));
                    let name = whose.map_or("Recording", |own| own.name.as_str());
                    let need = needs.entry(cut.sound).or_insert_with(|| Need {
                        tape: cut.sound,
                        path: path.clone(),
                        part,
                        name: name.to_owned(),
                    });
                    need.part = (need.part.0.min(part.0), need.part.1.max(part.1));
                }
            }
        }
        needs
    }

    /// Capture a take, now or as soon as there are files for what was recorded in it.
    /// A finished one stays in the list until then, so it is still there if it can't be.
    pub(super) fn keep(&mut self, take: &Song, of: Option<(Chosen, &Project)>) {
        if !self.fits(take, of) {
            return;
        }
        let earlier = of.map(|(_, base)| base);
        let base = earlier
            .or(self.take_base.as_deref())
            .unwrap_or_else(|| self.project());
        let mut needs = self.needs(take, base);
        let of = of.map(|(chosen, _)| chosen);
        let others = of.and_then(|chosen| Others::for_take(self, chosen, take.tempo()));
        let Some(folder) = self.inputs.folder.as_ref().filter(|_| !needs.is_empty()) else {
            // Keep recordings on passes that have no matching audio
            // placement in the chosen part of the song.
            let of = of.map(|mut choice| {
                if let Some(pass) = others.as_ref() {
                    choice.pass = Some(pass.selected());
                }
                choice
            });
            if self.put_down(take, &HashMap::new(), of, earlier, &LanePlan::default()) {
                self.forget_tapes();
            }
            return;
        };
        let earlier = base.clone();
        let folder = folder.path().to_owned();
        let (rate, lines) = (take.tempo().sample_rate(), self.lines());
        let checked = self.checked.clone();
        let known = self.library.origins().clone();
        let (tell, told) = channel();
        let files = self.venue.files();
        thread::spawn(move || {
            // Somebody who panicked with it is no reason to lose a take.
            drop(files.as_deref().map(Mutex::lock));
            lines.iter().for_each(Line::settle);
            let mut save = move || {
                let plan = others
                    .as_ref()
                    .map(|other| other.plan(&mut needs))
                    .transpose()?
                    .unwrap_or_default();
                let mut made = make(needs.values(), &folder, rate, &checked, &known)?;
                if plan.separate() {
                    made.apart = others.as_ref().map(Others::selected);
                }
                made.lanes = plan;
                Ok(made)
            };
            let _nobody_waits = tell.send(save());
        });
        let take = take.clone();
        self.making = Some(Making {
            take,
            earlier,
            of,
            told,
        });
    }

    /// See if the files are there.
    pub(super) fn hear_making(&mut self) {
        let Some(making) = &self.making else { return };
        let made = match making.told.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("it broke off".into()),
            Ok(made) => made,
        };
        let Some(Making {
            take, earlier, of, ..
        }) = self.making.take()
        else {
            return;
        };
        self.news += 1;
        match made {
            Ok(mut made) => {
                let previous = self.library.origins().clone();
                self.library.came_from(made.files.clone());
                let of = of.map(|mut choice| {
                    choice.pass = choice.pass.or(made.apart);
                    choice
                });
                if self.put_down(&take, &made.recorded, of, Some(&earlier), &made.lanes) {
                    made.files.clear();
                    self.problems.forget_of(About::Recording, "capture");
                } else {
                    for hash in made.files.keys() {
                        self.library.forget_origin(hash);
                    }
                    self.library.came_from(previous);
                }
            }
            Err(why) => {
                let words = format!("The recording can't be captured: {why}");
                self.problems.say_of(About::Recording, "capture", words);
            }
        }
        self.forget_tapes();
    }

    /// Whether a take is on its way into the song.
    #[must_use]
    pub fn is_capturing(&self) -> bool {
        self.making.is_some() || self.queued_capture().is_some()
    }
}

fn make<'a>(
    needs: impl Iterator<Item = &'a Need>,
    folder: &Path,
    rate: u32,
    checked: &Checked,
    known: &BTreeMap<String, PathBuf>,
) -> Result<Made, String> {
    let mut made = Made::default();
    let capture = Id::new();
    for need in needs {
        let tape = Tape::open(&need.path).map_err(|error| error.to_string())?;
        // A running tape may be captured again. Undo still needs the earlier part.
        let file = folder.join(format!("{}.wav", Id::new()));
        let about = tape.make(need.part, rate, &file);
        let about = about.map_err(|error| error.to_string())?;
        // Whoever saves the song doesn't have to read it again then.
        let hash = checked.hash_of(&file).map_err(|error| {
            let _it_stays = std::fs::remove_file(&file);
            error.to_string()
        })?;
        let shape = (rate, about.frames, about.channels);
        let mut sound = Sound::new(Path::new(&need.name), hash.clone(), shape);
        sound.lost = in_file(&tape, &about, rate);
        let first = about.first;
        sound.recorded = Some((capture, first));
        made.recorded.insert(need.tape, Recorded { sound, first });
        let saved = known.get(&hash).is_some_and(|path| {
            path.parent() == Some(folder) && checked.hash_of(path).as_ref().ok() == Some(&hash)
        });
        if saved || made.files.contains_key(&hash) {
            let _it_stays = std::fs::remove_file(&file);
        } else {
            made.files.insert(hash, file);
        }
    }
    Ok(made)
}
