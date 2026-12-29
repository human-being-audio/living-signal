mod earlier;
mod following;
mod past;
mod pickup;
mod recording;
mod taking;
mod versions;

use std::{convert::Infallible, error::Error, fmt};

use timing::{Latency, Loop, Nudge, Occurrence, OutOfRange, Quarters, Route, TempoMap};
use touch::KEYS;

use crate::{
    ClipId, Cut, PreparedCuts, Song,
    control::Hand,
    keys::{self, Press},
    note_order::{self, Gesture},
    prepared::Readings,
    segment::{NoteEvent, Window},
    sounding::{Cue, Sounding, told},
};

pub use following::{CannotFollow, Released};
pub use taking::Take;
pub(crate) use taking::placement;

/// What a track is listening to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Arrangement,
    Launcher(ClipId),
    Stopped,
}

/// What a scene does to one track. An empty slot is either a stop or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Leave,
    Launch(ClipId),
    Stop,
    BackToArrangement,
}

/// One action for every track, played as a single event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scene(pub Vec<Action>);

/// A committed change of source. Beats and frames count what has been played, so
/// they keep going up while the song loops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Switch {
    pub at: Quarters,
    pub frame: Occurrence,
    pub to: Source,
}

/// Why a scene was refused. Nothing changes on any track when it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneError {
    WrongTrackCount,
    MissingClip {
        track: usize,
    },
    /// That moment has already been played.
    TooLate,
    OutOfRange,
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongTrackCount => f.write_str("a scene needs one action for every track"),
            Self::MissingClip { track } => write!(f, "track {track} has no such clip"),
            Self::TooLate => f.write_str("that moment has already been played"),
            Self::OutOfRange => OutOfRange.fmt(f),
        }
    }
}

impl Error for SceneError {}

/// Everything launched, stopped, handed back and turned since the song started.
#[derive(Clone, Debug, PartialEq)]
pub struct Performance {
    /// The first beat heard, independent of warm-up or a replacement.
    start: Quarters,
    route: Route,
    /// One for each track of the song.
    tracks: Vec<Playing>,
    pub(crate) hands: Vec<Hand>,
    /// The tracks and the controls that an edit has taken away, by their ids. They
    /// can come back.
    gone: Vec<(u64, Playing)>,
    put_away: Vec<(u64, Hand)>,
}

/// One track as it is being performed.
#[derive(Clone, Debug, PartialEq)]
struct Playing {
    switches: Vec<Switch>,
    earlier: Vec<earlier::Earlier>,
    versions: versions::Versions,
    played_to: Occurrence,
    /// Nothing before this is played.
    picked_up: Occurrence,
    past: past::Past,
    /// What the instrument has received, even part way through replay.
    given: following::Given,
    /// The written keys in the score at its furthest boundary.
    pressed: Vec<u8>,
    /// Those that an edit took away. They go up next.
    let_go: Vec<u8>,
    /// What was played by hand, in time order.
    presses: Vec<Press>,
    /// Earlier parts of this take, up to each removal of the track.
    closed: Vec<Press>,
    /// What came in while it played, in time order.
    recorded: Vec<Recorded>,
    /// The sound that it was last told to play.
    sounding: Option<Sounding>,
}

/// Sound that was recorded. Its frames have the numbers of those that were heard
/// meanwhile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Recorded {
    /// What tells it from all others.
    sound: u64,
    /// The track's offset when it first began listening in this run.
    nudge: Nudge,
    from: Occurrence,
    /// `None` while it goes on.
    to: Option<Occurrence>,
    /// The track was removed. Leave silence until its return, even if
    /// another track kept the recorder open and provided a lead-in.
    removed: bool,
}

/// What a track plays over some frames, each in time order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Played {
    pub notes: Vec<(Occurrence, NoteEvent)>,
    /// Only what is new. Where there is nothing, whatever sounds goes on.
    pub sounds: Vec<(Occurrence, Cue)>,
}

impl Playing {
    /// One that plays the Arrangement from a frame on.
    fn new(from: Occurrence) -> Self {
        Self {
            switches: vec![],
            earlier: vec![],
            versions: versions::Versions::default(),
            played_to: from,
            picked_up: from,
            past: past::Past::new(from),
            given: following::Given::default(),
            pressed: vec![],
            let_go: vec![],
            presses: vec![],
            closed: vec![],
            recorded: vec![],
            sounding: None,
        }
    }

    /// Play on from another frame, with every key up. Notes that are under way there
    /// come in, and so does a sound.
    fn pick_up(&mut self, from: Occurrence) {
        (self.played_to, self.picked_up) = (from, from);
        self.sounding = None;
        self.given = following::Given::default();
        self.retrace(from);
    }
}

impl Performance {
    #[must_use]
    pub fn new(song: &Song) -> Self {
        Self {
            start: Quarters::ZERO,
            route: Route::straight(song.tempo().clone()),
            tracks: vec![Playing::new(Occurrence::new(0)); song.track_count()],
            hands: (0..song.control_count())
                .map(|control| Hand::new(song.starts(control)))
                .collect(),
            gone: vec![],
            put_away: vec![],
        }
    }

    /// Preserve turns before this performance when keeping note chance.
    #[must_use]
    pub const fn starting_at(mut self, start: Quarters) -> Self {
        self.start = start;
        self
    }

    /// Repeat part of the song. The first pass runs from the start of the song
    /// to the end of the loop.
    ///
    /// # Errors
    /// The loop is shorter than a frame, or does not fit.
    pub fn in_loop(self, looping: Loop) -> Result<Self, OutOfRange> {
        Ok(Self {
            route: self.route.in_loop(looping)?,
            ..self
        })
    }

    /// Repeat another part from a frame on, or none. If the song is behind that
    /// part by then, it plays on to its end.
    ///
    /// # Errors
    /// Something has been played past that frame already.
    pub fn change_loop(
        &mut self,
        from: Occurrence,
        looping: Option<Loop>,
    ) -> Result<(), SceneError> {
        if from < self.furthest() {
            return Err(SceneError::TooLate);
        }
        let mut route = self.route.clone();
        let changed = route.change(from, looping);
        let changed = changed.and_then(|()| self.go_by(route, from));
        changed.map_err(|OutOfRange| SceneError::OutOfRange)
    }

    /// Go by other tempos from a frame on. They have to be the same as before up to
    /// there. Whatever waits for a beat after that waits for the same beat.
    ///
    /// # Errors
    /// They are not, or something has been played past that frame already. Nothing
    /// changes.
    pub fn change_tempo(&mut self, from: Occurrence, tempo: &TempoMap) -> Result<(), CannotFollow> {
        if self.route.tempo() == tempo {
            return Ok(());
        }
        if from < self.furthest() {
            return Err(CannotFollow);
        }
        let mut route = self.route.clone();
        let changed = route.change_tempo(from, tempo.clone());
        changed.map_err(|_| CannotFollow)?;
        self.go_by(route, from).map_err(|OutOfRange| CannotFollow)
    }

    /// Go another way from a frame on. The beats of what is still to come are the
    /// same, and their frames may be others.
    fn go_by(&mut self, route: Route, from: Occurrence) -> Result<(), OutOfRange> {
        let (mut tracks, mut gone) = (self.tracks.clone(), self.gone.clone());
        let all = tracks
            .iter_mut()
            .chain(gone.iter_mut().map(|(_, track)| track));
        let to_come = all.flat_map(|track| &mut track.switches);
        for switch in to_come.filter(|switch| switch.frame >= from) {
            switch.frame = route.frame_at(switch.at)?;
        }
        (self.route, self.tracks, self.gone) = (route, tracks, gone);
        Ok(())
    }

    /// The first frame that nothing has been played past.
    #[must_use]
    pub fn furthest(&self) -> Occurrence {
        let controls = (0..self.hands.len()).map(|control| self.control_played_to(control));
        let tracks = self.tracks.iter().map(Playing::handed_to);
        let furthest = tracks.chain(controls).max();
        furthest.unwrap_or(Occurrence::new(0))
    }

    /// Which part of the song repeats, and from when.
    #[must_use]
    pub const fn route(&self) -> &Route {
        &self.route
    }

    /// The same performance for someone who joins part way. Each track and each
    /// control is played from its own frame on. Notes already under way there
    /// come in, and controls are set to where they are.
    #[must_use]
    pub fn picked_up(&self, tracks: &[Occurrence], controls: &[Occurrence]) -> Self {
        let mut part = self.clone();
        for (track, &from) in part.tracks.iter_mut().zip(tracks) {
            track.pick_up(from);
        }
        for (hand, &from) in part.hands.iter_mut().zip(controls) {
            hand.pick_up(from);
        }
        part
    }

    /// What is left once the song has stopped: hands on a song at rest, from
    /// where each track and each control has been played to. `song` is what there
    /// is to play then, and has the same tracks and controls.
    #[must_use]
    pub fn at_rest(&self, song: &Song) -> Self {
        let mut rest = Self::new(song);
        for (rest, track) in rest.tracks.iter_mut().zip(&self.tracks) {
            let to = track.played_to;
            // Whatever goes down before that is told as it happens.
            let before = Occurrence::new(to.get().saturating_sub(1));
            (rest.played_to, rest.picked_up) = (to, before);
            rest.past = past::Past::new(to);
        }
        for (rest, hand) in rest.hands.iter_mut().zip(&self.hands) {
            rest.go_on_from(hand);
        }
        rest
    }

    /// The first frame of a track that can still be changed. Tracks can differ,
    /// because some have to be played further ahead.
    #[must_use]
    pub fn played_to(&self, track: usize) -> Occurrence {
        self.tracks[track].played_to
    }

    /// Keys played by hand that still have to be sent with the song.
    #[must_use]
    pub fn pending_key_count(&self, track: usize) -> usize {
        let playing = &self.tracks[track];
        let sent = playing
            .presses
            .partition_point(|press| press.frame < playing.played_to);
        playing.presses[sent..].len()
    }

    #[must_use]
    pub fn playing(&self, track: usize) -> Source {
        let last = self
            .switches_before(track, self.tracks[track].played_to)
            .last();
        last.map_or(Source::Arrangement, |switch| switch.to)
    }

    /// The next change that is waiting on a track.
    #[must_use]
    pub fn queued(&self, track: usize) -> Option<Switch> {
        let begun = self
            .switches_before(track, self.tracks[track].played_to)
            .len();
        self.tracks[track].switches.get(begun).copied()
    }

    /// What a track plays on some frame, and the beat it was launched on. What
    /// is heard is always a little behind what has been played.
    #[must_use]
    pub fn source_at(&self, track: usize, frame: Occurrence) -> (Source, Option<Quarters>) {
        let last = self.switches_until(track, frame).last();
        last.map_or((Source::Arrangement, None), |switch| {
            (switch.to, Some(switch.at))
        })
    }

    /// The first change of a track after some frame.
    #[must_use]
    pub fn coming_after(&self, track: usize, frame: Occurrence) -> Option<Switch> {
        self.switches_after(track, frame).first().copied()
    }

    /// All changes already decided for a track after this frame, in order.
    #[must_use]
    pub fn switches_after(&self, track: usize, frame: Occurrence) -> &[Switch] {
        let begun = self.switches_until(track, frame).len();
        &self.tracks[track].switches[begun..]
    }

    fn switches_before(&self, track: usize, frame: Occurrence) -> &[Switch] {
        let switches = &self.tracks[track].switches;
        &switches[..switches.partition_point(|switch| switch.frame < frame)]
    }

    fn switches_until(&self, track: usize, frame: Occurrence) -> &[Switch] {
        let switches = &self.tracks[track].switches;
        &switches[..switches.partition_point(|switch| switch.frame <= frame)]
    }

    /// Validate one switch before committing a group across performances.
    ///
    /// # Errors
    /// Some track could not follow, so none should change.
    pub fn can_commit(
        &self,
        song: &Song,
        scene: &Scene,
        at: Quarters,
    ) -> Result<Occurrence, SceneError> {
        if scene.0.len() != self.tracks.len() {
            return Err(SceneError::WrongTrackCount);
        }
        let missing = scene.0.iter().position(
            |action| matches!(action, Action::Launch(clip) if song.clip(*clip).is_none()),
        );
        if let Some(track) = missing {
            return Err(SceneError::MissingClip { track });
        }
        let frame = self.route.frame_at(at);
        let frame = frame.map_err(|OutOfRange| SceneError::OutOfRange)?;
        let changes = scene.0.iter().zip(&self.tracks);
        let late = |(action, track): (&Action, &Playing)| {
            *action != Action::Leave && frame < track.handed_to()
        };
        if changes.into_iter().any(late) {
            return Err(SceneError::TooLate);
        }
        Ok(frame)
    }

    /// Change every track in the scene at one moment. It replaces whatever was
    /// waiting on those tracks for that moment or later.
    ///
    /// # Errors
    /// Some track could not follow, so none does.
    pub fn commit(&mut self, song: &Song, scene: &Scene, at: Quarters) -> Result<(), SceneError> {
        let frame = self.can_commit(song, scene, at)?;
        for (Playing { switches, .. }, action) in self.tracks.iter_mut().zip(&scene.0) {
            let to = match *action {
                Action::Leave => continue,
                Action::Launch(clip) => Source::Launcher(clip),
                Action::Stop => Source::Stopped,
                Action::BackToArrangement => Source::Arrangement,
            };
            switches.retain(|switch| switch.at < at);
            switches.push(Switch { at, frame, to });
        }
        Ok(())
    }

    /// A key goes down or up by hand on a track, on some frame. That is `late`
    /// frames after what was being heard at the time, and a take has it where it
    /// was meant. Nothing happens on a key that there isn't, because no clip could
    /// have it.
    ///
    /// If the track has been played past that frame, its instrument has to be
    /// told separately, on the frame that this returns.
    pub fn press(
        &mut self,
        track: usize,
        frame: Occurrence,
        late: Latency,
        event: NoteEvent,
    ) -> Option<Occurrence> {
        let Ok(told) = self.try_press::<Infallible>(track, frame, late, event, |_| Ok(()));
        told
    }

    /// Every recording in this run, including earlier inputs that
    /// the default pass has no cut for. A tape may occur more than once.
    pub fn recordings(&self) -> impl Iterator<Item = u64> + '_ {
        self.tracks
            .iter()
            .flat_map(|track| &track.recorded)
            .map(|part| part.sound)
    }

    /// From this frame on, what is played along with a track is recorded. The frames of
    /// that sound have the numbers of those that are heard meanwhile. A take has it, and
    /// nothing else changes.
    pub fn record(&mut self, track: usize, sound: u64, from: Occurrence) {
        self.record_nudged(track, sound, from, Nudge::default());
    }

    /// Like [`Self::record`], with the offset of the track that is heard.
    /// All inputs on the same track in this run share one clock. A later
    /// change of offset moves the whole recording.
    pub fn record_nudged(&mut self, track: usize, sound: u64, from: Occurrence, nudge: Nudge) {
        self.end_recording(track, from);
        let recordings = &mut self.tracks[track].recorded;
        let nudge = recordings.first().map_or(nudge, |first| first.nudge);
        recordings.push(Recorded {
            sound,
            nudge,
            from,
            to: None,
            removed: false,
        });
    }

    /// Nothing more is recorded for a track, if anything was.
    pub fn end_recording(&mut self, track: usize, to: Occurrence) {
        let last = self.tracks[track].recorded.last_mut();
        if let Some(last) = last.filter(|last| last.to.is_none()) {
            last.to = Some(to);
        }
    }

    /// The exact frame of a proposed strike, including the previous
    /// hand event if it is already further along.
    #[must_use]
    pub fn strike_at(&self, track: usize, frame: Occurrence) -> Occurrence {
        self.tracks[track].fitting(frame, NoteEvent::on(0))
    }

    /// Like [`Self::press`], telling the instrument first if it needs a separate message.
    ///
    /// # Errors
    /// If the instrument refuses the message, nothing is recorded.
    pub fn try_press<E>(
        &mut self,
        track: usize,
        frame: Occurrence,
        late: Latency,
        event: NoteEvent,
        tell: impl FnOnce(Occurrence) -> Result<(), E>,
    ) -> Result<Option<Occurrence>, E> {
        let (NoteEvent::On { key, .. } | NoteEvent::Off { key, .. }) = event;
        if key >= KEYS {
            return Ok(None);
        }
        let playing = &mut self.tracks[track];
        let frame = playing.fitting(frame, event);
        let separate = (frame < playing.played_to).then_some(frame);
        if let Some(at) = separate {
            tell(at)?;
            playing.given.tell(at, event);
        }
        playing.press(Press {
            frame,
            late,
            event,
            stopped: None,
        });
        Ok(separate)
    }

    /// The notes and the sounds of one track from where it left off up to `end`. They
    /// can no longer be changed afterwards.
    ///
    /// # Errors
    /// A position does not fit. Nothing counts as played.
    pub fn play(
        &mut self,
        song: &Song,
        track: usize,
        end: Occurrence,
    ) -> Result<Played, OutOfRange> {
        self.play_with_hands(song, track, end)
            .map(|(played, _)| played)
    }

    /// Like [`Self::play`], with the indices of the notes that came from
    /// hands, including keys held when the track was picked up.
    ///
    /// # Errors
    /// A position does not fit. Nothing counts as played.
    pub fn play_with_hands(
        &mut self,
        song: &Song,
        track: usize,
        end: Occurrence,
    ) -> Result<(Played, Vec<usize>), OutOfRange> {
        self.give(song, track, end, None)
    }

    /// Like [`Self::play_with_hands`]. An engine that cannot yet read a new
    /// edit keeps playing its prepared window on the same cut.
    ///
    /// # Errors
    /// A position does not fit. Nothing counts as played.
    pub fn play_prepared(
        &mut self,
        song: &Song,
        track: usize,
        end: Occurrence,
        prepared: &mut PreparedCuts,
        knows: &dyn Fn(&Cut) -> bool,
    ) -> Result<(Played, Vec<usize>), OutOfRange> {
        self.give(
            song,
            track,
            end,
            Some(&mut Readings {
                prepared,
                knows,
                track: song.track_id(track),
            }),
        )
    }

    /// Only count messages returned to the caller. The same score
    /// can be read privately to fill a gap or to edit during replay.
    fn give(
        &mut self,
        song: &Song,
        track: usize,
        end: Occurrence,
        readings: Option<&mut Readings<'_>>,
    ) -> Result<(Played, Vec<usize>), OutOfRange> {
        let result = self.deliver(song, track, end, readings)?;
        for &(at, event) in &result.0.notes {
            self.tracks[track].given.tell(at, event);
        }
        Ok(result)
    }

    fn deliver(
        &mut self,
        song: &Song,
        track: usize,
        end: Occurrence,
        mut readings: Option<&mut Readings<'_>>,
    ) -> Result<(Played, Vec<usize>), OutOfRange> {
        let frames = self.tracks[track].played_to..end;
        if self.tracks[track].past.lost(frames.start) {
            return Err(OutOfRange);
        }
        // A later entry can be past the last scheduled frame. Fill that
        // gap using the old key state before picking up at the entry.
        if !frames.is_empty() && self.tracks[track].past.to < frames.start {
            let mut crossing = self.clone();
            if self.tracks[track].past.edited {
                crossing.tracks[track].played_to = self.tracks[track].past.to;
                crossing.deliver(song, track, frames.start, readings.as_deref_mut())?;
            } else {
                crossing.skip_to(song, track, frames.start)?;
            }
            let result = crossing.deliver(song, track, end, readings)?;
            *self = crossing;
            return Ok(result);
        }
        let mut events = vec![];
        let picked_up = self.tracks[track].picked_up;
        let window = Window::new(&self.route, frames.clone())?;
        let joining = frames.start == picked_up && !frames.is_empty();
        let from = self.route.quarters_at(frames.start)?;
        let mut segments = self.segments(song, track, from, window.to, Some(&window))?;
        segments.retain(|segment| window.touches(segment));
        let sounds = told(
            &segments,
            &self.route,
            &window,
            self.tracks[track].sounding,
            readings,
        )?;
        let past = &self.tracks[track].past;
        let first = past.to.max(frames.start);
        let enter = joining && !past.includes(frames.start);
        if first < frames.end {
            for segment in &segments {
                segment.play(&self.route, &window, &mut events, enter)?;
            }
            if first > frames.start {
                events.retain(|item| item.at >= first);
            }
        }
        let held = if enter {
            self.pick_up(song, track, picked_up, &segments, &mut events)?
        } else {
            vec![]
        };
        if first < frames.end {
            let release = |key| Gesture::written(first, NoteEvent::off(key), None);
            events.extend(self.tracks[track].let_go.drain(..).map(release));
        }
        events.sort_unstable();
        let pressed = &mut self.tracks[track].pressed;
        events.retain(|item| match item.event {
            NoteEvent::On { key, .. } => {
                pressed.push(key);
                true
            }
            // After an edit, the end of a note can come without its start.
            NoteEvent::Off { key, .. } => {
                let held = pressed.iter().position(|&held| held == key);
                held.map(|held| pressed.swap_remove(held)).is_some()
            }
        });
        self.tracks[track].supply(frames.clone(), joining, &mut events);
        let hands_on = &self.tracks[track].presses;
        events.extend(held);
        let before = |frame| hands_on.partition_point(|press| press.frame < frame);
        if let Some(due) = hands_on.get(before(frames.start)..before(frames.end)) {
            events.extend(
                due.iter()
                    .map(|press| Gesture::hand(press.frame, press.event)),
            );
        }
        let (notes, by_hand) = note_order::finish(events, frames.start);
        let (sounds, sounding) = sounds;
        self.tracks[track].sounding = sounding;
        self.tracks[track].played_to = self.tracks[track].played_to.max(end);
        let played = Played { notes, sounds };
        Ok((played, by_hand))
    }
}
