use std::{collections::VecDeque, ops::ControlFlow, sync::Arc};

use engine::{Crew, Frame, RenderError};
use model::{Action, Scene, Song};
use timing::{Connection, Latency, Node, NodeId, Nudge, OutOfRange, ProjectFrame, Quarters};

use crate::{
    Rig, Session, SessionError, Setup, Tape,
    devices::{Meters, Speakers},
    part::BLOCK,
};

/// Below this, about -100 dB, nothing counts as sounding.
const SILENCE: f32 = 0.000_01;

/// How long everything has to stay silent before a tail is over. An echo can
/// leave gaps.
const QUIET_SECONDS: u32 = 2;

/// The longest tail that is waited for.
const TAIL_SECONDS: u32 = 30;

/// An early stem can already have another echo on tape when the mix is still
/// deciding whether a gap ended the tail. Keep one flag per frame until every
/// output has reached it, at most a block plus the difference in their waits.
struct Tail {
    next: usize,
    sounded: usize,
    ahead: VecDeque<bool>,
}

impl Tail {
    fn hear(&mut self, first: usize, sound: &[Frame]) {
        let skip = self.next.saturating_sub(first);
        let Some(sound) = sound.get(skip..) else {
            return;
        };
        let from = first.saturating_sub(self.next);
        let needed = from + sound.len();
        if needed > self.ahead.len() {
            self.ahead.resize(needed, false);
        }
        for (loud, frame) in self.ahead.iter_mut().skip(from).zip(sound) {
            *loud |= frame.iter().any(|side| side.abs() > SILENCE);
        }
    }

    /// Whether the tail hit the limit, or `None` while it is still sounding.
    fn ended(&mut self, written: usize, quiet: usize, limit: usize) -> Option<bool> {
        let count = written.min(limit).saturating_sub(self.next);
        for loud in self.ahead.drain(..count) {
            self.next += 1;
            if loud {
                self.sounded = self.next;
            } else if self.next - self.sounded == quiet {
                return Some(false);
            }
        }
        (self.next == limit).then_some(true)
    }
}

/// A finished render. The mix and the stems start together and are equally long.
#[derive(Clone, Debug, PartialEq)]
pub struct Export {
    pub mix: Vec<Frame>,
    /// Each track as it reaches the master, with whatever other tracks did to
    /// it. Before the master, they add up to the mix.
    pub stems: Vec<Vec<Frame>>,
    /// Frames before the song's first beat, when a track is nudged early.
    pub run_up: u32,
    /// Something was still sounding when the export gave up waiting for it.
    pub rings_on: bool,
}

/// How an export went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rendered {
    /// How long the mix and every stem are, in frames.
    pub frames: usize,
    /// Frames before the song's first beat, when a track is nudged early.
    pub run_up: u32,
    /// Something was still sounding when the export gave up waiting for it.
    pub rings_on: bool,
}

/// Render the Arrangement up to `until` and let it ring out, with the same
/// engine and devices that play it.
///
/// # Errors
/// The rig cannot play this song.
pub fn export(song: &Song, rig: Rig, until: Quarters) -> Result<Export, SessionError> {
    let mut tracks = vec![vec![]; rig.stems.len() + 1];
    let rendered = render(song, rig, until, None, |index, sound| {
        tracks[index].extend_from_slice(sound);
        ControlFlow::Continue(())
    })?;
    // It is never broken off.
    let Rendered {
        frames,
        run_up,
        rings_on,
    } = rendered.ok_or(OutOfRange)?;
    for track in &mut tracks {
        track.truncate(frames);
    }
    let mut tracks = tracks.into_iter();
    let mix = tracks.next().unwrap_or_default();
    Ok(Export {
        mix,
        stems: tracks.collect(),
        run_up,
        rings_on,
    })
}

/// The same, a piece at a time, and others may help. `write` gets the mix as number 0 and then each
/// stem. They can go on for longer than they turn out to be, so whatever comes
/// after the end has to be cut off. `None` if `write` broke it off.
///
/// # Errors
/// The rig cannot play this song, or one of its devices failed.
pub fn render(
    song: &Song,
    mut rig: Rig,
    until: Quarters,
    crew: Option<&Arc<Crew>>,
    mut write: impl FnMut(usize, &[Frame]) -> ControlFlow<()>,
) -> Result<Option<Rendered>, SessionError> {
    let mut outputs = vec![(rig.speakers, rig.tape.clone())];
    for from in rig.stems.clone() {
        let count = u32::try_from(rig.graph.nodes.len()).map_err(|_| OutOfRange)?;
        let (tap, tape) = (NodeId::new(count), Tape::default());
        let inputs = vec![Connection {
            from,
            transfer: Latency::ZERO,
        }];
        rig.graph.nodes.push(Node {
            waits: Latency::ZERO,
            inputs,
            outputs: vec![],
            nudge: Nudge::default(),
        });
        rig.devices.push(Box::new(Speakers {
            tape: tape.clone(),
            meters: Meters::new(Arc::default(), 0),
        }));
        outputs.push((tap, tape));
    }
    let mut session = Session::new(song.clone(), rig, Setup::default())?;
    session.stop_all_at(until)?;
    if let Some(crew) = crew {
        session.hire(crew);
    }

    let run_up = session.pre_roll();
    let length = song
        .tempo()
        .frame_at(until)?
        .get()
        .checked_add(run_up.get().into());
    let length = usize::try_from(length.ok_or(OutOfRange)?).map_err(|_| OutOfRange)?;
    let rate = song.tempo().sample_rate() as usize;
    let quiet = QUIET_SECONDS as usize * rate;
    let limit = length
        .checked_add(TAIL_SECONDS as usize * rate)
        .ok_or(OutOfRange)?;

    // Each output has its own wait, and it is taken off once.
    let waits: Vec<_> = outputs
        .iter()
        .map(|&(node, _)| session.latency_at(node))
        .collect();
    let mut written = vec![0_usize; outputs.len()];
    let mut tail = Tail {
        next: length,
        sounded: length,
        ahead: VecDeque::new(),
    };
    let mut heard = Vec::with_capacity(BLOCK as usize);
    let rings_on = loop {
        if let Err(why) = session.render_block(BLOCK, false) {
            return Err(session.located(why));
        }
        if let Some(id) = session.too_fast() {
            return Err(SessionError::TooFast(id));
        }
        let rendered = usize::try_from(session.next().get()).map_err(|_| OutOfRange)?;
        let tracks = outputs.iter().zip(&waits).zip(&mut written).enumerate();
        for (index, (((_, tape), wait), written)) in tracks {
            Session::take(tape, &mut heard);
            let skip = (wait.get() as usize + heard.len()).saturating_sub(rendered);
            let new = heard.get(skip..).unwrap_or_default();
            tail.hear(*written, new);
            *written = written.checked_add(new.len()).ok_or(OutOfRange)?;
            if write(index, new).is_break() {
                return Ok(None);
            }
        }
        let shortest = written.iter().copied().min().unwrap_or(0);
        if let Some(cut) = tail.ended(shortest, quiet, limit) {
            break cut;
        }
    };
    Ok(Some(Rendered {
        frames: tail.sounded,
        run_up: run_up.get(),
        rings_on,
    }))
}

impl Session {
    /// Say where in the song a device failed, to the block. It hears the song later
    /// than it is played, and the run-up comes before its first beat.
    fn located(&self, why: SessionError) -> SessionError {
        let SessionError::Render(RenderError::NotANumber { node }) = why else {
            return why;
        };
        let waits = self.latency_at(node).plus(self.pre_roll());
        let frame = waits.and_then(|waits| self.next().occurrence(waits));
        let frame = frame.map_or(0, |frame| frame.get().max(0));
        let at = self.song().tempo().quarters_at(ProjectFrame::new(frame));
        SessionError::Failed { node, at }
    }

    fn stop_all_at(&mut self, until: Quarters) -> Result<(), SessionError> {
        let stop = Scene(vec![Action::Stop; self.song().track_count()]);
        self.commit(&stop, until)
            .map_err(|_| SessionError::OutOfRange)
    }
}
