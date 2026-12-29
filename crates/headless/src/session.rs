use std::{
    sync::{Arc, PoisonError},
    time::Instant,
};

use engine::{Crew, Engine, Frame, Live, Renderer, Schedule};
use model::{NoteEvent, Performance, Scene, SceneError, Song, SongError, Take, TurnError};
use sound::Patience;
use timing::{Latency, Launch, Loop, NodeId, Occurrence, OutOfRange, Quarters, RenderFrame};

use crate::{
    LaunchError, Quantize, Rig, SessionError, Setup, Tape, Which,
    part::{self, Beginning, Mixer, Part, Ready, as_heard, ready},
    player::keeping::Keeps,
};

/// A song performed offline, one block at a time.
#[derive(Debug)]
pub struct Session {
    song: Song,
    setup: Setup,
    part: Part<Box<dyn Engine>>,
    played: Vec<Vec<(Occurrence, NoteEvent)>>,
    tape: Tape,
}

impl Session {
    /// # Errors
    /// The rig cannot play this song.
    pub fn new(song: Song, rig: Rig, setup: Setup) -> Result<Self, SessionError> {
        let setup = setup.settled();
        // Nobody is listening, so it can take as long as it needs.
        rig.launches.waits.set(Patience::Endless);
        let Ready {
            plan,
            devices,
            start,
            tape,
            buffers,
            entries,
            strips,
            levels,
            remotes,
            slowest,
            ..
        } = ready(&song, rig, &Beginning::of(&song, setup)?)?;
        let mut performance = Performance::new(&song).starting_at(setup.from);
        if let Some(looping) = setup.looping {
            performance = performance.in_loop(looping)?;
        }
        let performance = entries.picked_up(&performance, &song, start.first)?;
        let engine: Box<dyn Engine> = match setup.engine {
            Which::Live => Box::new(Live::new(plan, devices, &start, buffers)?),
            Which::Reference => Box::new(Renderer::new(plan, devices, &start, buffers)?),
        };
        let part = Part {
            engine,
            performance,
            entries,
            later: part::lanes::Later::new(start.first),
            mixer: Mixer::new(strips, levels),
            remotes,
            keeps: Keeps::new(),
            slowest,
            owed: vec![],
        };
        for remote in &part.remotes {
            remote.turn.hurry(0, Instant::now());
            remote.turn.begin();
        }
        Ok(Self {
            played: vec![vec![]; song.track_count()],
            song,
            setup,
            part,
            tape,
        })
    }

    /// Have others help to render. It sounds the same.
    pub fn hire(&self, crew: &Arc<Crew>) {
        self.part.engine.hire(crew);
    }

    /// # Errors
    /// Something could not be played exactly.
    pub fn render(&mut self, frames: u32) -> Result<(), SessionError> {
        self.render_block(frames, true)
    }

    /// A streaming export uses the same scheduler without keeping the note log.
    pub(crate) fn render_block(
        &mut self,
        frames: u32,
        log_notes: bool,
    ) -> Result<(), SessionError> {
        let end = self.next().later_by(Latency::new(frames))?;
        let end = end.later_by(Latency::new(self.setup.ahead))?;
        let played = &mut self.played;
        self.part.hand_over(&self.song, end, |track, events| {
            if log_notes {
                played[track].extend(events);
            }
        })?;
        Ok(self.part.engine.render(frames)?)
    }

    /// Launch a scene now, meaning at what is being heard now. It lands on the
    /// first allowed moment that every track in it can still reach.
    ///
    /// # Errors
    /// The scene cannot be played whole.
    pub fn launch(&mut self, scene: &Scene, quantize: Quantize) -> Result<Launch, LaunchError> {
        let (heard, parts) = (self.part.now()?, &mut [&mut self.part.performance]);
        let launch = part::launch(&self.song, heard, parts, scene, quantize)?;
        Ok(as_heard(launch, self.first()?)?)
    }

    /// Play once, on the earliest frame all the tracks can reach.
    /// A later hit can supersede the stop this one leaves behind.
    ///
    /// # Errors
    /// The group cannot start and stop together, so nothing changes.
    pub fn hit(&mut self, scene: &Scene, length: Quarters) -> Result<Launch, LaunchError> {
        let (heard, parts) = (self.part.now()?, &mut [&mut self.part.performance]);
        let launch = part::hit(&self.song, heard, parts, scene, length)?;
        Ok(as_heard(launch, self.first()?)?)
    }

    /// Turn a control now, landing the way a launch does.
    ///
    /// # Errors
    /// The control cannot follow. It stays as it was.
    pub fn turn(
        &mut self,
        control: usize,
        value: f64,
        quantize: Quantize,
    ) -> Result<Launch, TurnError> {
        self.change_control(control, Some(value), quantize)
    }

    /// Give a control back to its lane on the first possible frame
    /// at the requested quantization, just like a turn.
    ///
    /// # Errors
    /// The control is missing or the beat cannot be played.
    pub fn release(&mut self, control: usize, quantize: Quantize) -> Result<Launch, TurnError> {
        self.change_control(control, None, quantize)
    }

    /// The most recent request still held by hand, even if it has
    /// not sounded yet.
    #[must_use]
    pub fn held_control(&self, control: usize) -> Option<f64> {
        self.part.performance.held_control(control)
    }

    fn change_control(
        &mut self,
        control: usize,
        value: Option<f64>,
        quantize: Quantize,
    ) -> Result<Launch, TurnError> {
        let out_of_range = |OutOfRange| TurnError::OutOfRange;
        let heard = self.part.now().map_err(out_of_range)?;
        let parts = &mut [&mut self.part.performance];
        let launch = part::turn(&self.song, heard, parts, (control, value), quantize)?;
        let first = self.first().map_err(out_of_range)?;
        as_heard(launch, first).map_err(out_of_range)
    }

    /// The frame of the song that is heard on render frame 0.
    fn first(&self) -> Result<Occurrence, OutOfRange> {
        RenderFrame::new(0).occurrence(self.wait())
    }

    /// Repeat another part of the song as soon as possible, or none. If the song
    /// is behind that part by then, it plays on to its end. Returns the frame of
    /// the song from which that holds.
    ///
    /// # Errors
    /// The loop is too short, or it has changed too often.
    pub fn change_loop(&mut self, looping: Option<Loop>) -> Result<Occurrence, SessionError> {
        let from = self.part.free(self.setup.ahead)?;
        self.part.change_loop(from, looping)?;
        Ok(from)
    }

    /// One recording that had to fall silent because the
    /// anchors moved faster than eight file frames per output frame.
    #[must_use]
    pub fn too_fast(&self) -> Option<u64> {
        self.part.entries.too_fast.first().copied()
    }

    /// How long after it is played the song is heard, counting any run-up.
    #[must_use]
    pub const fn wait(&self) -> Latency {
        self.part.entries.wait
    }

    /// The song with everything performed up to `until` in its Arrangement.
    ///
    /// # Errors
    /// The take does not fit the song.
    pub fn capture(&self, until: Quarters) -> Result<Song, SongError> {
        self.part.performance.capture(&self.song, until)
    }

    /// Each pass of the loop up to `until`, as its own version of the song.
    ///
    /// # Errors
    /// The takes do not fit the song.
    pub fn takes(&self, until: Quarters) -> Result<Vec<Take>, SongError> {
        self.part.performance.takes(&self.song, until)
    }

    /// The next frame to be heard.
    #[must_use]
    pub fn next(&self) -> RenderFrame {
        self.part.engine.next()
    }

    #[must_use]
    pub const fn song(&self) -> &Song {
        &self.song
    }

    #[must_use]
    pub const fn performance(&self) -> &Performance {
        &self.part.performance
    }

    /// Every note handed to a track so far, counted in frames from the first beat.
    #[must_use]
    pub fn played(&self, track: usize) -> &[(Occurrence, NoteEvent)] {
        &self.played[track]
    }

    #[must_use]
    pub fn heard(&self) -> Vec<Frame> {
        self.tape
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Change the song at an exact beat, whatever the grid.
    pub(crate) fn commit(&mut self, scene: &Scene, at: Quarters) -> Result<(), SceneError> {
        self.part.performance.commit(&self.song, scene, at)
    }

    /// From a frame of the song being rendered until it reaches the speakers.
    #[must_use]
    pub fn latency(&self) -> Latency {
        self.part.entries.wait
    }

    /// How far behind the source a node hears.
    pub(crate) fn latency_at(&self, node: NodeId) -> Latency {
        let planned = self.part.engine.plan().plan().nodes.get(node.index());
        planned.map_or(Latency::ZERO, |planned| planned.input_latency)
    }

    pub(crate) fn pre_roll(&self) -> Latency {
        self.part.entries.pre_roll()
    }

    /// Leave an empty buffer for the next block, releasing the lock before any I/O.
    pub(crate) fn take(tape: &Tape, heard: &mut Vec<Frame>) {
        heard.clear();
        let mut tape = tape.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::swap(&mut *tape, heard);
    }
}

#[cfg(test)]
mod tests {
    use model::{Clip, ClipId, Note, Placement};
    use timing::{Tempo, TempoMap};

    use super::*;
    use crate::{jam, part::BLOCK};

    #[test]
    fn streaming_plays_the_same_notes_without_keeping_a_log_or_discarding_buffers() {
        let beat = Quarters::new(1, 1).unwrap();
        let note = Note {
            key: 36,
            length: beat,
            ..Note::default()
        };
        let clip = Clip::new(beat, vec![note]).unwrap();
        let placed = Placement {
            rolls: timing::Rolls::default(),
            at: Quarters::ZERO,
            offset: Quarters::ZERO,
            clip: ClipId::new(0),
            length: beat,
        };
        let tempo = TempoMap::steady(Tempo::new(48_000, 120, 1).unwrap()).unwrap();
        let song = Song::new(tempo, vec![clip], vec![vec![placed], vec![]]).unwrap();
        let make = || Session::new(song.clone(), jam([0, 0]), Setup::default()).unwrap();
        let (mut logged, mut stream) = (make(), make());
        let mut heard = Vec::with_capacity(BLOCK as usize);
        for _ in 0..10 {
            logged.render(BLOCK).unwrap();
            stream.render_block(BLOCK, false).unwrap();
            let buffer = heard.as_ptr();
            Session::take(&stream.tape, &mut heard);
            assert_eq!(stream.tape.try_lock().unwrap().as_ptr(), buffer);
            assert_eq!(
                logged.heard().last_chunk::<{ BLOCK as usize }>().unwrap(),
                &heard[..]
            );
        }
        assert_eq!(logged.played(0), [(Occurrence::new(0), NoteEvent::on(36))]);
        assert_eq!(stream.played(0), []);
    }
}
