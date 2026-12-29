//! Changes of the song, and what a running show has to know of them.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use headless::keeps_beats;
use model::{Scene, Song};
use project::{Does, Edit, History, Id, List, Mapping, Project, Recorded, Row, Track, What};

use super::{Command, Studio, built, passes::Chosen};
use crate::{
    Now,
    problems::About,
    show::{Ask, Edited, Gesture, OnTrack, TEMPO},
    takes::Held,
};

/// How long a knob rests before turning it again is something new to undo.
const REST: Duration = Duration::from_secs(1);

impl Studio {
    pub(super) fn apply(&mut self, edit: &Edit) {
        let mut project = self.project().clone();
        if let Err(why) = project.try_apply(edit) {
            self.problems.say_of(About::Editing, "connections", why);
            return;
        }
        if matches!(edit, Edit::Windows(_) | Edit::Anchors(_)) {
            if let Err(why) = self.prepare_speeds(&project) {
                self.problems.say_of(About::Editing, "speed", why);
                return;
            }
            self.problems.forget_of(About::Editing, "speed");
        }
        let called = self.project().called(edit);
        let mut next = self.next;
        let memories = project.plug_in(&mut next);
        self.accept(&project.clone(), |studio| {
            // Keep the assignment with the edit. A refused edit gets
            // neither, and the first request already has the state.
            studio.next = next;
            studio.memories.extend(memories);
            studio.history.edit(called, |now| *now = project);
        });
    }

    pub(super) fn press(&mut self, does: Does) {
        let project = self.project();
        let edit = match does {
            Does::Mute(which) => {
                let which = which.map(|on| on as usize);
                let Some(strip) = project.track_or_master(which) else {
                    return;
                };
                if let Some(lane) = project.lane_on(strip.id, What::MUTED) {
                    return self.perform(Gesture::Switch(lane));
                }
                Edit::set(strip.id, What::MUTED, !strip.mix.muted)
            }
            Does::Solo(track) => {
                let track = track as usize;
                let Some(on) = project.tracks.get(track).map(|track| !track.mix.soloed) else {
                    return;
                };
                Edit::Solo { track, on }
            }
            Does::Volume(_) | Does::Pan(_) => return,
            other => return self.obey(other.into()),
        };
        self.obey(Command::Edit(edit));
    }

    /// A knob on a fader. It takes hold once it passes where the fader is, and
    /// what it does until it rests is one step to undo.
    pub(super) fn turn(&mut self, does: Does, moved: crate::controller::Movement) {
        let project = self.project();
        let pan = matches!(does, Does::Pan(_));
        if let Some(control) = crate::controller::on_mixer(project, does) {
            let now = self.control_value(control);
            if let Some(value) = now.and_then(|at| moved.reaches(pan, at)) {
                if self.is_playing() {
                    self.perform(Gesture::Turn { control, value });
                } else if let Some(edit) = self.turned_at_rest(control, value) {
                    self.go_on(does, &edit);
                }
            }
            return;
        }
        let which = match does {
            Does::Volume(which) | Does::Pan(which) => which,
            Does::Turn(control) => {
                let (control, share) = (control as usize, f64::from(moved.value) / 127.0);
                let value = self.knob(control).at(share);
                if let Some(edit) = self.turned_at_rest(control, value) {
                    self.go_on(does, &edit);
                }
                return;
            }
            _ => return,
        };
        let Some(strip) = project.track_or_master(which.map(|on| on as usize)) else {
            return;
        };
        let (at, what) = if pan {
            (strip.mix.pan, What::PAN)
        } else {
            (strip.mix.volume, What::VOLUME)
        };
        if let Some(value) = moved.reaches(pan, f64::from(at)) {
            self.go_on(does, &Edit::set(strip.id, what, value));
        }
    }

    /// Make an edit for a knob. What it does until it rests is one step to undo.
    fn go_on(&mut self, does: Does, edit: &Edit) {
        let mut next = self.project().clone();
        next.apply(edit);
        if next == *self.project() {
            return;
        }
        let goes_on = self.turned.take().is_some_and(|(last, when, edits)| {
            last == does && when.elapsed() < REST && edits == self.edits
        });
        let called = self.project().called(edit);
        let before = self.edits;
        self.change(&next.clone(), |history| {
            if goes_on {
                history.go_on(|now| *now = next);
            } else {
                history.edit(called, |now| *now = next);
            }
        });
        if self.edits != before {
            self.turned = Some((does, Instant::now(), self.edits));
        }
    }

    /// One pad does one thing, and one thing has one pad.
    pub(super) fn map(&mut self, new: Mapping) {
        self.edit("Map", |project| project.learn(new));
    }

    pub(super) fn put_down(
        &mut self,
        take: &Song,
        recorded: &HashMap<u64, Recorded>,
        of: Option<Chosen>,
        earlier: Option<&Project>,
        lanes: &project::LanePlan,
    ) -> bool {
        let now = self.project();
        let base = earlier.or(self.take_base.as_deref()).unwrap_or(now);
        let captured = match now
            .capture_from(base, take, recorded)
            .and_then(|mut project| {
                lanes.install(&mut project, recorded)?;
                Ok(project)
            }) {
            Ok(song) => song,
            Err(problem) => {
                self.problems.say_of(About::Recording, "capture", problem);
                return false;
            }
        };
        let before = self.edits;
        self.edit("Capture", |project| *project = captured);
        if self.edits == before {
            return false;
        }
        // Commit the song and the end of its take together. A take still
        // being played can have moved on while its files were being made.
        self.problems.forget_of(About::Recording, "capture");
        if let Some(chosen) = of {
            self.is_captured(chosen, recorded);
        }
        self.guard();
        true
    }

    /// Make one edit, if it can be made now.
    pub(super) fn edit(&mut self, name: &str, edit: impl FnOnce(&mut Project)) {
        let mut next = self.project().clone();
        edit(&mut next);
        self.change(&next.clone(), |history| {
            history.edit(name, |project| *project = next);
        });
    }

    /// Take a step that leads to `next`, and play on from there.
    pub(super) fn change(&mut self, next: &Project, step: impl FnOnce(&mut History)) {
        self.accept(next, |studio| step(&mut studio.history));
    }

    /// Both versions can play on their own and still have too much
    /// selected audio together. Keep the previous recovery copy intact.
    fn for_take(&self, next: &Project) -> Result<Option<Arc<Project>>, &'static str> {
        let before = self.project();
        let mut saved = self.take_base.clone();
        // The older ones have a version of their own that they fit.
        let newest = self.takes.newest().map(|take| &take.held);
        let pending = match newest {
            Some(Held::Here(played)) => Some(&played.song),
            _ => self.making.as_ref().map(|making| &making.take),
        };
        if self.is_playing() || self.on.as_ref().is_some_and(|line| line.stopping.is_some()) {
            let earlier = saved.as_deref().unwrap_or(before);
            if next.keeps_destinations(earlier) {
                if next.keeps_sources(earlier) {
                    return Ok(None);
                }
                // Keep the current clips and slots intact. Only the take
                // can still need the missing files or their clocks.
                let mut full = next.clone();
                full.include_sources(earlier);
                return Ok(Some(Arc::new(full)));
            }
            if saved.is_none() {
                saved = Some(Arc::new(self.whole()));
            }
        } else if let Some(take) = pending {
            if next.check_take_destinations(take).is_ok() {
                saved = None;
            } else if before.check_take_destinations(take).is_ok() {
                saved = Some(Arc::new(self.whole()));
            }
        }
        if let Some(base) = &mut saved
            && (next.clips != base.clips
                || next.sounds != base.sounds
                || next.maps != base.maps
                || !base.keeps_destinations(next))
        {
            let held = Arc::make_mut(base);
            held.include_destinations(next);
            held.check_samples().map_err(
                |_| "Capture the take first. Its samples and this change need more room together.",
            )?;
        }
        Ok(saved)
    }

    fn accept(&mut self, next: &Project, step: impl FnOnce(&mut Self)) {
        let rate = self.venue.sample_rate();
        let mut edit = match self.follow(next, rate) {
            Ok(edit) => edit,
            Err(why) => {
                self.problems.say(About::Editing, why);
                return;
            }
        };
        let follows = self.at_rest(next) == self.at_rest(self.project());
        let same_devices = has_same_devices(next, self.project(), rate);
        if !same_devices && let Err(why) = self.keep_settings(next) {
            self.problems.say_of(About::Editing, "connections", why);
            return;
        }
        self.problems.forget_of(About::Editing, "connections");
        match self.for_take(next) {
            Ok(saved) => self.take_base = saved,
            Err(why) => {
                self.problems.say(About::Editing, why);
                return;
            }
        }
        if let Ask::Edit(edited) = &edit {
            // The first echo to come in decides, and later devices have as much room.
            let rig = edited.rig.as_ref();
            self.slowest = self.slowest.or(rig.and_then(|rig| rig.slowest));
        }
        let before = self.project().clone();
        let (tracks, controls) = ids(&before);
        if let Ask::Edit(edited) = &mut edit {
            edited.base.clone_from(&self.take_base);
        }
        self.stop_removed_inputs(next);
        self.finder.leave_phrase();
        step(self);
        self.keep_modes();
        self.takes.look(self.history.now());
        if (next.clips != before.clips || next.sounds != before.sounds)
            && (!next.sped_sounds().is_empty() || !before.sped_sounds().is_empty())
        {
            self.want_sounds();
        }
        // Whoever asks before the show has said something sees the same tracks.
        if let Some(now) = &mut self.now {
            *now = told_of(self.history.now(), now, (&tracks, &controls));
        }
        self.edits += 1;
        self.count_time();
        if !same_devices {
            self.describe();
        }
        let is_ready = self.on.as_ref().is_some_and(|line| line.is_ready);
        let is_told = is_ready && follows || self.is_playing();
        let edit = is_told.then_some(edit);
        let moved = |does: Does| does.moved(&before, self.history.now());
        self.controller.change(self.history.now(), edit, moved);
        let turned = self.turned.take();
        self.turned = turned.and_then(|(does, when, edits)| Some((moved(does)?, when, edits)));
        if !is_told && self.on.is_some() {
            // Only a new set of devices rests at another tempo.
            self.be_ready();
        }
    }

    /// What a running show has to know to play on with another version.
    fn follow(&self, next: &Project, rate: u32) -> Result<Ask, String> {
        let now = self.project();
        let song = next.song(rate).map_err(|error| error.to_string())?;
        if next.nudges(rate).is_err() {
            return Err("That is too far to nudge a track".into());
        }
        let mut rig = None;
        if self.is_playing() {
            let stop_first = |what| Err(format!("{what} while the song is stopped"));
            if let Some(before) = &self.pulse
                && before.tempo != *song.tempo()
            {
                // What has been played already, or is about to be, stays as it was.
                let settled = self.now.as_ref().map(|now| now.settled);
                let is_later = |place| song.tempo().agrees_until(&before.tempo, place);
                if !settled.is_some_and(is_later) {
                    return Err(TEMPO.into());
                }
                let room = self
                    .slowest
                    .filter(|_| keeps_beats(now) || keeps_beats(next));
                if room.is_some_and(|slowest| slowest > song.tempo().slowest()) {
                    return stop_first("An echo can only get longer");
                }
            }
        }
        if !has_same_devices(next, now, rate) {
            let is_broken = || built(now, rate, None, (&*self.rack, &|_| None)).is_err();
            match super::for_stage(
                next,
                rate,
                self.slowest,
                (&*self.rack, &self.library.finder(next)),
                &self.inputs.monitors,
                &|r| self.library.sample(r),
            ) {
                Ok(built) => {
                    rig = self.on.is_some().then(|| Box::new(built.rig));
                }
                // One that can't be played as it is may be on its way to being
                // mended.
                Err(_) if !self.is_playing() && is_broken() => {}
                Err(why) => return Err(why),
            }
        }
        let scenes = scenes(next);
        let pads = next.pads();
        let start = (!self.is_playing()).then_some(self.start);
        let pages = self.library.launches(next, &song, &scenes, &pads, start);
        Ok(Ask::Edit(Box::new(Edited {
            song,
            pages,
            base: None,
            scenes,
            pads,
            moved: moved(&now.scenes, &next.scenes),
            rig,
            bases: headless::Bases::of(next),
            looping: next.looping(),
            knobs: self.knobs_of(next),
            start: self.start,
        })))
    }
}

/// Whether two versions of a song play through the same devices, put together in
/// the same way. How loud they are is something else.
fn has_same_devices(a: &Project, b: &Project, rate: u32) -> bool {
    fn sources(p: &Project) -> impl Iterator<Item = (Id, &[project::Cut])> {
        p.clips
            .iter()
            .filter(|clip| !clip.sounds.is_empty())
            .map(|clip| (clip.id, clip.sounds.as_slice()))
    }
    let turns = |project: &Project| -> Vec<_> {
        let controls = project.controls.iter();
        let controls = controls.map(|on| (on.id, on.turns.clone()));
        controls.collect()
    };
    let same = |(a, b): (&Track, &Track)| {
        let ways = |track: &Track| -> Vec<(Id, u32, bool)> {
            let sends = track.sends.iter();
            let sends = sends.map(|send| (send.id, send.to, send.before_volume));
            sends.collect()
        };
        a.nudge_microseconds == b.nudge_microseconds
            && a.into == b.into
            && a.inputs == b.inputs
            && a.devices.len() == b.devices.len()
            && a.devices
                .iter()
                .zip(&b.devices)
                .all(|(a, b)| a.wired_like(b))
            && ways(a) == ways(b)
    };
    // Devices are known by the ids of their tracks.
    ids(a).0 == ids(b).0
        && a.strips().zip(b.strips()).all(same)
        && turns(a) == turns(b)
        && a.reels_by_track(rate) == b.reels_by_track(rate)
        // A queued or running launch can outlive its slot. Its clip may
        // change again while only the player knows which track has it.
        && sources(a).eq(sources(b))
}

/// The ids of the tracks and of the controls, in order.
fn ids(project: &Project) -> (Vec<u64>, Vec<u64>) {
    let tracks = project.tracks.iter().map(|track| track.id.get());
    let controls = project.controls.iter().map(|control| control.id.get());
    (tracks.collect(), controls.collect())
}

/// What is known about a version of the song with these ids, as it is for another.
pub(super) fn told_of(song: &Project, now: &Now, (tracks, controls): (&[u64], &[u64])) -> Now {
    let wanted = ids(song);
    Now {
        tracks: by_id(tracks, &now.tracks, &wanted.0, OnTrack::ARRANGED),
        controls: by_id(controls, &now.controls, &wanted.1, None),
        held: by_id(controls, &now.held, &wanted.1, false),
        ..now.clone()
    }
}

/// The same values for other ids: the ones that somebody wants, in their order.
fn by_id<T: Copy>(ids: &[u64], values: &[T], wanted: &[u64], without: T) -> Vec<T> {
    if ids == wanted {
        return values.to_vec();
    }
    let known: HashMap<_, _> = ids.iter().zip(values).collect();
    let value = |id| known.get(id).map_or(without, |value| **value);
    wanted.iter().map(value).collect()
}

/// Where each row has moved to.
pub(super) fn moved(before: &List<Row>, after: &List<Row>) -> Vec<Option<usize>> {
    let places = after.iter().enumerate();
    let places: HashMap<_, _> = places.map(|(to, row)| (row.id, to)).collect();
    let to = |row: &Row| places.get(&row.id).copied();
    before.iter().map(to).collect()
}

pub(super) fn scenes(project: &Project) -> Vec<Scene> {
    let rows = 0..project.scenes.len();
    rows.filter_map(|row| project.scene(row)).collect()
}

#[cfg(test)]
mod tests {
    use project::{Edit, Exact, Onto, Project, Sound, Track};
    use std::path::Path;

    #[test]
    fn an_edit_that_would_silence_a_sampler_on_recovery_keeps_both_versions_intact() {
        let file = Sound::new(
            Path::new("Bite.wav"),
            "ab".repeat(32),
            (48_000, 1_048_576, 2),
        );
        let track = || Track {
            devices: vec![project::Device::sampler(project::Reading::new(file.id, 0))],
            ..Track::default()
        };
        let held = Project {
            sounds: vec![file.clone()].into(),
            tracks: (0..8).map(|_| track()).collect(),
            ..Project::default()
        };
        let next = Project {
            sounds: held.sounds.clone(),
            tracks: vec![track()].into(),
            ..Project::default()
        };
        assert_eq!(next.check_samples(), Ok(()));
        assert_eq!(held.check_samples(), Ok(()));
        let mut studio =
            crate::Studio::new(Project::default(), Box::new(crate::Rehearsal::default()));
        let now = studio.project().clone();
        studio.take_base = Some(std::sync::Arc::new(held.clone()));
        studio.change(&next, |_| panic!("must never reach the undo history"));
        assert!(studio.problem().unwrap().contains("Capture the take first"));
        assert_eq!(studio.project(), &now);
        assert_eq!(studio.take_base.as_deref(), Some(&held));
    }

    #[test]
    fn a_reel_has_to_know_the_new_interval_even_when_the_file_and_track_are_the_same() {
        let mut song = Project {
            tracks: vec![Track::default()].into(),
            ..Project::default()
        };
        let sound = Sound::new(Path::new("Lead.wav"), "ac".repeat(32), (48_000, 96_000, 2));
        song.apply(&Edit::AddSound {
            sound: Box::new(sound),
            onto: Onto::At {
                track: 0,
                at: timing::Quarters::ZERO,
            },
        });
        let mut next = song.clone();
        next.clips[0].sounds[0].reading.backwards = true;
        assert!(!super::has_same_devices(&song, &next, 48_000));
        let mut faded = next.clone();
        faded.clips[0].sounds[0].reading.fade_in = Exact::new(1, 2_400).unwrap();
        assert!(!super::has_same_devices(&next, &faded, 48_000));
        let mut moved = faded.clone();
        moved.tracks[0].placements[0].at = timing::Quarters::whole(1);
        assert!(super::has_same_devices(&moved, &faded, 48_000));

        // No slot or placement remains. The player may still have a launch.
        next.tracks[0].placements.clear();
        faded.tracks[0].placements.clear();
        assert!(!super::has_same_devices(&next, &faded, 48_000));
    }
}
