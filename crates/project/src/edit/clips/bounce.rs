//! Make a recording where the selected clips were. Use the same joins
//! as playback, and take the sound before the track's first effect.

use std::collections::{BTreeSet, HashMap, HashSet};

use timing::{ProjectFrame, Quarters, TempoMap};

use crate::{Clip, Cut, Device, Id, Placement, Project, Reading, Sound, Track};

type Placed = (usize, Placement);
const SELECT: &str = "Select the clips to bounce";
const RANGE: &str = "Try bouncing a shorter selection";
const MISSING: &str = "A selected clip is missing some sound";
const FILE: &str = "The recording did not fit the clips";

/// A fixed selection on one version of a song. The song is only
/// changed once there is a checked recording for every track.
#[derive(Debug)]
pub struct Bounce {
    before: Project,
    selected: Vec<Placed>,
    tempo: TempoMap,
    spans: Vec<Span>,
}

#[derive(Debug)]
struct Span {
    track: usize,
    pieces: Vec<Placement>,
    at: Quarters,
    until: Quarters,
    next: Option<Quarters>,
    first: u64,
    end: u64,
    /// The note devices, instrument and all their children.
    instrument: usize,
}

/// A song for the ordinary offline engine. Keep its time from zero.
/// Write from `first` to the end of the release.
#[derive(Debug)]
pub struct BounceSource {
    pub project: Project,
    pub first: u64,
    pub end: u64,
    pub until: Quarters,
    pub name: String,
}

impl Project {
    /// Plan one source recording on each selected track.
    ///
    /// # Errors
    /// The selection is stale, splits a run, covers music it would
    /// replace, or has no sound to print.
    pub fn bounce(&self, selected: &[Placed], rate: u32) -> Result<Bounce, &'static str> {
        if selected.is_empty() || !self.still_selected(selected) {
            return Err(SELECT);
        }
        let tempo = self.pulse(rate).map_err(|_| RANGE)?.tempo;
        let ids: HashSet<_> = selected.iter().map(|&(track, p)| (track, p.id)).collect();
        let tracks: BTreeSet<_> = selected.iter().map(|&(i, _)| i).collect();
        let parts = tracks.into_iter().map(|i| self.span(i, &ids, &tempo));
        let spans: Vec<_> = parts.collect::<Result<_, _>>()?;
        if spans.iter().map(|span| span.pieces.len()).sum::<usize>() != selected.len() {
            return Err(SELECT);
        }
        Ok(Bounce {
            before: self.clone(),
            selected: selected.to_vec(),
            tempo,
            spans,
        })
    }

    fn span(
        &self,
        track: usize,
        ids: &HashSet<(usize, Id)>,
        tempo: &TempoMap,
    ) -> Result<Span, &'static str> {
        let strip = self.tracks.get(track).ok_or(SELECT)?;
        let order = Placement::in_time(&strip.placements);
        let overlaps =
            |pair: &[Placement]| pair[0].played().end().is_none_or(|end| end > pair[1].at);
        if order.windows(2).any(overlaps) {
            return Err("Separate the overlapping clips first");
        }
        let mut pieces = vec![];
        let mut next = None;
        for (run, _) in self.runs(&order) {
            let count = run.iter().filter(|p| ids.contains(&(track, p.id))).count();
            if count == 0 {
                if !pieces.is_empty() {
                    next.get_or_insert(run[0].at);
                }
                continue;
            }
            if count != run.len() {
                return Err("Select all the joined pieces of the clip");
            }
            if next.is_some() {
                return Err("Select the clips in between too");
            }
            pieces.extend_from_slice(run);
        }
        let at = pieces.first().ok_or(SELECT)?.at;
        let until = pieces.last().and_then(|p| p.played().end()).ok_or(RANGE)?;
        let frame = |beat| {
            tempo
                .frame_at(beat)
                .ok()
                .and_then(|f| u64::try_from(f.get()).ok())
                .ok_or(RANGE)
        };
        let (first, end) = (frame(at)?, frame(until)?);
        if first >= end {
            return Err("Select at least one frame of sound");
        }
        let (mut notes, mut sound) = (false, false);
        for p in &pieces {
            let clip = self.clips.get(p.clip as usize).ok_or(SELECT)?;
            notes |= !clip.notes.is_empty();
            sound |= !clip.sounds.is_empty();
        }
        if notes && !strip.devices.first().is_some_and(Device::is_instrument) {
            return Err("Add an instrument to play the notes first");
        }
        let instrument = if notes {
            strip
                .layout(false)
                .map_err(|(_, why)| why)?
                .after_instrument
        } else {
            0
        };
        let inside = &strip.devices[..instrument];
        if inside
            .iter()
            .any(|d| !d.inputs.is_empty() || d.listens_to().is_some())
            || self.strips().any(|track| {
                track
                    .inputs
                    .routes()
                    .any(|wire| inside.iter().any(|d| d.id == wire.part))
            })
        {
            return Err(
                "Disconnect the instrument’s extra inputs and outputs before bouncing its notes",
            );
        }
        if !notes && !sound {
            return Err("Select clips with notes or sound");
        }
        Ok(Span {
            track,
            pieces,
            at,
            until,
            next,
            first,
            end,
            instrument,
        })
    }
}

impl Bounce {
    /// Include every plugin inside a playing instrument, including
    /// its effects, leaving the ones after the join alone.
    pub fn plugins(&self) -> impl Iterator<Item = u64> + '_ {
        self.spans.iter().flat_map(move |span| {
            (0..span.instrument).filter_map(move |i| self.before.plugged(span.track, i))
        })
    }

    /// Prepare one track at a time. Even a clip that is placed many
    /// times needs only one reference to its notes and cuts.
    pub fn sources(
        &self,
    ) -> impl ExactSizeIterator<Item = Result<BounceSource, &'static str>> + '_ {
        self.spans
            .iter()
            .map(|span| span.source(&self.before, self.tempo.sample_rate()))
    }

    /// The complete edit, including the new selection.
    ///
    /// # Errors
    /// No file for a track, an inexact end, a tail that reaches other
    /// music, or any placement that would not fit.
    pub fn finish(&self, files: &[Sound]) -> Result<(Project, Vec<Placed>), &'static str> {
        if files.len() != self.spans.len() {
            return Err(FILE);
        }
        let mut song = self.before.clone();
        let mut after = Vec::with_capacity(files.len());
        for (span, file) in self.spans.iter().zip(files) {
            let length = span.length(file, &self.tempo)?;
            let clip = u32::try_from(song.clips.len()).map_err(|_| RANGE)?;
            let cut = Cut {
                number: 1,
                reading: Reading::new(song.add_sound(file), 0),
                ..Cut::default()
            };
            song.clips.push(Clip {
                name: file.name.clone(),
                length,
                sounds: vec![cut],
                numbers: 1,
                ..Clip::default()
            });
            after.push((
                span.track,
                Placement {
                    clip,
                    at: span.at,
                    length,
                    ..Placement::default()
                },
            ));
        }
        if !song.replace_selected(&self.selected, &after) {
            return Err(FILE);
        }
        Ok((song, after))
    }
}

impl Span {
    fn source(&self, before: &Project, rate: u32) -> Result<BounceSource, &'static str> {
        let old = &before.tracks[self.track];
        let mut track = Track {
            id: old.id,
            name: old.name.clone(),
            placements: self.pieces.clone(),
            ..Track::default()
        };
        let mut indices = vec![];
        let mut copied = HashMap::new();
        for p in &mut track.placements {
            let index = copied.entry(p.clip).or_insert_with(|| {
                indices.push(p.clip as usize);
                indices.len() - 1
            });
            p.clip = u32::try_from(*index).map_err(|_| RANGE)?;
        }
        let mut project = Project {
            speed: before.speed,
            tempos: before.tempos.clone(),
            meters: before.meters.clone(),
            clips: before.clips.only(&indices),
            sounds: before.sounds.clone(),
            maps: before.maps.clone(),
            ..Project::default()
        };
        if self.instrument > 0 {
            track.devices = old.devices[..self.instrument].to_vec();
            let ids: HashSet<_> = track
                .devices
                .iter()
                .flat_map(Device::destinations)
                .collect();
            let lanes = before
                .controls
                .iter()
                .filter(|c| ids.contains(&c.turns.part));
            project.controls = lanes.cloned().collect();
        }
        project.tracks.push(track);
        {
            let prepare = project.prepare_cuts(rate);
            let mut cuts = project.clips.iter().flat_map(|clip| &clip.sounds);
            if cuts.any(|cut| prepare(cut).is_none()) {
                return Err(MISSING);
            }
        }
        let name = super::one_line(&format!("Bounce {}", old.name));
        Ok(BounceSource {
            project,
            first: self.first,
            end: self.end,
            until: self.until,
            name,
        })
    }

    fn length(&self, file: &Sound, tempo: &TempoMap) -> Result<Quarters, &'static str> {
        if file.rate != tempo.sample_rate() || file.channels != 2 {
            return Err(FILE);
        }
        let last = self.first.checked_add(file.frames).ok_or(RANGE)?;
        if last < self.end {
            return Err(FILE);
        }
        // No release: retain the exact beat, even when it is between frames.
        let end = if last == self.end {
            self.until
        } else {
            let frame = ProjectFrame::new(i64::try_from(last).map_err(|_| RANGE)?);
            let beat = tempo.quarters_at(frame);
            if tempo.frame_at(beat) != Ok(frame) {
                return Err(RANGE);
            }
            beat
        };
        if self.next.is_some_and(|next| end > next) {
            return Err("Leave room after the clips for the instrument to ring out");
        }
        let length = end.minus(self.at).map_err(|_| RANGE)?;
        if self.at.plus(length) != Ok(end) {
            return Err(RANGE);
        }
        Ok(length)
    }
}
