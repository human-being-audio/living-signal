//! A one-shot is two ordinary switches. A later launch supersedes both
//! on exactly the tracks that it takes over. Capture needs no special case.

use model::{Action, Performance, Scene, Song};
use timing::{Launch, Occurrence, OutOfRange, Quarters};

use crate::{LaunchError, Quantize};

pub(crate) fn hit(
    song: &Song,
    heard: Occurrence,
    parts: &mut [&mut Performance],
    start: &Scene,
    length: Quarters,
) -> Result<Launch, LaunchError> {
    if !model::Clip::long_enough(length) {
        return Err(LaunchError::OutOfRange);
    }
    let shared: Vec<_> = parts.iter().map(|part| &**part).collect();
    let launch = super::would_land(song, heard, &shared, start, Quantize::Off)?;
    let at = launch.position;
    let until = at.plus(length)?;
    let stop = Scene(
        start
            .0
            .iter()
            .map(|action| match action {
                Action::Launch(_) => Action::Stop,
                Action::Stop | Action::Leave | Action::BackToArrangement => Action::Leave,
            })
            .collect(),
    );
    // Neither the route nor the handover moves when a switch is added.
    for part in &shared {
        let frame = part.can_commit(song, start, at)?;
        let end = part.can_commit(song, &stop, until)?;
        if frame.get() != launch.frame.get() || end <= frame {
            return Err(OutOfRange.into());
        }
    }
    for part in parts {
        part.commit(song, start, at)?;
        part.commit(song, &stop, until)?;
    }
    Ok(launch)
}
