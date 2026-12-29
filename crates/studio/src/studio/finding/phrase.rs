//! A dry listen to the same phrase on a pass or in the comp. Use
//! ordinary playback on a worker. The audio thread gets one bounded
//! excerpt, just as it does when auditioning a file.

use std::{
    collections::HashMap,
    sync::atomic::{AtomicBool, Ordering::Relaxed},
};

use headless::{Frame, Session, Setup, build_for};
use project::{Clip, Cut, Exact, Id, Placement, Project, Reading, TakeLanes, Track};
use timing::Quarters;

use super::{Finder, Studio, Task, read};
use crate::library::{Offline, all_of};

const RANGE: &str = "Choose a recorded phrase inside the clip";
const CANCELLED: &str = "Audition stopped";

/// The interval belongs to the clip. Its origin belongs to the song.
/// With no pass number, listen to the committed comp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AuditionPhrase {
    pub clip: Id,
    pub origin: Quarters,
    pub start: Quarters,
    pub end: Quarters,
    pub pass: Option<u64>,
}

pub(super) struct Listening {
    choice: AuditionPhrase,
    preparing: Option<Task<Box<[Frame]>>>,
    length: usize,
}

impl Finder {
    pub(super) fn hearing(&self) -> bool {
        self.phrase.as_ref().is_some_and(|p| p.preparing.is_some())
    }

    pub(super) fn hear_phrase(&mut self) -> bool {
        let Some(listen) = &mut self.phrase else {
            return false;
        };
        let Some(ready) = listen.preparing.as_mut().and_then(Task::ready) else {
            return false;
        };
        listen.preparing = None;
        match ready {
            Ok(frames) => {
                if let Some(output) = &mut self.output {
                    listen.length = frames.len();
                    output.begin(frames);
                }
            }
            Err(why) => self.problem = Some(why),
        }
        true
    }

    pub(in crate::studio) fn leave_phrase(&mut self) {
        if self.phrase.is_some() {
            self.stop();
        }
    }
}

impl Studio {
    pub(in crate::studio) fn hear_phrase(&mut self, choice: AuditionPhrase) {
        self.finder.leave_sample();
        self.finder.problem = None;
        self.finder.last = None;
        self.finder.recent = None;
        if let Err(why) = self.prepare_phrase(choice) {
            self.finder.problem = Some(why);
        }
        self.news += 1;
    }

    fn prepare_phrase(&mut self, choice: AuditionPhrase) -> Result<(), String> {
        let project = choice.dry(self.project())?;
        let library = self.library.offline(&project, self.path.as_deref());
        if !self.open_up(true) {
            return Err("Audio output could not change rate".into());
        }
        if let Some(line) = &mut self.on {
            line.is_wanted = true;
        }
        let rate = self.sample_rate();
        let task = Task::start(&mut self.finder.reading, "Hear phrase", move |stop| {
            choice.render(&project, &library, rate, stop)
        })?;
        self.finder.phrase = Some(Listening {
            choice,
            preparing: Some(task),
            length: 0,
        });
        Ok(())
    }

    /// Which comparison is being prepared or heard.
    #[must_use]
    pub fn auditioning_phrase(&self) -> Option<AuditionPhrase> {
        let choice = self.finder.phrase.as_ref()?.choice;
        (self.finder.hearing() || self.phrase_progress().is_some()).then_some(choice)
    }

    /// Number of frames heard and length of this excerpt.
    #[must_use]
    pub fn phrase_progress(&self) -> Option<(usize, usize)> {
        let length = self.finder.phrase.as_ref()?.length;
        if length == 0 {
            return None;
        }
        Some((self.finder.output.as_ref()?.through()?, length))
    }
}

impl AuditionPhrase {
    fn dry(self, song: &Project) -> Result<Project, &'static str> {
        let (group, _) = song.take_lanes(self.clip).ok_or(RANGE)?;
        if self.start < Quarters::ZERO || self.start >= self.end || self.end > group.length {
            return Err(RANGE);
        }
        let mut dry = Project {
            speed: song.speed,
            tempos: song.tempos.clone(),
            meters: song.meters.clone(),
            sounds: song.sounds.clone(),
            maps: song.maps.clone(),
            ..Project::default()
        };
        let at = self.origin.max(Quarters::ZERO);
        let offset = at.minus(self.origin).map_err(|_| RANGE)?;
        if offset > self.start {
            return Err(RANGE);
        }
        let length = self.end.minus(offset).map_err(|_| RANGE)?;
        let clips: HashMap<_, _> = song.clips.iter().map(|clip| (clip.id, clip)).collect();
        for member in &group.members {
            let clip = u32::try_from(dry.clips.len()).map_err(|_| RANGE)?;
            let source = clips.get(&member.clip).ok_or(RANGE)?;
            let sounds = self.cuts(member, source)?;
            dry.clips.push(Clip {
                length: source.length,
                sounds,
                ..Clip::default()
            });
            dry.tracks.push(Track {
                placements: vec![Placement {
                    clip,
                    at,
                    length,
                    offset,
                    ..Placement::default()
                }],
                ..Track::default()
            });
        }
        Ok(dry)
    }

    fn cuts(self, member: &TakeLanes, source: &Clip) -> Result<Vec<Cut>, &'static str> {
        if let Some(pass) = self.pass {
            let lane = member.pass(pass).ok_or(RANGE)?;
            if self.start < lane.at || self.end > lane.end {
                return Err(RANGE);
            }
            let mut reading = Reading::new(lane.sound, lane.from);
            reading.to = Some(Exact::whole(lane.to));
            return Ok(vec![Cut {
                at: lane.at,
                reading,
                ..Cut::default()
            }]);
        }
        let cuts = &source.sounds;
        let first = cuts
            .partition_point(|c| c.at <= self.start)
            .checked_sub(1)
            .ok_or(RANGE)?;
        let past = cuts.partition_point(|c| c.at < self.end);
        Ok(cuts[first..past].to_vec())
    }

    fn render(
        self,
        project: &Project,
        library: &Offline,
        rate: u32,
        stop: &AtomicBool,
    ) -> Result<Box<[Frame]>, String> {
        let from = self.origin.plus(self.start).map_err(|_| RANGE)?;
        let until = self.origin.plus(self.end).map_err(|_| RANGE)?;
        let song = project.song(rate).map_err(|error| error.to_string())?;
        let at = |beat| {
            song.tempo()
                .frame_at(beat)
                .map(timing::ProjectFrame::get)
                .map_err(|_| RANGE)
        };
        let length =
            usize::try_from(at(until)?.checked_sub(at(from)?).ok_or(RANGE)?).map_err(|_| RANGE)?;
        let limit = read::LIMIT.min((rate as usize).saturating_mul(10));
        let length = length.min(limit);
        if length == 0 {
            return Err(RANGE.into());
        }
        let (sounds, missing) = all_of(project, rate, library);
        if let Some(why) = missing.into_iter().next() {
            return Err(why);
        }
        if stop.load(Relaxed) {
            return Err(CANCELLED.into());
        }
        let find = |id| sounds.get(&id).cloned();
        let rig = build_for(project, rate, None, (&|_, _| None, &find))
            .map_err(|_| RANGE)?
            .rig;
        let setup = Setup {
            from,
            ..Setup::default()
        };
        let mut player = Session::new(song, rig, setup).map_err(|error| error.to_string())?;
        let delay = player.wait().get() as usize;
        let mut left = length.checked_add(delay).ok_or(RANGE)?;
        while left > 0 {
            if stop.load(Relaxed) {
                return Err(CANCELLED.into());
            }
            let block = u32::try_from(left.min(1024)).map_err(|_| RANGE)?;
            player.render(block).map_err(|error| error.to_string())?;
            left -= block as usize;
            if let Some(why) = sounds.values().find_map(sound::Sound::trouble) {
                return Err(why.to_string());
            }
        }
        let mut heard = player.heard();
        let mut excerpt = heard.split_off(delay).into_boxed_slice();
        read::level(&mut excerpt, true, true)?;
        Ok(excerpt)
    }
}
