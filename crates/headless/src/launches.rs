//! A scene can go while a clip it launched still plays. Only the player
//! knows what has been launched. Finish preparing its reels before handing
//! the new devices to either engine.

use std::collections::{HashMap, HashSet};

use model::{Performance, Song, Source::Launcher};
use project::{Playback, Project};
use sound::Sound;
use timing::{Connection, Latency, NodeId, Nudge, Occurrence};

use crate::{
    FindSound, ReelInfo, Rig, SessionError,
    devices::Sum,
    reel::{Reel, Table, Waits},
    rig::{Likeness, Own, add, output},
};

/// Where an extra source would have entered the track.
#[derive(Clone, Copy)]
pub(crate) enum Join {
    /// The port after any sends but before a live input.
    Sum { node: u32, place: usize },
    /// An instrument that had the track to itself. It needs a sum now.
    Instrument(u32),
}

#[derive(Clone, Copy)]
pub(crate) struct Site {
    pub(crate) join: Join,
    pub(crate) nudge: Nudge,
    pub(crate) shift: i64,
}

/// One shared handle per available file. No audio is copied. Dropped as
/// soon as the rig has been prepared.
#[derive(Default)]
pub(crate) struct Launches {
    files: HashMap<u64, Sound>,
    pub(crate) sites: HashMap<u64, Site>,
    /// How long the reels of this rig wait for a disk.
    pub(crate) waits: Waits,
}

impl Launches {
    pub(crate) fn new(project: &Project, find: &FindSound<'_>) -> Self {
        let sped = project.sped_sounds();
        let ready = project.heard_sounds().filter_map(|file| {
            let id = file.id.get();
            let sound = find(id)?;
            // Keep a physical source for any launch that needs it, never
            // just because an ordinary clip had a speed preview.
            let view = if sped.contains(&file.id) {
                sound
            } else {
                sound.playback_only()
            };
            Some((id, view))
        });
        Self {
            files: ready.collect(),
            sites: HashMap::new(),
            waits: Waits::default(),
        }
    }

    fn reel(&self, table: &Table) -> Result<(Reel, String), &'static str> {
        let (reel, made_from) = Reel::prepare(table, &|id| self.files.get(&id).cloned())?;
        Ok((reel.waiting(&self.waits), made_from))
    }
}

/// Count each clip once, even if a scene has been launched many times.
/// Include the part of the past that new devices might play to warm up.
fn wanted(song: &Song, performance: &Performance, track: usize, frame: Occurrence) -> Playback {
    let mut clips = HashSet::new();
    if let Launcher(clip) = performance.source_at(track, frame).0 {
        clips.insert(clip);
    }
    for next in performance.switches_after(track, frame) {
        if let Launcher(clip) = next.to {
            clips.insert(clip);
        }
    }
    let mut table = Playback::default();
    let cuts = clips
        .into_iter()
        .filter_map(|clip| song.clip(clip))
        .flat_map(model::Clip::cuts);
    for cut in cuts {
        table.insert(cut);
    }
    table
}

impl Rig {
    pub(crate) fn add_reel(
        &mut self,
        track: u64,
        (nudge, shift): (Nudge, i64),
        table: Table,
    ) -> Result<u32, &'static str> {
        let (reel, made_from) = self.launches.reel(&table)?;
        let grooves = reel.grooves();
        let made = (Some(0), Box::new(reel) as _);
        let at = add(&mut self.graph, &mut self.devices, nudge, &[], made);
        let node = NodeId::new(at);
        self.reels.push(ReelInfo {
            track,
            node,
            table,
            grooves,
            waits: self.launches.waits.clone(),
        });
        self.owns.push(Own {
            node,
            shift,
            on_stage: None,
            like: Likeness {
                id: track,
                made_from,
            },
        });
        Ok(at)
    }

    pub(crate) fn include_launches(
        &mut self,
        song: &Song,
        performance: &Performance,
        earliest: Occurrence,
    ) -> Result<(), SessionError> {
        if self.launches.sites.is_empty() {
            return Ok(());
        }
        let numbered: HashMap<_, _> = self
            .reels
            .iter()
            .enumerate()
            .map(|(i, r)| (r.track, i))
            .collect();
        for track in 0..song.track_count() {
            let id = song.track_id(track);
            let Some(&site) = self.launches.sites.get(&id) else {
                continue;
            };
            // A source can run earlier than its output, never later.
            let late = i64::from(site.nudge.late().get());
            let from = Occurrence::new(earliest.get().saturating_sub(late));
            let keys = wanted(song, performance, track, from);
            if keys.sources.is_empty() {
                continue;
            }
            if let Some(&i) = numbered.get(&id) {
                let on = &mut self.reels[i];
                if !on.table.include(keys) {
                    continue;
                }
                let (reel, made_from) = self
                    .launches
                    .reel(&on.table)
                    .map_err(|_| SessionError::OutOfRange)?;
                let device = self
                    .devices
                    .get_mut(on.node.index())
                    .ok_or(SessionError::WrongTracks)?;
                let own = self
                    .owns
                    .iter_mut()
                    .find(|own| own.node == on.node)
                    .ok_or(SessionError::WrongTracks)?;
                own.like.made_from = made_from;
                on.grooves = reel.grooves();
                *device = Box::new(reel);
            } else {
                let at = self
                    .add_reel(id, (site.nudge, site.shift), Table::new(keys))
                    .map_err(|_| SessionError::OutOfRange)?;
                self.connect_reel(site, at)?;
            }
        }
        Ok(())
    }

    fn connect_reel(&mut self, site: Site, at: u32) -> Result<(), SessionError> {
        match site.join {
            Join::Sum { node, place } => {
                let sum = self
                    .graph
                    .nodes
                    .get_mut(node as usize)
                    .ok_or(SessionError::WrongTracks)?;
                if place > sum.inputs.len() {
                    return Err(SessionError::WrongTracks);
                }
                sum.inputs.insert(
                    place,
                    Connection {
                        from: output(at),
                        transfer: Latency::ZERO,
                    },
                );
            }
            Join::Instrument(before) => {
                let made = (Some(0), Box::new(Sum) as _);
                let sum = add(
                    &mut self.graph,
                    &mut self.devices,
                    site.nudge,
                    &[before, at],
                    made,
                );
                // A sidechain listening before the fader hears the file too.
                for node in &mut self.graph.nodes[..sum as usize] {
                    for wire in &mut node.inputs {
                        if wire.from == output(before) {
                            wire.from = output(sum);
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
