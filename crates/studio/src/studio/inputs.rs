//! Inputs that tracks listen to, and what is recorded of them.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use headless::{Callback, Frame, Monitor};
use project::Id;
use tape::{Line, Loudest, Recorder, State, Tape, Track};

use super::Studio;
use crate::{Input, Listener, along::Recording, format, problems::About, show::Ask};

/// What a track listens to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub input: Input,
    /// Its first channel, and whether the one after it is the other side.
    pub first: u16,
    pub is_stereo: bool,
}

impl Choice {
    /// Everything that one can listen to on some inputs: each channel, and each pair of
    /// them that begins with an odd one.
    #[must_use]
    pub fn of(inputs: &[Input]) -> Vec<Self> {
        let of = |input: &Input| {
            let choice = |first, is_stereo| Self {
                input: input.clone(),
                first,
                is_stereo,
            };
            let single = (0..input.channels).map(move |first| (first, false));
            let pairs = (0..input.channels / 2).map(|pair| (pair * 2, true));
            let all = single.chain(pairs).collect::<Vec<_>>();
            all.into_iter()
                .map(move |(first, is_stereo)| choice(first, is_stereo))
                .collect::<Vec<_>>()
        };
        inputs.iter().flat_map(of).collect()
    }

    /// `Scarlett 1`, or `Scarlett 1 and 2`. One that has nothing else is only `Scarlett`.
    #[must_use]
    pub fn name(&self) -> String {
        let (name, first) = (&self.input.name, self.first + 1);
        match (self.input.channels, self.is_stereo) {
            (1, _) => name.clone(),
            (_, true) => format!("{name} {first} and {}", first + 1),
            (_, false) => format!("{name} {first}"),
        }
    }
}

/// An input that some track listens to.
#[derive(Debug)]
struct Open {
    name: String,
    listener: Listener,
    /// Once it is open.
    recorder: Option<(Recorder, Arc<Loudest>)>,
    live: Option<tape::Live>,
    /// The peaks of this input since the studio last looked.
    levels: Vec<f32>,
    /// What was last said about it.
    said: State,
}

/// Everything about inputs and recordings.
#[derive(Debug, Default)]
pub(super) struct Inputs {
    /// By the id of the track. It can be gone, and come back.
    chosen: BTreeMap<u64, Choice>,
    /// Undo can bring a track back. Keep what was asked for apart from
    /// what has an open input right now.
    monitored: BTreeSet<u64>,
    /// Each track can read its own meter, even on the same channel.
    peaks: BTreeMap<u64, Frame>,
    pub(super) monitors: BTreeMap<u64, Monitor>,
    pub(super) callback: Arc<Callback>,
    /// By the id of the input.
    open: BTreeMap<String, Open>,
    /// What is being recorded for each track.
    on: BTreeMap<u64, u64>,
    /// Every tape that somebody could still want, by its number.
    pub(super) tapes: BTreeMap<u64, PathBuf>,
    pub(super) folder: Option<Folder>,
    /// An earlier writer may still be about to open its first file.
    /// Keep that directory alive, without inheriting the right to retire its files.
    earlier: Option<Folder>,
    /// To remove after the keeper replaces the last copy that might need them.
    pub(super) retired: Vec<PathBuf>,
}

/// Where recordings are until they are in a song that is saved.
#[derive(Debug)]
pub(super) enum Folder {
    /// Beside the unsaved work, which outlives the program.
    Kept(PathBuf),
    /// A studio that started without a vault owns this private folder.
    /// Once recovery starts the record can still need what was made here.
    Temporary {
        original: PathBuf,
        vault: Option<PathBuf>,
    },
}

impl Folder {
    pub(super) fn path(&self) -> &Path {
        match self {
            Self::Kept(path) => path,
            Self::Temporary { original, vault } => vault.as_deref().unwrap_or(original),
        }
    }

    /// Only the exact names we create in our own folders can be retired.
    pub(super) fn owns(&self, path: &Path, name: &str) -> bool {
        self.path().join(name) == path
            || matches!(self, Self::Temporary { original, .. } if original.join(name) == path)
    }

    pub(super) fn passing() -> Option<Self> {
        let path = std::env::temp_dir().join(format!("living-signal-{}", Id::new()));
        let mut builder = fs::DirBuilder::new();
        // One that is there already isn't ours.
        builder.recursive(false);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path).ok()?;
        Some(Self::Temporary {
            original: path,
            vault: None,
        })
    }
}

impl Inputs {
    /// A second vault can share files with the previous record. Only
    /// the first one takes ownership of the temporary folder.
    pub(super) fn keep_in(&mut self, folder: &Path) {
        if let Some(Folder::Temporary { vault, .. }) = &mut self.folder
            && vault.is_none()
        {
            *vault = Some(folder.to_owned());
        } else {
            let prior = self.folder.replace(Folder::Kept(folder.to_owned()));
            if matches!(prior, Some(Folder::Temporary { .. })) {
                self.earlier = prior;
            }
        }
    }

    /// The recordings of a program that has stopped.
    pub(super) fn recover(&mut self, tapes: BTreeMap<u64, PathBuf>) {
        self.forget_choices();
        // A missing file must stop Capture. It may come back.
        self.tapes.extend(tapes);
    }

    /// Nobody listens to anything any more.
    pub(super) fn forget_choices(&mut self) {
        self.close_streams();
        self.chosen.clear();
        self.monitored.clear();
    }

    pub(super) fn close_streams(&mut self) {
        self.release_monitors();
        self.peaks.clear();
        self.open.clear();
        self.on.clear();
    }

    pub(super) fn is_opening(&self) -> bool {
        self.open.values().any(|input| input.recorder.is_none())
    }

    fn recorders(&self) -> impl Iterator<Item = &Recorder> {
        let open = self.open.values();
        open.filter_map(|open| Some(&open.recorder.as_ref()?.0))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        if let Self::Temporary { original, vault } = self {
            let _it_stays = if vault.is_some() {
                // Only if empty. Even a closed studio can need these files again.
                fs::remove_dir(original)
            } else {
                fs::remove_dir_all(original)
            };
        }
    }
}

impl Studio {
    /// Everything that a track could listen to now.
    #[must_use]
    pub fn choices(&self) -> Vec<Choice> {
        Choice::of(&self.venue.inputs())
    }

    /// What a track listens to.
    #[must_use]
    pub fn listens_to(&self, track: usize) -> Option<&Choice> {
        let track = self.project().tracks.get(track)?;
        self.inputs.chosen.get(&track.id.get())
    }

    /// The loudest that the input of a track has been since the last time this was asked.
    /// `None` if it has none, or it isn't open yet.
    pub fn take_input_level(&mut self, track: usize) -> Option<Frame> {
        let id = self.project().tracks.get(track)?.id.get();
        self.inputs.peaks.get_mut(&id).map(std::mem::take)
    }

    /// Whether anything listens, or is about to.
    #[must_use]
    pub fn is_listening(&self) -> bool {
        !self.inputs.open.is_empty()
    }

    /// Whether what comes in for a track is being recorded.
    #[must_use]
    pub fn is_recorded(&self, track: usize) -> bool {
        let track = self.project().tracks.get(track);
        track.is_some_and(|track| self.inputs.on.contains_key(&track.id.get()))
    }

    /// The song has stopped, but some of what was played may still be coming in.
    #[must_use]
    pub fn finishing_recording(&self) -> bool {
        !self.is_playing() && self.inputs.recorders().any(Recorder::is_writing)
    }

    /// For how many seconds something has been recorded, while it is.
    #[must_use]
    pub fn recording(&self) -> Option<f64> {
        if self.inputs.on.is_empty() {
            return None;
        }
        let open = self.inputs.open.values();
        open.filter_map(|open| open.said.seconds).reduce(f64::max)
    }

    /// Have a track listen to something else, or to nothing.
    pub(super) fn choose_input(&mut self, track: usize, choice: Option<Choice>) {
        let Some(id) = self.project().tracks.get(track).map(|track| track.id.get()) else {
            return;
        };
        if self.inputs.chosen.get(&id) == choice.as_ref() {
            return;
        }
        self.end_recording(id);
        self.inputs.monitored.remove(&id);
        self.inputs.peaks.remove(&id);
        match choice {
            Some(choice) => self.inputs.chosen.insert(id, choice),
            None => self.inputs.chosen.remove(&id),
        };
        self.open_inputs();
    }

    /// The choices of the tracks that there are, with their ids.
    fn chosen(&self) -> Vec<(u64, Choice)> {
        let tracks = self.project().tracks.iter().map(|track| track.id.get());
        let chosen = |id| Some((id, self.inputs.chosen.get(&id)?.clone()));
        tracks.filter_map(chosen).collect()
    }

    /// Keep up with what is chosen. Tracks can go, and come back with an undo.
    pub(super) fn tend_inputs(&mut self) {
        if !self.inputs.chosen.is_empty() || !self.inputs.open.is_empty() {
            self.open_inputs();
        }
    }

    /// For whoever has to wait until everything is on the disk.
    pub(super) fn lines(&self) -> Vec<Line> {
        self.inputs.recorders().map(Recorder::line).collect()
    }

    /// Open what somebody wants, and close what nobody does.
    pub(super) fn open_inputs(&mut self) {
        let chosen = self.chosen();
        let is_wanted = |id: &String| chosen.iter().any(|(_, choice)| choice.input.id == *id);
        self.inputs.open.retain(|id, _| is_wanted(id));
        for (_, choice) in &chosen {
            let Input { id, name, .. } = &choice.input;
            if !self.inputs.open.contains_key(id) {
                let open = Open {
                    name: name.clone(),
                    listener: self.venue.listen(id),
                    recorder: None,
                    live: None,
                    levels: vec![],
                    said: State::default(),
                };
                self.inputs.open.insert(id.clone(), open);
            }
        }
        self.hear_inputs(&chosen);
    }

    /// See what the inputs have to say.
    fn hear_inputs(&mut self, chosen: &[(u64, Choice)]) {
        let room = self.venue.room();
        let (mut has_opened, mut failed) = (false, vec![]);
        for (id, open) in &mut self.inputs.open {
            match open.listener.news() {
                Some(Ok(inlet)) => {
                    open.live = Some(inlet.live());
                    let loudest = inlet.loudest();
                    open.recorder = Some((Recorder::new(inlet, room), loudest));
                    has_opened = true;
                }
                Some(Err(why)) => {
                    failed.push((id.clone(), format!("{} stopped: {why}", open.name)));
                }
                None => {}
            }
            let Some((recorder, loudest)) = &open.recorder else {
                continue;
            };
            open.levels = loudest.take();
            let state = recorder.state();
            if let Some((which, words)) = about(&open.said, &state, recorder.rate()) {
                self.problems.say_of(About::Recording, which, words);
                self.news += 1;
            }
            open.said = state;
        }
        for (input, why) in failed {
            let listens = |(_, choice): &&(u64, Choice)| choice.input.id == input;
            for (track, _) in chosen.iter().filter(listens) {
                self.end_recording(*track);
                self.inputs.monitored.remove(track);
                self.inputs.peaks.remove(track);
                self.inputs.chosen.remove(track);
            }
            self.inputs.open.remove(&input);
            self.problems.say_of(About::Recording, &input, why);
            self.news += 1;
        }
        for (track, choice) in chosen {
            let Some(open) = self.inputs.open.get(&choice.input.id) else {
                continue;
            };
            if open.recorder.is_none() {
                continue;
            }
            let peak = self.inputs.peaks.entry(*track).or_default();
            let first = usize::from(choice.first);
            let right = first + usize::from(choice.is_stereo);
            for (side, channel) in peak.iter_mut().zip([first, right]) {
                *side = side.max(open.levels.get(channel).copied().unwrap_or_default());
            }
        }
        self.news += u64::from(has_opened);
        self.record();
        self.hear_monitors();
    }

    /// Record every track that listens to something, if the song plays.
    pub(super) fn record(&mut self) {
        let chosen = self.chosen();
        if !self.is_playing() || chosen.is_empty() {
            return;
        }
        if self.inputs.folder.is_none() {
            self.inputs.folder = Folder::passing();
        }
        let mut has_begun = false;
        for (track, choice) in chosen {
            let open = self.inputs.open.get(&choice.input.id);
            let (Some((recorder, _)), Some(folder)) = (
                open.and_then(|open| open.recorder.as_ref()),
                &self.inputs.folder,
            ) else {
                continue;
            };
            if self.inputs.on.contains_key(&track) {
                continue;
            }
            let sound = Id::new();
            let path = folder.path().join(format!("{sound}.tape"));
            recorder.start(Track {
                path: path.clone(),
                first: choice.first,
                is_stereo: choice.is_stereo,
            });
            let line = recorder.line();
            has_begun = true;
            self.inputs.on.insert(track, sound.get());
            self.inputs.tapes.insert(sound.get(), path);
            let sound = sound.get();
            self.ask(Ask::Record(Recording { track, sound, line }));
        }
        if has_begun {
            self.news += 1;
            self.tell_tapes();
        }
    }

    /// End the tape while the show still knows which track it belongs to.
    /// Undo keeps the input choice and starts a new tape, even if another
    /// track kept the same recorder open.
    pub(super) fn stop_removed_inputs(&mut self, next: &project::Project) {
        if self.inputs.on.is_empty() {
            return;
        }
        let mut gone: BTreeSet<_> = self.inputs.on.keys().copied().collect();
        for track in &next.tracks {
            gone.remove(&track.id.get());
            if gone.is_empty() {
                return;
            }
        }
        for id in gone {
            self.end_recording(id);
            self.inputs.peaks.remove(&id);
        }
    }

    /// Nothing more is recorded for a track.
    fn end_recording(&mut self, track: u64) {
        let Some(sound) = self.inputs.on.remove(&track) else {
            return;
        };
        self.ask(Ask::EndRecording(track));
        if let Some(path) = self.inputs.tapes.get(&sound) {
            self.inputs
                .recorders()
                .for_each(|recorder| recorder.end(path));
        }
    }

    /// The song has stopped, and soon there is nothing more to record.
    pub(super) fn wind_down(&mut self) {
        self.inputs.on.clear();
        self.inputs.recorders().for_each(Recorder::stop);
    }

    /// Another run is about to begin. A tape goes on for a moment after its own run, and a
    /// recorder tells all of its tapes what is heard. The older ones must not hear of this
    /// run, or their takes would get its sound.
    pub(super) fn end_tapes(&self) {
        for recorder in self.inputs.recorders() {
            self.inputs
                .tapes
                .values()
                .for_each(|path| recorder.end(path));
        }
    }

    /// Delete the tapes that no take has any more.
    pub(super) fn forget_tapes(&mut self) {
        // The show can still need a closed tape after a live Capture.
        // Until the final take arrives, any tape could be its last copy.
        if self.is_playing()
            || self.takes.failed.is_some()
            || !self.cutting.is_empty()
            || self.on.as_ref().is_some_and(|line| line.stopping.is_some())
        {
            return;
        }
        let is_wanted = |tape: &u64| {
            let on = self.inputs.on.values().any(|on| on == tape);
            on || self.takes.has_tape(*tape)
                || self.making.as_ref().is_some_and(|making| {
                    let mut cuts = making.take.clips().iter().flat_map(model::Clip::cuts);
                    cuts.any(|cut| cut.sound == *tape)
                })
        };
        let all = self.inputs.tapes.keys().copied();
        let gone: Vec<_> = all.filter(|tape| !is_wanted(tape)).collect();
        for tape in &gone {
            let Some(path) = self.inputs.tapes.remove(tape) else {
                continue;
            };
            for recorder in self.inputs.recorders() {
                recorder.end(&path);
                recorder.settle();
            }
            let folder = self.inputs.folder.as_ref();
            if folder.is_some_and(|dir| dir.owns(&path, &format!("{tape:016x}.tape"))) {
                if self.keeper.is_some() {
                    self.inputs.retired.push(path);
                } else {
                    let _it_stays = Tape::forget(&path);
                }
            }
        }
        if !gone.is_empty() {
            self.tell_tapes();
        }
    }
}

/// What there is to say about a recording that wasn't so before.
fn about(before: &State, now: &State, rate: u32) -> Option<(&'static str, String)> {
    if let Some(why) = &now.problem {
        let is_new = before.problem.as_ref() != Some(why);
        let words = format!("The recording has stopped: {why}");
        return is_new.then_some(("stopped", words));
    }
    if let Some(seconds) = now.room.filter(|_| before.room.is_none()) {
        let minutes = (seconds / 60).max(1);
        let words = if minutes == 1 { "minute" } else { "minutes" };
        let words =
            format!("The disk is nearly full. There is room to record for {minutes} {words}");
        return Some(("room", words));
    }
    // It is only known how much once a recording is over, and the next one can be on by now.
    let lost = now.lost_until_now.saturating_sub(before.lost_until_now);
    (lost > 0).then(|| {
        let long = format::duration(lost, rate);
        let places = match now.places_until_now.saturating_sub(before.places_until_now) {
            0 | 1 => String::new(),
            places => format!(", in {places} places"),
        };
        let words = format!("{long} of the recording never arrived{places}. It is silent there");
        ("lost", words)
    })
}

impl Inputs {
    pub(super) fn end_monitors(&mut self) {
        self.monitored.clear();
        self.release_monitors();
    }

    fn release_monitors(&mut self) {
        for monitor in self.monitors.values() {
            monitor.stop();
        }
        self.monitors.clear();
        self.callback = Arc::default();
    }
}

impl Studio {
    /// Whether the track has asked to hear its input through its devices.
    #[must_use]
    pub fn is_monitoring(&self, track: usize) -> bool {
        self.project()
            .tracks
            .get(track)
            .is_some_and(|track| self.inputs.monitored.contains(&track.id.get()))
    }

    /// From arrival to playback in milliseconds, once the two clocks are known.
    /// Name a device if it takes at least a quarter of that time.
    #[must_use]
    pub fn monitor_delay(&self, track: usize) -> Option<(f64, Option<String>)> {
        let id = self.project().tracks.get(track)?.id.get();
        let monitor = self.inputs.monitors.get(&id)?;
        let ms = 1000.0 / f64::from(self.sample_rate());
        let input = monitor.delay()?;
        let (frames, longest) = monitor.path();
        let total = input + f64::from(frames) * ms;
        let part = longest.filter(|(_, count)| f64::from(*count) * ms >= total / 4.0);
        Some((total, part.map(|(name, _)| name)))
    }

    pub(super) fn monitor(&mut self, track: usize, on: bool) {
        if self.listens_to(track).is_none() || self.is_monitoring(track) == on {
            return;
        }
        if on && !self.open_up(true) {
            return;
        }
        let Some(track) = self.project().tracks.get(track) else {
            return;
        };
        let id = track.id.get();
        if on {
            self.inputs.monitored.insert(id);
        } else {
            self.inputs.monitored.remove(&id);
        }
        self.hear_monitors();
    }

    fn hear_monitors(&mut self) {
        if self.inputs.monitored.is_empty() && self.inputs.monitors.is_empty() {
            return;
        }
        let before = self.inputs.monitors.len();
        let rate = self.sample_rate();
        let inputs = &mut self.inputs;
        let tracks = &self.history.now().tracks;
        inputs.monitors.retain(|id, monitor| {
            let track = tracks.iter().find(|track| track.id.get() == *id);
            if monitor.tripped() && inputs.monitored.remove(id) {
                let name = track.map_or("Track", |track| track.name.as_str());
                let why = format!(
                    "{name} · Monitor turned off because of possible feedback. Try headphones."
                );
                self.problems.say_of(About::Playing, &id.to_string(), why);
                self.news += 1;
            }
            if track.is_some() && inputs.monitored.contains(id) {
                return true;
            }
            monitor.stop();
            false
        });
        let mut added = vec![];
        for track in tracks {
            let id = track.id.get();
            if !inputs.monitored.contains(&id) || inputs.monitors.contains_key(&id) {
                continue;
            }
            let Some(choice) = inputs.chosen.get(&id) else {
                continue;
            };
            let Some(live) = inputs
                .open
                .get(&choice.input.id)
                .and_then(|open| open.live.as_ref())
            else {
                continue;
            };
            let monitor = Monitor::new(
                live.clone(),
                choice.first,
                choice.is_stereo,
                rate,
                Arc::clone(&inputs.callback),
            );
            inputs.monitors.insert(id, monitor);
            added.push(id);
        }
        if (before != inputs.monitors.len() || !added.is_empty())
            && let Err(why) = self.replace_devices()
        {
            for id in added {
                self.inputs.monitored.remove(&id);
                self.inputs.monitors.remove(&id);
            }
            self.problems.say(About::Playing, why);
            self.news += 1;
        }
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod media;
