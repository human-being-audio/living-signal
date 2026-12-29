use std::{
    collections::{BTreeMap, HashMap, HashSet},
    error::Error,
    fmt,
    sync::Arc,
};

use engine::{Outside, Processor, SETTINGS, Turn};
use project::{Device, Project, Settings, What, Within, read_beat};
use serde_json::Value;
use sound::Sound;
use timing::{Latency, NodeId, Nudge, Quarters, Tempo};

use crate::{
    Monitor, Rig, Turned,
    devices::{Air, Bass, Clipper, Ducker, Kick, Lookahead},
    drive::{self, Drive},
    monitor::Monitors,
    part::LIMITS,
    ports::{Key, Wires},
    rig::Likeness,
    synced::{Echo, Gate},
    wiring::{Wiring, brought},
};

/// The furthest that one device may look ahead.
const FURTHEST: u32 = 48_000;

/// The setting that says which track a device listens to.
const BY: &str = "by";

/// The longest echo, in quarter notes.
const LONGEST: i64 = 64;

/// The most sound that all the devices of a song may hold back or remember, in
/// frames. It is 256 MiB.
const HELD: u32 = 1 << 26;

/// The devices of a project, ready to play.
#[derive(Debug)]
pub struct Built {
    pub rig: Rig,
    /// The track and the place in its chain of each device that this program
    /// doesn't have. An effect lets the sound through, an instrument is silent.
    pub missing: Vec<(usize, usize)>,
    pub unheard: Vec<crate::Unheard>,
    /// What delays each track and by how much, longest first.
    pub latencies: Vec<Vec<(String, Latency)>>,
    /// What every device of each track is called, and how much it delays.
    pub names: Vec<Vec<(String, Latency)>>,
}

/// A device whose settings can't be played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BadDevice {
    pub track: usize,
    pub device: usize,
    pub reason: &'static str,
}

impl fmt::Display for BadDevice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            track,
            device,
            reason,
        } = self;
        write!(f, "track {track}, device {device}: {reason}")
    }
}

impl Error for BadDevice {}

/// How to address what a lane can turn. Any number, including
/// the largest, may be a plugin's own setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ControlTarget {
    Device(project::Parameter),
    Plugin(u32),
    Inactive,
}

/// Use the same vocabulary for the editor and both engines. A plugin
/// address can be known even when its instance is unavailable.
#[must_use]
pub fn control_target(on: Option<&Device>, what: &What) -> ControlTarget {
    match (on, what) {
        (Some(on), What::Number(id)) if on.is_plugin() => ControlTarget::Plugin(*id),
        (Some(on), What::Name(name)) => on
            .parameter(name)
            .map_or(ControlTarget::Inactive, ControlTarget::Device),
        _ => ControlTarget::Inactive,
    }
}

pub(crate) struct Made {
    /// The id that the song has for it.
    pub(crate) id: u64,
    name: &'static str,
    /// What asks a device that works somewhere else, and the way to have it heard.
    pub(crate) asks: Option<(Box<dyn Processor>, Turn)>,
    pub(crate) processor: Box<dyn Processor>,
    pub(crate) latency: u32,
    pub(crate) wires: Wires,
    /// What tells whether another rig has the same device.
    pub(crate) like: Option<Likeness>,
    pub(crate) split: Option<Arc<crate::racks::Strikes>>,
}

impl Made {
    fn new(name: &'static str, processor: Box<dyn Processor>) -> Self {
        Self {
            id: 0,
            name,
            asks: None,
            processor,
            latency: 0,
            wires: Wires::default(),
            like: None,
            split: None,
        }
    }

    /// How many nodes it takes.
    pub(crate) const fn nodes(&self) -> u32 {
        if self.asks.is_some() { 2 } else { 1 }
    }
}

/// Finds a device that works somewhere else, by its track and its place there.
/// `None` if it isn't there, or not yet.
pub type Find<'a> = dyn Fn(usize, usize) -> Option<Arc<Outside>> + 'a;

/// Finds a sound by its id, at the rate that is played. `None` if it isn't there, or not
/// yet, and then its clips are silent.
pub type FindSound<'a> = dyn Fn(u64) -> Option<Sound> + 'a;

/// Whether each setting is turned by one control, and no device by too many of them.
fn controls_apart(project: &Project) -> Result<(), BadDevice> {
    let (mut turned, mut counts) = (HashSet::new(), HashMap::<_, usize>::new());
    for control in &project.controls {
        let part = control.turns.part;
        let count = counts.entry(part).or_default();
        *count += 1;
        let reason = if !turned.insert(&control.turns) {
            "two controls turn the same setting"
        } else if *count > SETTINGS {
            "too many controls turn it"
        } else {
            continue;
        };
        let (track, device) = project.device_at(part).unwrap_or_default();
        return Err(BadDevice {
            track,
            device,
            reason,
        });
    }
    Ok(())
}

/// Make the devices that a project describes.
///
/// # Errors
/// One of them has settings that can't be played.
pub fn build(project: &Project, sample_rate: u32) -> Result<Built, BadDevice> {
    build_with(project, sample_rate, &|_, _| None)
}

/// The same, with devices that work somewhere else.
///
/// # Errors
/// One of them has settings that can't be played.
pub fn build_with(
    project: &Project,
    sample_rate: u32,
    find: &Find<'_>,
) -> Result<Built, BadDevice> {
    build_for(project, sample_rate, None, (find, &|_| None))
}

/// The same with sounds, and with room for the song to go this slowly later on.
///
/// # Errors
/// One of them has settings that can't be played.
pub fn build_for(
    project: &Project,
    sample_rate: u32,
    slowest: Option<Quarters>,
    (find, sounds): (&Find<'_>, &FindSound<'_>),
) -> Result<Built, BadDevice> {
    build_monitored(
        project,
        sample_rate,
        slowest,
        (find, sounds),
        &BTreeMap::new(),
    )
}

/// Build for a live player with the inputs to hear, by the id of each track.
///
/// # Errors
/// As for [`build_for`].
pub fn build_monitored(
    project: &Project,
    sample_rate: u32,
    slowest: Option<Quarters>,
    (find, sounds): (&Find<'_>, &FindSound<'_>),
    monitors: &BTreeMap<u64, Monitor>,
) -> Result<Built, BadDevice> {
    build_ready(
        project,
        sample_rate,
        slowest,
        (find, sounds),
        monitors,
        &|request| request.prepare().ok(),
    )
}

/// Build a live graph using only samples that have finished preparing.
/// Missing selections stay silent and appear in [`Built::missing`].
///
/// # Errors
/// As for [`build_for`].
pub fn build_ready(
    project: &Project,
    sample_rate: u32,
    slowest: Option<Quarters>,
    (find, sounds): (&Find<'_>, &FindSound<'_>),
    monitors: &BTreeMap<u64, Monitor>,
    ready: &crate::sampler::Ready<'_>,
) -> Result<Built, BadDevice> {
    let whole = |reason| BadDevice {
        track: 0,
        device: 0,
        reason,
    };
    // A caller can wire up a project without going through the file reader.
    for (track, source) in project.tracks.iter().enumerate() {
        let sends = source.sends.iter().map(|send| send.to);
        if sends
            .chain(source.into)
            .any(|to| to as usize >= project.tracks.len())
        {
            return Err(BadDevice {
                track,
                device: 0,
                reason: "the destination track is missing",
            });
        }
    }
    project.check_ports().map_err(whole)?;
    let unplayable = || whole("the tempo cannot be played");
    let own = project.pulse(sample_rate).map_err(|_| unplayable())?;
    let own = own.tempo.slowest();
    // Whatever keeps a length in beats needs the most room where the song is slowest.
    let slowest = slowest.map_or(own, |slowest| slowest.min(own));
    let tempo = Tempo::at_speed(sample_rate, slowest).ok_or_else(unplayable)?;
    let nudges = project.nudges(sample_rate);
    let nudges = nudges.map_err(|_| whole("a track is nudged too far"))?;

    // An engine waits until the earliest track has had its run-up.
    let run_up = nudges.iter().map(|&nudge| Nudge::new(nudge).early().get());
    let run_up = i64::from(run_up.max().unwrap_or(0));
    let shifts = nudges.iter().map(|&nudge| run_up + i64::from(nudge));
    let shifts: Vec<_> = shifts.chain([run_up]).collect();
    let playback = project.reels_by_track(sample_rate);
    let keys = crate::sampler::Bank::new(project, sounds, ready).map_err(whole)?;
    let (chains, layouts, missing) =
        chains(project, tempo, &shifts, find, monitors, &playback, &keys)?;
    let names = names(project, &chains);

    let wiring = Wiring::of(project, &chains, &layouts, monitors, playback);
    controls_apart(project)?;
    let mut controls = Vec::with_capacity(project.controls.len());
    let places = project.parts_at();
    let mut mixing = vec![0; project.tracks.len() + 1];
    for control in &project.controls {
        let nothing = || whole("there is nothing here for a control to turn");
        let place = places.get(&control.turns.part);
        let &(track, part) = place.ok_or_else(nothing)?;
        let Within::Device(device) = part else {
            if let Some(fader) = part.fader(&control.turns.what) {
                mixing[track] += 1;
                if mixing[track] > SETTINGS {
                    return Err(whole("too many controls turn one strip"));
                }
                let setting = match part {
                    Within::Send(slot) => {
                        crate::strip::SENDS + u32::try_from(slot).map_err(|_| nothing())?
                    }
                    _ => fader.id,
                };
                controls.push(Turned {
                    control: control.id.get(),
                    node: NodeId::new(wiring.stem(track)),
                    setting,
                });
            }
            continue;
        };
        let made = &chains[track][device];
        let on = project
            .strip(track)
            .and_then(|strip| strip.devices.get(device));
        // Keep the lane in the song even when this rig has nothing for it.
        let setting = match control_target(on, &control.turns.what) {
            ControlTarget::Plugin(id) if made.asks.is_some() => id,
            ControlTarget::Device(parameter) => parameter.id,
            _ => continue,
        };
        controls.push(Turned {
            control: control.id.get(),
            node: wiring.device(track, device),
            setting,
        });
    }
    let nudges = nudges.into_iter().map(Nudge::new).chain([Nudge::default()]);
    let nudges: Vec<_> = nudges.collect();
    let mut rig = wiring
        .connect(project, chains, (&nudges, &shifts), (controls, sounds))
        .map_err(whole)?;
    let mut unheard = crate::ports::unheard(project, &missing);
    crate::macros::bind(project, &wiring, &mut rig, &mut unheard).map_err(whole)?;
    let latencies = wiring.paths(&rig, &names);
    rig.note_delays(&latencies);
    Ok(Built {
        rig: Rig {
            slowest: keeps_beats(project).then_some(slowest),
            ..rig
        },
        unheard,
        missing,
        latencies,
        names,
    })
}

/// The devices of every track, and the track and place of each that is missing.
type Chains = (Vec<Vec<Made>>, Vec<project::Layout>, Vec<(usize, usize)>);

fn chains(
    project: &Project,
    tempo: Tempo,
    shifts: &[i64],
    find: &Find<'_>,
    monitors: &Monitors,
    playback: &[project::Playback],
    keys: &crate::sampler::Bank,
) -> Result<Chains, BadDevice> {
    let (mut chains, mut layouts, mut missing) = (vec![], vec![], vec![]);
    // The speakers, every send, and what adds up and turns the master are devices
    // too.
    let sends = project.tracks.iter().map(|track| track.sends.len());
    let reels = playback
        .iter()
        .filter(|has| !has.sources.is_empty())
        .count();
    let (mut count, mut held) = (sends.sum::<usize>() + reels + 3, 0_u32);
    let patches = project.patches();
    let brought = brought(project, monitors, playback);
    count += project
        .tracks
        .iter()
        .filter(|track| monitors.contains_key(&track.id.get()))
        .count();
    for (track, described) in project.strips().enumerate() {
        let layout =
            described
                .layout(track == project.tracks.len())
                .map_err(|(device, reason)| BadDevice {
                    track,
                    device,
                    reason,
                })?;
        let mut chain = vec![];
        for (device, described) in described.devices.iter().enumerate() {
            let bad = |reason| BadDevice {
                track,
                device,
                reason,
            };
            count += 1 + usize::from(described.rack.is_some() && described.is_instrument());
            if count > LIMITS.nodes {
                return Err(bad("there are too many devices"));
            }
            held = held.saturating_add(memory(described, tempo));
            if held > HELD {
                return Err(bad("the devices need too much memory"));
            }
            // A host can supply a processor by slot alone. Only a
            // version we can drive may ask for one.
            let made = if described.is_plugin() && described.has_version() {
                Ok(plugin(
                    project,
                    described,
                    patches.get(&described.id),
                    shifts[track],
                    find(track, device),
                ))
            } else {
                make(described, tempo, project.tracks.len(), shifts[track], keys)
            };
            let made = made.map_err(bad)?;
            // One that works somewhere else needs a node to ask it.
            count += made.as_ref().map_or(0, |made| made.nodes() as usize - 1);
            let can_play = layout.devices[device].instrument;
            let made = made.unwrap_or_else(|| {
                missing.push((track, device));
                let is_instrument = can_play;
                let stand_in: Box<dyn Processor> = if is_instrument {
                    Box::new(Air)
                } else {
                    Box::new(Lookahead::new(0))
                };
                Made {
                    ..Made::new("Missing", stand_in)
                }
            });
            chain.push(Made {
                id: described.id.get(),
                ..made
            });
        }
        if track < project.tracks.len() {
            // So are what turns a track, and what adds up what others bring.
            count += 1 + usize::from(layout.after_instrument == 0 || brought[track]);
            if count > LIMITS.nodes {
                return Err(BadDevice {
                    track,
                    device: chain.len(),
                    reason: "there are too many devices",
                });
            }
        }
        layouts.push(layout);
        chains.push(chain);
    }
    Ok((chains, layouts, missing))
}

/// How far the soft clipper looks ahead.
pub(crate) const CLIPPER: u32 = 31;

fn names(project: &Project, chains: &[Vec<Made>]) -> Vec<Vec<(String, Latency)>> {
    let of = |(chain, track): (&Vec<Made>, &project::Track)| {
        let named = |(made, device): (&Made, &Device)| {
            let name = device.settings.get("name").and_then(Value::as_str);
            let name = name.unwrap_or(made.name).to_owned();
            (name, Latency::new(made.latency))
        };
        chain.iter().zip(&track.devices).map(named).collect()
    };
    chains.iter().zip(project.strips()).map(of).collect()
}

/// The one that has a length in beats.
const ECHO: &str = "echo";

/// `None` is a plugin that isn't there.
fn plugin(
    project: &Project,
    described: &Device,
    patch: Option<&project::Patch>,
    shift: i64,
    outside: Option<Arc<Outside>>,
) -> Option<Made> {
    let outside = outside?;
    let wires = Wires::for_plugin(project, described, patch, outside.ports())?;
    let (ask, answer, turn) = outside.split(shift);
    Some(Made {
        wires,
        asks: Some((Box::new(ask), turn)),
        latency: outside.latency().get(),
        ..Made::new("Plugin", Box::new(answer))
    })
}

/// `None` is a device that this program doesn't have.
fn make(
    described: &Device,
    tempo: Tempo,
    tracks: usize,
    shift: i64,
    keys: &crate::sampler::Bank,
) -> Result<Option<Made>, &'static str> {
    if !described.has_version() {
        return Ok(None);
    }
    if let Some(rack) = described.rack.as_deref() {
        let made = match described.kind.as_str() {
            project::racks::EFFECT => {
                Made::new("Effect rack", Box::new(crate::racks::Parallel::new(rack)))
            }
            kind => {
                let name = if kind == project::racks::NOTES {
                    "Note rack"
                } else {
                    "Instrument rack"
                };
                let strikes = Arc::new(crate::racks::Strikes::new(shift));
                let split = crate::racks::Split::new(rack, Arc::clone(&strikes));
                Made {
                    split: Some(strikes),
                    ..Made::new(name, Box::new(split))
                }
            }
        };
        return Ok(Some(made));
    }
    let settings = &described.settings;
    let made = match described.kind.as_str() {
        "sampler" if described.reading.is_none() && described.accepts_sample() => {
            Made::new("Sampler", Box::new(Air))
        }
        "sampler" => {
            return Ok(keys
                .player(described, tempo.sample_rate())
                .map(|(sampler, like)| Made {
                    like: Some(like),
                    ..Made::new("Sampler", Box::new(sampler))
                }));
        }
        "kick" => Made::new("Kick", Box::<Kick>::default()),
        "bass" => Made::new("Bass", Box::<Bass>::default()),
        "drive" => {
            let drive = Drive::new(described.sound);
            Made {
                latency: drive::LATENCY,
                ..Made::new("Drive", Box::new(drive))
            }
        }
        "gate" => Made::new("Gate", Box::<Gate>::default()),
        "lookahead" => {
            let frames = count(settings, "frames").filter(|&frames| frames <= FURTHEST);
            let latency = frames.ok_or("it needs from 0 to 48000 frames")?;
            Made {
                latency,
                ..Made::new("Lookahead", Box::new(Lookahead::new(latency)))
            }
        }
        ECHO => {
            let long = echo(settings, tempo);
            let (beats, room) = long.ok_or("an echo lasts from one frame to 64 beats")?;
            Made::new("Echo", Box::new(Echo::new(beats, room)))
        }
        "ducker" => {
            if settings.contains_key(BY) {
                let by = described.listens_to().map(|track| track as usize);
                let by = by.filter(|&track| track < tracks);
                Made {
                    wires: Wires {
                        keys: vec![Key::Before(
                            by.ok_or("there is no such track to listen to")?,
                        )],
                        outputs: vec![],
                    },
                    ..Made::new("Ducker", Box::<Ducker>::default())
                }
            } else {
                // Nothing to listen to is nothing to duck.
                Made::new("Ducker", Box::new(Lookahead::new(0)))
            }
        }
        "soft clipper" => Made {
            latency: CLIPPER,
            ..Made::new("Soft clipper", Box::new(Clipper::new(CLIPPER)))
        },
        _ => return Ok(None),
    };
    // Which track it listens to makes no difference to the device itself.
    let settings = settings
        .iter()
        .filter(|(name, _)| *name != BY && described.parameter(name).is_none());
    let settings: Vec<_> = settings.collect();
    let Device { kind, sound, .. } = described;
    let (room, hears) = (memory(described, tempo), !made.wires.keys.is_empty());
    let made_from = format!("{kind} {sound} {room} {hears} {settings:?}");
    Ok(Some(Made {
        like: Some(Likeness {
            id: described.id.get(),
            made_from,
        }),
        ..made
    }))
}

/// Whether anything in a project keeps a length in beats, and so has only so much
/// room for slow tempos.
#[must_use]
pub fn keeps_beats(project: &Project) -> bool {
    let mut devices = project.strips().flat_map(|strip| &strip.devices);
    devices.any(|device| device.kind == ECHO)
}

/// How many frames a device will keep. It is known before any are made room for.
fn memory(described: &Device, tempo: Tempo) -> u32 {
    let settings = &described.settings;
    let frames = match described.kind.as_str() {
        "lookahead" => count(settings, "frames").filter(|&frames| frames <= FURTHEST),
        ECHO => echo(settings, tempo).map(|(_, room)| room),
        _ => None,
    };
    frames.unwrap_or(0)
}

fn count(settings: &Settings, name: &str) -> Option<u32> {
    u32::try_from(settings.get(name)?.as_u64()?).ok()
}

/// How long an echo is in beats, and the first frame at or after that at the slowest
/// tempo it can have.
fn echo(settings: &Settings, tempo: Tempo) -> Option<(Quarters, u32)> {
    let beats = settings.get("beats").and_then(Value::as_str)?;
    let beats = read_beat(beats)?;
    let sensible = beats > Quarters::ZERO && beats <= Quarters::new(LONGEST, 1)?;
    let frames = tempo.frame_at(beats).ok()?.get();
    // At the slowest tempo 64 beats would take over an hour.
    let most = i64::from(tempo.sample_rate()) * 30;
    let frames = u32::try_from(frames).ok();
    let frames = frames.filter(|&frames| sensible && i64::from(frames) <= most)?;
    Some((beats, frames))
}
