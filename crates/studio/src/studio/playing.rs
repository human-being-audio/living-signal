//! Starting, stopping, and hearing from the show what has happened.

use std::{
    sync::{Arc, Mutex, PoisonError, mpsc::channel},
    time::Duration,
};

use headless::{Setup, Traces, Which};
use model::{Action, NoteEvent};
use project::{Edit, Project, TempoEdit};
use timing::{Pulse, Quarters};

use super::{
    Line, Studio,
    edits::{scenes, told_of},
    for_stage,
    passes::Chosen,
};
use crate::{
    Gesture, Show,
    controller::News,
    export::Export,
    keeper::{Keep, Keeper},
    problems::About,
    show::{Ask, Begin, End, Reply, Told, raise},
};

impl Studio {
    /// See what has happened since the last time. Call it for every frame that
    /// is drawn.
    pub fn look(&mut self) {
        if !self.has_opened && self.open_up(false) {
            self.be_ready();
        }
        self.see();
        self.look_at_refusal();
        self.guard();
    }

    fn see(&mut self) {
        self.listen();
        self.hear_library();
        self.hear_sample();
        if self.finder.tick() {
            self.news += 1;
        }
        self.tend_inputs();
        self.hear_cutting();
        self.look_for_lost();
        self.hear_making();
        self.hear_bounce();
        self.hear_rack_file();
        if self.export.as_mut().is_some_and(Export::has_moved) {
            self.news += 1;
        }
        self.go_on_saving(Duration::ZERO);
        if let Some(ended) = self.export.as_ref().and_then(Export::ended) {
            self.export = None;
            self.news += 1;
            match ended {
                Ok(Some(mut exported)) => {
                    if let Some(warning) = exported.warning.take() {
                        self.problems.say(About::Exporting, warning);
                    }
                    self.exported = Some(exported);
                }
                Ok(None) => {}
                Err(why) => {
                    let words = format!("Nothing was exported: {why}");
                    self.problems.say(About::Exporting, words);
                }
            }
        }
        let mut refused = false;
        for news in self.controller.news() {
            self.news += 1;
            match news {
                News::Learned(mapping) => self.map(mapping),
                News::Do(does) => self.obey(does.into()),
                News::Turned(does, value) => self.turn(does, value),
                News::Key(track, event, when) => {
                    // Try once for a chord. A release belongs to a stream
                    // that already heard the press.
                    let off = matches!(event, NoteEvent::Off { .. });
                    if self.on.is_some() || !(off || refused) {
                        refused = !self.key(Ask::Key(track, event, when));
                    }
                    self.controller.sent_key();
                }
            }
        }
        self.hear();
    }

    /// Hear what the show has to say.
    pub(super) fn hear(&mut self) {
        let Some(line) = &mut self.on else {
            return;
        };
        if line.retry.is_some() && self.venue.audio_health().frames > 0 {
            line.retry = None;
            self.news += 1;
        }
        let is_showing = self.rack.is_showing();
        if std::mem::replace(&mut line.is_showing, is_showing) != is_showing {
            let _over = line.asks.send(Ask::StayAwake(is_showing));
        }
        let replies = line.replies.try_iter().collect::<Vec<_>>();
        let mut told = line.told.lock().unwrap_or_else(PoisonError::into_inner);
        if self.run != 0 && told.run == self.run {
            // It can be about a version of the song with other tracks.
            let was = (&told.tracks[..], &told.controls[..]);
            let silent = &told.now.too_fast;
            let last = self.now.as_ref().map(|now| &now.too_fast);
            if !silent.is_empty() && last != Some(silent) {
                for &id in silent
                    .iter()
                    .filter(|id| last.is_none_or(|old| !old.contains(id)))
                {
                    let sound = self.history.now().sound(project::Id::numbered(id));
                    let name = sound.map_or("A recording", |file| file.name.as_str());
                    let what = format!(
                        "{name} went silent. Its anchors need more than eight recording frames per output frame."
                    );
                    self.problems
                        .say_of(About::Playing, &format!("anchors-{id}"), what);
                    self.news += 1;
                }
            }
            self.now = Some(told_of(self.history.now(), &told.now, was));
        }
        self.sounds = told.sounds;
        let levels = std::mem::take(&mut told.levels);
        self.traces.clone_from(&told.traces);
        drop(told);
        raise(&mut self.levels, levels);
        for reply in replies {
            self.news += 1;
            match reply {
                Reply::Captured(run, ran, take, complete) => {
                    // A live Capture can write what is still sounding, while
                    // the checkpoint also needs the parts waiting for Undo.
                    // The run goes on, and hands back its own take at the end.
                    let complete = complete.map_or_else(|| take.clone(), |complete| *complete);
                    let failed = complete.as_ref().err().or(take.as_ref().err()).cloned();
                    if let Some(keeper) = &self.keeper {
                        keeper.keep(Keep::Captured(run, complete, ran));
                    }
                    match (failed, take) {
                        (None, Ok(take)) => {
                            self.problems.forget_of(About::Recording, "take");
                            self.keep(&take, None);
                        }
                        (Some(why), _) | (None, Err(why)) => {
                            self.problems.say_of(About::Recording, "take", why);
                        }
                    }
                }
                Reply::Editor(turn) => self.editor_turn(turn),
                Reply::Refused(why) => self.problems.say(About::Editing, why),
                Reply::Refit => self.refit(),
                Reply::Stopped(run, left) => {
                    self.finished_take(run, left);
                    if let Some(line) = &mut self.on
                        && line.stopping == Some(run)
                    {
                        line.stopping = None;
                    }
                    self.forget_tapes();
                    // Another may have begun since.
                    if run == self.run {
                        self.rolls(0);
                    }
                }
                Reply::Ended(end) => self.ended(end),
            }
        }
        if let Some(line) = &mut self.on
            && line.stopping.is_none()
            && let Some((path, opened)) = line.opening.take()
            && self.check_open()
            && self.leave_takes()
        {
            self.switch_to(path, *opened);
        }
    }

    /// There is no sound any more.
    fn ended(&mut self, end: End) {
        let End {
            run,
            left,
            why,
            was_heard,
        } = end;
        self.finished_take(run, left);
        self.finder.disconnect();
        let line = self.on.take();
        if !was_heard && let Some(before) = line.as_ref().and_then(|line| line.retry.clone()) {
            let reason = why.unwrap_or_else(|| "The output did not start".into());
            let why = format!("{reason}. Trying {before} again");
            self.problems.say(About::Playing, why);
            self.reopen(before, None);
            return;
        }
        self.inputs.end_monitors();
        self.forget_tapes();
        let is_wanted = line.as_ref().is_some_and(|line| line.is_wanted) && !was_heard;
        let played = std::mem::take(&mut self.run);
        self.controller.plays(None);
        self.sounds = false;
        self.rolls(0);
        if let Some(why) = why.filter(|_| played != 0 || is_wanted) {
            self.problems.say(About::Playing, why);
        } else if played != run {
            // It ended before it heard that it should play.
            self.play(line.and_then(|line| line.first));
        }
    }

    /// This run is under way, or none.
    fn rolls(&mut self, run: u64) {
        self.take_limit(None);
        (self.run, self.now) = (run, None);
        if run == 0 {
            self.give_back(None);
            self.wind_down();
        }
        self.controller.rolls(run != 0);
    }

    /// Let go of the sound card. Nothing that is still said there is about this
    /// project any more.
    pub(super) fn hang_up(&mut self) {
        self.finder.disconnect();
        (self.on, self.has_opened, self.sounds) = (None, false, false);
        self.levels.clear();
        self.traces = Traces::default();
        self.controller.plays(None);
        self.rolls(0);
    }

    /// Set the speed of the tempo point that is in force where the song is.
    pub(super) fn set_speed(&mut self, speed: Quarters) {
        let point = self.project().tempo_point_at(self.position());
        let at = self.project().tempo_points()[point].at;
        self.apply(&Edit::Tempo(TempoEdit::Change { point, at, speed }));
    }

    pub(super) fn play_from(&mut self, beat: Quarters) {
        self.start = beat.max(Quarters::ZERO);
        if self.is_playing() {
            self.stop();
        }
        self.play(None);
    }

    /// Start from somewhere else the next time. Whatever is ready to be played by hand
    /// goes at the tempo of that place.
    pub(super) fn start_at(&mut self, beat: Quarters) {
        // Also where its controls are then.
        let rests = |studio: &Self| {
            let controls = studio.project().controls.iter();
            let values = controls.map(|control| studio.project().control_at(control, studio.start));
            (studio.at_rest(studio.project()), values.collect::<Vec<_>>())
        };
        let before = rests(self);
        self.start = beat.max(Quarters::ZERO);
        if !self.is_playing() {
            if self.on.is_some() && rests(self) != before {
                self.be_ready();
            } else {
                self.ready_launches();
            }
        }
    }

    pub(super) fn ready_launches(&self) {
        if self.library.has_long_files()
            && let Ok(song) = self.project().song(self.sample_rate())
        {
            self.library.launches(
                self.project(),
                &song,
                &scenes(self.project()),
                &self.project().pads(),
                Some(self.start),
            );
        }
    }

    /// How a version of the song goes while it is stopped where it would start.
    pub(super) fn at_rest(&self, project: &Project) -> Option<Pulse> {
        let pulse = project.pulse(self.sample_rate()).ok()?;
        pulse.resting_at(self.start).ok()
    }

    /// Play something by hand. A launch starts the song if it isn't playing.
    pub(super) fn perform(&mut self, gesture: Gesture) {
        let action = match gesture {
            Gesture::LaunchScene(row) => {
                let scene = self.project().scene(row);
                let mut actions = scene.into_iter().flat_map(|scene| scene.0);
                actions.find(|&action| action != Action::Leave)
            }
            Gesture::LaunchSlot { track, row } => {
                let scene = self.project().scene(row);
                scene.and_then(|scene| scene.0.get(track).copied())
            }
            _ => None,
        };
        if self.is_playing() {
            self.ask(Ask::Do(gesture));
            return;
        }
        match gesture {
            Gesture::Turn { control, value } => self.turn_at_rest(control, value),
            Gesture::Reach { control, share } => {
                self.turn_at_rest(control, self.knob(control).at(share));
            }
            Gesture::Switch(control) => {
                let now = self.control_value(control);
                self.turn_at_rest(control, self.knob(control).other_end(now));
            }
            Gesture::Hit(id) if self.project().pad_position(id).is_some() => {
                self.play(Some(gesture));
            }
            _ if action.is_some_and(|action| action != Action::Leave) => {
                self.play(Some(gesture));
            }
            _ => {}
        }
    }

    /// Start the song, with what started it if that was something to be heard.
    pub(super) fn play(&mut self, first: Option<Gesture>) {
        if self.is_playing() {
            return;
        }
        if !self.open_up(false) {
            return;
        }
        self.last_run += 1;
        let run = self.last_run;
        // Somebody may have put back what was missing. If not, it is said again.
        self.library.look_again();
        self.library.forget_gaps();
        match self.begin(run) {
            Ok(begin) => {
                let begin = Begin { first, ..begin };
                let plugins = self.project().plugins().into_iter();
                let missed = plugins.map(|plugin| (plugin.number, self.rack.missed(plugin.number)));
                self.missed_before = missed.collect();
                self.gaps = None;
                self.rolls(run);
                self.takes.begins(run);
                // What could not be changed was about the song as it played before.
                self.problems.forget(About::Playing);
                self.problems.forget(About::Editing);
                if let Some(line) = &mut self.on {
                    // Its devices stay once the song has stopped.
                    (line.is_ready, line.first) = (true, first);
                    line.opening = None;
                }
                self.end_tapes();
                self.ask(Ask::Play(Box::new(begin)));
                self.record();
            }
            Err(why) => self.problems.say(About::Playing, why),
        }
    }

    pub(super) fn ask(&self, ask: Ask) {
        if let Some(line) = &self.on {
            // It is over if nobody is listening, and `look` will notice.
            let _over = line.asks.send(ask);
        }
    }

    /// Open the sound card, unless it is open. Somebody has to know if that fails
    /// and it is wanted.
    pub(super) fn open_up(&mut self, is_wanted: bool) -> bool {
        self.open_with(is_wanted, None)
    }

    pub(super) fn open_with(
        &mut self,
        is_wanted: bool,
        mut retry: Option<super::buffer::Request>,
    ) -> bool {
        // It may have gone away since the last time that anybody looked.
        self.hear();
        if self.on.is_some() {
            return true;
        }
        self.has_opened = true;
        if !self.prepare_output(&mut retry) {
            return false;
        }
        let ((asks, asked), (reply, replies)) = (channel(), channel());
        let told = Arc::<Mutex<Told>>::default();
        let keeper = self.keeper.as_ref().map(Keeper::line);
        let (line, waker) = ((asked, reply), self.controller.waker());
        let (show, mut sounds) = Show::new(line, Arc::clone(&told), keeper, waker);
        sounds.audition = Some(self.finder.connect());
        sounds.monitor(self.sample_rate(), Arc::clone(&self.inputs.callback));
        self.controller.plays(Some(asks.clone()));
        self.on = Some(Line {
            asks,
            replies,
            told,
            is_wanted,
            is_ready: false,
            is_showing: false,
            first: None,
            retry,
            stopping: None,
            opening: None,
        });
        self.venue.begin(show, sounds);
        true
    }

    /// Have the devices of the song ready for whoever plays by hand. If they can't
    /// be played, that is said once somebody wants to hear the song.
    pub(super) fn be_ready(&mut self) {
        let _when_wanted = self.try_ready();
    }

    pub(super) fn try_ready(&mut self) -> Result<(), String> {
        let begin = self.begin(0);
        if let Some(line) = &mut self.on {
            line.is_ready = begin.is_ok();
            let _over = line.asks.send(Ask::Rest(Box::new(begin?)));
        }
        Ok(())
    }

    /// A key that nobody has heard, because the sound card was gone.
    fn key(&mut self, key: Ask) -> bool {
        if !self.open_up(true) {
            return false;
        }
        if !self.on.as_ref().is_some_and(|line| line.is_ready) {
            self.be_ready();
        }
        self.ask(key);
        true
    }

    /// What it takes to play the song, or to have it ready if that is no run.
    pub(super) fn begin(&mut self, run: u64) -> Result<Begin, String> {
        let rate = self.sample_rate();
        let song = self
            .project()
            .song(rate)
            .map_err(|error| error.to_string())?;
        // The sound card may have changed since.
        self.rack.run(self.wanted(rate));
        self.want_sounds();
        let rig = for_stage(
            self.project(),
            rate,
            None,
            (&*self.rack, &self.library.finder(self.project())),
            &self.inputs.monitors,
            &|r| self.library.sample(r),
        )?
        .rig;
        let scenes = scenes(self.project());
        let pads = self.project().pads();
        let pages = self
            .library
            .launches(self.project(), &song, &scenes, &pads, Some(self.start));
        self.slowest = rig.slowest;
        let setup = Setup {
            // This side may be busy for 50 ms before a note is late.
            ahead: rate / 20,
            from: self.start,
            looping: self.project().looping(),
            warm_up: Some(rate.saturating_mul(10)),
            engine: Which::Live,
        };
        Ok(Begin {
            write: self.writing(&song, run),
            touch: self
                .modes
                .iter()
                .filter_map(|(id, mode)| (*mode == super::Automation::Touch).then_some(id.get()))
                .collect(),
            song,
            rig,
            setup,
            scenes,
            pads,
            pages,
            looping: self.project().looping(),
            knobs: self.knobs_of(self.project()),
            first: None,
            run,
            metronome: self.has_metronome(),
        })
    }

    pub(super) fn stop(&mut self) {
        // Whatever has happened up to now still counts.
        self.look();
        if self.is_playing() {
            if let Some(line) = &mut self.on {
                line.stopping = Some(self.run);
            }
            self.rolls(0);
            self.ask(Ask::Stop);
            self.ready_launches();
        } else {
            self.give_back(None);
        }
    }

    /// Ask for what has been played by hand so far, or write down what was
    /// played before the song stopped.
    pub(super) fn capture(&mut self) {
        if let Some(line) = self.on.as_ref().filter(|_| self.is_touched()) {
            let _over = line.asks.send(Ask::Capture);
        } else if self.can_capture()
            && let Some(newest) = self.takes.newest()
        {
            // One of a run that goes on is part of what that hands back.
            self.making.take_if(|making| making.of.is_none());
            let (take, pass) = (newest.label.id, None);
            self.capture_take(Chosen { take, pass });
        }
    }
}
