mod automation;
mod gestures;
mod looking;

pub(crate) use automation::{Finish, Hand};

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::{Arc, Mutex, PoisonError, mpsc::Sender},
    time::Instant,
};

use headless::{Frame, LaunchPages, Player, Rig, Setup, Traces};
use model::{NoteEvent, Scene, Song, Source};
use timing::{Loop, Occurrence, OutOfRange, Quarters};

use crate::{
    Setting,
    along::{Along, Recording},
    clock::Clock,
    keeper::{Keep, Take, refused},
    passes::{Left, Looped},
};

/// What is being heard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    /// In beats since the song started. It never goes back, even in a loop.
    pub position: Quarters,
    /// Where in the song that is. In a loop it comes back to the start of it.
    pub place: Quarters,
    /// How fast it goes there, in quarter notes per minute.
    pub speed: Quarters,
    /// Up to which place in the song the tempo can't change any more, however long
    /// it takes until anyone hears of it.
    pub settled: Quarters,
    pub tracks: Vec<OnTrack>,
    /// The cause given to each waiting launch, by the track's
    /// lasting id. A move can put that track in a different column.
    pub causes: HashMap<u64, (Arc<str>, timing::Latency)>,
    /// The place in the song where each scene would land if it were launched now.
    pub lands: Vec<Option<Quarters>>,
    /// New devices are being warmed up.
    pub changing: bool,
    /// How often the devices have changed.
    pub changes: u32,
    /// Notes that came too late to be exact.
    pub late: u32,
    /// Recordings that exceeded the filter limit on this run.
    pub too_fast: Arc<BTreeSet<u64>>,
    /// Where each control is, unless only its device knows.
    pub controls: Vec<Option<f64>>,
    /// Which lanes a hand has taken over.
    pub held: Vec<bool>,
    /// Something has been played by hand.
    pub touched: bool,
}

/// What a show tells the studio.
#[derive(Debug, Default)]
pub(crate) struct Told {
    pub(crate) now: Now,
    /// The run that this is about.
    pub(crate) run: u64,
    /// Something is played, or can still be heard.
    pub(crate) sounds: bool,
    /// The ids of the tracks and of the controls that this is about, in order. The
    /// song can have others by now.
    pub(crate) tracks: Vec<u64>,
    pub(crate) controls: Vec<u64>,
    /// The loudest that everything has been since the studio took this.
    pub(crate) levels: Loudest,
    /// What everything looks like.
    pub(crate) traces: Traces,
}

/// How loud each track has been, by its id, and the whole mix, which has none.
pub(crate) type Loudest = HashMap<Option<u64>, Frame>;

/// Raise each level to another, if that is louder.
pub(crate) fn raise(levels: &mut Loudest, others: impl IntoIterator<Item = (Option<u64>, Frame)>) {
    for (strip, other) in others {
        let level = levels.entry(strip).or_default();
        *level = [level[0].max(other[0]), level[1].max(other[1])];
    }
}

/// What one track is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OnTrack {
    pub source: Source,
    /// The beat on which it started, unless it is the Arrangement from the top.
    /// It is counted like the position.
    pub since: Option<Quarters>,
    /// The scene it was launched from, if it was.
    pub row: Option<usize>,
    pub next: Option<Coming>,
}

impl OnTrack {
    /// One that nobody has touched.
    pub(crate) const ARRANGED: Self = Self {
        source: Source::Arrangement,
        since: None,
        row: None,
        next: None,
    };
}

/// A change that has been asked for and is not heard yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coming {
    /// The place in the song.
    pub at: Quarters,
    pub to: Source,
    pub row: Option<usize>,
    /// Latency moved it to a later bar than was asked for.
    pub held: bool,
}

/// Something played by hand. It becomes part of the performance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    Hit(project::Id),
    LaunchScene(usize),
    LaunchSlot {
        track: usize,
        row: usize,
    },
    StopTrack(usize),
    StopAll,
    /// Hand one track back, or all of them.
    BackToArrangement(Option<usize>),
    Turn {
        control: usize,
        value: f64,
    },
    /// The same, as a share of how far it goes, from 0 to 1.
    Reach {
        control: usize,
        share: f64,
    },
    /// Turn a control all the way up or down, whichever it isn't.
    Switch(usize),
}

pub(crate) enum Ask {
    /// Begin a run. It is over when the next one begins.
    Play(Box<Begin>),
    /// Have other devices ready, for a song that doesn't roll.
    Rest(Box<Begin>),
    /// Stop the song, and let hands play on.
    Stop,
    /// Where to keep a live performance from now on.
    KeepIn(Sender<Keep>),
    /// Somebody looks at a plugin, which has to have something to show.
    StayAwake(bool),
    /// Click along with the song, or no more.
    Metronome(bool),
    Do(Gesture),
    Hand(Hand),
    Fader(usize, bool, crate::controller::Movement),
    /// A key went down or up on a track, which is known by its id.
    Key(u64, NoteEvent, Instant),
    /// A new version of the song, and new devices if they are different too.
    Edit(Box<Edited>),
    /// A preview of an edit to the mix or a device.
    Bases(headless::Bases),
    Capture,
    /// Record along with a track from now on.
    Record(Recording),
    /// Nothing more is recorded for a track, which is known by its id.
    EndRecording(u64),
    End,
}

/// What it takes to have a song played, or to have it ready.
pub(crate) struct Begin {
    pub(crate) song: Song,
    pub(crate) rig: Rig,
    pub(crate) setup: Setup,
    pub(crate) scenes: Vec<Scene>,
    pub(crate) pads: project::Pads,
    pub(crate) pages: Option<Box<LaunchPages>>,
    pub(crate) looping: Option<Loop>,
    /// What each control turns.
    pub(crate) knobs: Vec<Setting>,
    /// What it begins with, such as the scene that started it.
    pub(crate) write: Vec<(usize, f64)>,
    pub(crate) touch: Vec<u64>,
    pub(crate) first: Option<Gesture>,
    /// The number of the run, from 1 up. 0 is no run at all.
    pub(crate) run: u64,
    pub(crate) metronome: bool,
}

pub(crate) struct Edited {
    pub(crate) song: Song,
    pub(crate) base: Option<Arc<project::Project>>,
    pub(crate) scenes: Vec<Scene>,
    pub(crate) pads: project::Pads,
    pub(crate) pages: Option<Box<LaunchPages>>,
    /// Where each scene has moved to, if it is still there.
    pub(crate) moved: Vec<Option<usize>>,
    pub(crate) rig: Option<Box<Rig>>,
    /// Where each free setting and fader rests, even on a waiting rig.
    pub(crate) bases: headless::Bases,
    pub(crate) looping: Option<Loop>,
    /// What each control turns.
    pub(crate) knobs: Vec<Setting>,
    /// Where it would start.
    pub(crate) start: Quarters,
}

pub(crate) enum Reply {
    Editor(headless::EditorTurn),
    Captured(u64, Option<u64>, Take, Option<Box<Take>>),
    Refused(String),
    /// Devices that were on their way in when the song stopped have to be made
    /// again.
    Refit,
    /// A run is over. This is what was played by hand in it, if anything was.
    Stopped(u64, Option<Left>),
    /// There is no sound any more.
    Ended(End),
}

pub(crate) struct End {
    /// The run that was on, or 0.
    pub(crate) run: u64,
    /// What was played by hand in it, if anything was.
    pub(crate) left: Option<Left>,
    /// Why the sound card failed, if that is the reason.
    pub(crate) why: Option<String>,
    /// It had asked for sound before that.
    pub(crate) was_heard: bool,
}

/// What is said about a tempo that can't change now.
pub(crate) const TEMPO: &str = "The tempo can only change while the song is stopped";

/// How long it can take until a change of the tempo gets here, in parts of a second.
/// It is chosen by somebody who sees what was heard a moment ago.
const ON_ITS_WAY: u32 = 4;

/// How much of a performance could be lost, in quarter notes: one bar.
const OFTEN: Quarters = Quarters::whole(4);

/// What the performance doesn't need to know about a launch.
#[derive(Clone, Debug)]
struct Launched {
    at: Quarters,
    row: Option<usize>,
    held: bool,
    cause: Option<(Arc<str>, timing::Latency)>,
}

/// A song that is played, or the devices of one at rest.
#[derive(Debug)]
pub(crate) struct Run {
    /// 0 is at rest, and has never been anything else.
    pub(crate) number: u64,
    player: Player,
    base: Option<Arc<project::Project>>,
    clock: Arc<Clock>,
    scenes: Vec<Scene>,
    pads: project::Pads,
    pages: Option<Box<LaunchPages>>,
    knobs: Vec<Setting>,
    replies: Sender<Reply>,
    told: Arc<Mutex<Told>>,
    /// The newest devices, while others are still on their way in.
    waiting: Option<Box<Rig>>,
    changes: u32,
    looping: Option<Loop>,
    /// The launches of each track that are playing or still to come, by its id. A
    /// track that is gone can come back.
    launched: HashMap<u64, Vec<Launched>>,
    /// The keys that hands hold down, by the id of their track.
    hands: HashSet<(u64, u8)>,
    owners: HashMap<u64, crate::Touch>,
    /// Something was launched, stopped, turned or recorded.
    touched: bool,
    along: Along,
    /// Where to say what would be lost, and the position when it was last said.
    keeper: Option<(Sender<Keep>, Quarters)>,
}

impl Run {
    pub(crate) fn new(
        (number, player, clock): (u64, Player, Arc<Clock>),
        (scenes, pads, knobs, looping): (Vec<Scene>, project::Pads, Vec<Setting>, Option<Loop>),
        pages: Option<Box<LaunchPages>>,
        (replies, told): (Sender<Reply>, Arc<Mutex<Told>>),
        keeper: Option<Sender<Keep>>,
    ) -> Self {
        Self {
            launched: HashMap::new(),
            number,
            player,
            base: None,
            clock,
            scenes,
            pads,
            pages,
            knobs,
            replies,
            told,
            waiting: None,
            changes: 0,
            looping,
            hands: HashSet::new(),
            owners: HashMap::new(),
            touched: false,
            along: Along::default(),
            keeper: keeper.map(|keeper| (keeper, Quarters::ZERO)),
        }
    }

    /// Whether the song is played, and not only its devices.
    pub(crate) const fn rolls(&self) -> bool {
        !self.player.is_at_rest()
    }

    /// Whether there is nothing to do until somebody asks for something.
    pub(crate) fn is_asleep(&self) -> bool {
        self.player.is_asleep() && !self.player.is_changing() && self.waiting.is_none()
    }

    pub(crate) fn stay_awake(&self, stays_awake: bool) {
        self.player.stay_awake(stays_awake);
    }

    /// The song stops, and everything else goes on. Returns what was played by hand
    /// in it, if anything was.
    pub(crate) fn stop(&mut self) -> Option<Left> {
        self.editors();
        let left = self.capture(self.base.as_deref()).map(|take| {
            let looped = take.is_ok().then(|| self.looped()).flatten();
            let ran = self.ran();
            Left { take, looped, ran }
        });
        let is_waiting = self.waiting.take().is_some();
        if self.player.stop() || is_waiting {
            self.reply(Reply::Refit);
        }
        // All keys went up with it.
        self.hands.clear();
        self.owners.clear();
        self.launched.clear();
        (self.touched, self.looping) = (false, None);
        self.along = Along::default();
        left
    }

    /// The player, once nobody can ask anything of the run any more. Its stage may
    /// still be playing.
    pub(crate) fn retire(self) -> Player {
        self.player
    }

    /// Do whatever is due. Call it every few milliseconds.
    pub(crate) fn keep_up(&mut self) -> Result<(), String> {
        let changing = self.player.is_changing();
        self.player.keep_up().map_err(|error| error.to_string())?;
        self.editors();
        if let Some(stopped) = self.player.health().stopped {
            return Err(stopped.to_string());
        }
        if let Some(refused) = self.player.refused() {
            self.reply(Reply::Refused(format!(
                "The devices were not changed: {refused}"
            )));
        } else if changing && !self.player.is_changing() {
            self.changes += 1;
        }
        if !self.player.is_changing()
            && let Some(rig) = self.waiting.take()
        {
            match self.player.change(*rig) {
                Ok(()) => {}
                Err(refused) => {
                    let why = format!("The devices were not changed: {refused}");
                    self.reply(Reply::Refused(why));
                }
            }
        }
        let song = self.player.song();
        let tracks: Vec<_> = (0..song.track_count())
            .map(|on| song.track_id(on))
            .collect();
        let controls = (0..song.control_count()).map(|on| song.control_id(on));
        let controls = controls.collect();
        let strips = tracks.iter().copied().map(Some).chain([None]);
        let levels = strips.zip(self.player.levels());
        let looks = self.player.traces();
        if !self.rolls() {
            let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
            raise(&mut told.levels, levels);
            told.traces = looks;
            told.sounds = !self.player.is_asleep();
            return Ok(());
        }
        if let Some(pages) = &mut self.pages {
            pages.playing(&self.player);
        }
        self.along.look(&self.clock, &self.player);
        let now = self.look().map_err(|error| error.to_string())?;
        let song = self.player.song();
        for (track, on) in now.tracks.iter().enumerate() {
            if let Some(launched) = self.launched.get_mut(&song.track_id(track)) {
                launched.retain(|launch| on.since.is_none_or(|since| launch.at >= since));
            }
        }
        let ran = self.ran();
        if let Some((keeper, kept)) = &mut self.keeper
            && self.touched
            && now.position >= kept.plus(OFTEN).map_err(|error| error.to_string())?
        {
            *kept = now.position;
            let playing = (
                self.player.song().clone(),
                self.player.performance().clone(),
            );
            let _over = keeper.send(Keep::Playing(
                self.number,
                Box::new(playing),
                now.position,
                self.base.clone(),
                ran,
            ));
        }
        let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
        raise(&mut told.levels, levels);
        told.traces = looks;
        (told.now, told.run, told.sounds) = (now, self.number, true);
        (told.tracks, told.controls) = (tracks, controls);
        Ok(())
    }

    pub(crate) fn answer(&mut self, ask: Ask) {
        self.editors();
        match ask {
            Ask::Hand(hand) if self.rolls() => self.hand(hand),
            Ask::Do(gesture) if self.rolls() => self.perform(gesture),
            Ask::Fader(control, pan, moved) if self.rolls() => {
                if let Some(at) = self.player.knob(control)
                    && let Some(value) = moved.reaches(pan, at)
                {
                    self.turn(control, value);
                }
            }
            Ask::Key(track, event, when) => self.key(track, event, when),
            Ask::Bases(bases) => self.bases(&bases),
            Ask::Edit(edited) => {
                let Edited {
                    song,
                    base,
                    scenes,
                    pads,
                    pages,
                    moved,
                    rig,
                    bases,
                    looping,
                    knobs,
                    start,
                } = *edited;
                self.player.starts_at(start);
                self.change_loop(looping);
                self.let_go_of_missing(&song);
                let mut edited = self.player.edit(song.clone());
                if edited.is_err() && song.pulse() != self.player.song().pulse() {
                    // It has gone past the beat where the tempo changes, which hardly
                    // ever happens. Everything else is still heard.
                    self.reply(Reply::Refused(TEMPO.into()));
                    let pulse = self.player.song().pulse().clone();
                    edited = self.player.edit(song.at_pulse(pulse));
                }
                match edited {
                    Ok(()) => {
                        self.base = base;
                        self.bases(&bases);
                        self.pages = pages;
                        self.pads = pads;
                        (self.scenes, self.knobs) = (scenes, knobs);
                        self.editor_ranges();
                        for launched in self.launched.values_mut().flatten() {
                            let row = launched.row.and_then(|row| moved.get(row));
                            launched.row = row.copied().flatten();
                        }
                    }
                    Err(error) => self.reply(Reply::Refused(error.to_string())),
                }
                self.waiting = rig.or(self.waiting.take());
            }
            Ask::Capture => {
                // A live Capture writes the current tracks and leaves the
                // performance running, including anything waiting for Undo.
                if let Some(take) = self.capture(None) {
                    let complete = self
                        .base
                        .as_deref()
                        .and_then(|base| self.capture(Some(base)));
                    self.reply(Reply::Captured(
                        self.number,
                        self.ran(),
                        take,
                        complete.map(Box::new),
                    ));
                }
            }
            Ask::Record(recording) if self.rolls() => {
                if let Some(track) = self.on(recording.track)
                    && self.player.record(track, recording.sound).is_ok()
                {
                    self.along.begin(recording);
                    self.touched = true;
                }
            }
            Ask::EndRecording(id) => {
                if let Some(track) = self.on(id) {
                    let _it_plays = self.player.end_recording(track);
                }
                self.along.end(id);
            }
            Ask::KeepIn(line) => self.keeper = Some((line, Quarters::ZERO)),
            Ask::Metronome(is_on) => self.player.metronome(is_on),
            // There is no song to play them in, or they are for somebody else.
            Ask::Do(_)
            | Ask::Hand(_)
            | Ask::Fader(..)
            | Ask::Play(_)
            | Ask::Rest(_)
            | Ask::Record(_)
            | Ask::Stop
            | Ask::StayAwake(_)
            | Ask::End => {}
        }
    }

    /// Which track has an id.
    fn on(&self, id: u64) -> Option<usize> {
        self.player.song().track_called(id)
    }

    fn key(&mut self, id: u64, event: NoteEvent, when: Instant) {
        // One that went down before the song started or stopped is up already.
        if let NoteEvent::Off { key, .. } = event
            && !self.hands.remove(&(id, key))
        {
            return;
        }
        // Whatever was down on a track that is gone went up with it.
        let Some(track) = self.on(id) else {
            return;
        };
        let rate = self.player.song().tempo().sample_rate();
        let moment = self.clock.at(when, rate);
        match self.player.press(track, event, moment) {
            Ok(()) => {
                self.touched |= self.rolls();
                if let NoteEvent::On { key, .. } = event {
                    self.hands.insert((id, key));
                }
            }
            Err(error) => self.reply(Reply::Refused(error.to_string())),
        }
    }

    fn change_loop(&mut self, looping: Option<Loop>) {
        // At rest nothing comes back to the start of it.
        if self.looping != looping && self.rolls() {
            match self.player.change_loop(looping) {
                Ok(_) => {
                    self.looping = looping;
                    if let Some(pages) = &mut self.pages {
                        pages.changed();
                    }
                }
                Err(error) => self.reply(Reply::Refused(error.to_string())),
            }
        }
    }

    fn bases(&mut self, bases: &headless::Bases) {
        self.player.set_bases(bases);
        if let Some(waiting) = &mut self.waiting {
            waiting.set_bases(bases);
        }
    }

    /// The song with what has been heard so far in its Arrangement.
    fn capture(&self, base: Option<&project::Project>) -> Option<Take> {
        if !self.touched {
            return None;
        }
        Some(self.position().map_err(refused).and_then(|until| {
            crate::keeper::take_at(self.player.song(), self.player.performance(), base, until)
        }))
    }

    /// Everything that was played, if the song has looped.
    fn looped(&self) -> Option<Box<Looped>> {
        let performance = self.player.performance();
        if performance.route().is_straight() {
            return None;
        }
        Some(Box::new(Looped {
            song: self.player.song().clone(),
            performance: performance.clone(),
            from: self.player.from(),
            until: self.position().ok()?,
            base: self.base.clone(),
        }))
    }

    fn position(&self) -> Result<Quarters, OutOfRange> {
        let route = self.player.performance().route();
        route.quarters_at(self.heard()?)
    }

    /// The frame that is being heard, or the first if nothing is yet.
    fn heard(&self) -> Result<Occurrence, OutOfRange> {
        Ok(self.player.heard()?.max(self.player.from()))
    }

    /// How long the song has been heard for, in milliseconds, wherever it went meanwhile.
    fn ran(&self) -> Option<u64> {
        let frames = self.heard().ok()?.get() - self.player.from().get();
        let rate = u64::from(self.player.song().tempo().sample_rate());
        Some(u64::try_from(frames).ok()?.saturating_mul(1_000) / rate)
    }

    fn reply(&self, reply: Reply) {
        // If nobody is listening any more, nobody needs to know.
        let _nobody_listening = self.replies.send(reply);
    }
}
