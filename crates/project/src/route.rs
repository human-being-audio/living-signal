//! Where tracks go, and what of that is heard.

use crate::{Device, Id, Mix, Project, Track};

/// What a track gives to another one on the way.
/// Two are equal if they give the same, whoever they are.
#[derive(Clone, Copy, Debug, Default)]
pub struct Send {
    pub id: Id,
    /// The track that gets it.
    pub to: u32,
    /// In decibels.
    pub volume: f32,
    /// It is taken before the track's own volume and pan, and they leave it alone.
    pub before_volume: bool,
}

impl PartialEq for Send {
    fn eq(&self, other: &Self) -> bool {
        let says = |on: &Self| (on.to, on.volume, on.before_volume);
        says(self) == says(other)
    }
}

/// Something in the mix that is turned up and down, wherever it is in the song.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Strip {
    Track(Id),
    /// Everything together.
    Mix,
    Send {
        from: Id,
        id: Id,
    },
}

impl Project {
    /// Every track, and then the master. Whatever counts tracks counts it last.
    pub fn strips(&self) -> impl Iterator<Item = &Track> {
        self.tracks.iter().chain([&self.master])
    }

    /// A track, or the master if it is asked for the one after the last.
    #[must_use]
    pub fn strip(&self, at: usize) -> Option<&Track> {
        self.strips().nth(at)
    }

    /// A track, or the master if none is meant.
    #[must_use]
    pub fn track_or_master(&self, track: Option<usize>) -> Option<&Track> {
        track.map_or(Some(&self.master), |track| self.tracks.get(track))
    }

    pub(crate) fn strip_mut(&mut self, at: usize) -> Option<&mut Track> {
        if at == self.tracks.len() {
            return Some(&mut self.master);
        }
        self.tracks.get_mut(at)
    }

    /// The tracks that are there to be given shares: those that are given some, and
    /// those that have nothing of their own to play and nothing in them.
    #[must_use]
    pub fn returns(&self) -> Vec<usize> {
        // One look at every track is enough for all of them.
        let (mut groups, mut given) = (vec![false; self.tracks.len()], vec![]);
        given.clone_from(&groups);
        for track in &self.tracks {
            if let Some(group) = track.into.and_then(|into| groups.get_mut(into as usize)) {
                *group = true;
            }
            for send in &track.sends {
                if let Some(given) = given.get_mut(send.to as usize) {
                    *given = true;
                }
            }
        }
        let is_empty = |track: &Track| {
            let instrument = |device: &Device| device.is_instrument();
            track.inputs.is_empty()
                && track.placements.is_empty()
                && !track.devices.first().is_some_and(instrument)
        };
        let all = self.tracks.iter().enumerate();
        let returns = all.filter(|&(at, track)| given[at] || is_empty(track) && !groups[at]);
        returns.map(|(at, _)| at).collect()
    }

    /// How much of a track another one is given, in decibels, if any.
    #[must_use]
    pub fn send(&self, track: usize, to: usize) -> Option<Send> {
        let sends = &self.tracks.get(track)?.sends;
        sends.iter().copied().find(|send| send.to as usize == to)
    }

    /// The tracks that a track goes to, if they are there. Going to none is going
    /// to the master.
    pub(crate) fn ways(&self, track: usize) -> impl Iterator<Item = usize> {
        let track = self.tracks.get(track).into_iter();
        track.flat_map(|track| {
            let sends = track.sends.iter().map(|send| send.to);
            track.into.into_iter().chain(sends).map(|to| to as usize)
        })
    }

    /// Whether adding the reverse connection would close a loop.
    #[must_use]
    pub fn reaches(&self, from: usize, to: usize) -> bool {
        from == to || self.reached_from(from).get(to) == Some(&true)
    }

    /// The tracks reached by audio from this one, including itself.
    #[must_use]
    pub fn reached_from(&self, from: usize) -> Vec<bool> {
        let mut reached = vec![false; self.tracks.len()];
        if let Some(start) = reached.get_mut(from) {
            *start = true;
        }
        grow(&mut reached, &self.dependencies());
        reached
    }

    /// Which tracks already feed this one. An output menu needs
    /// every answer, so walk backwards just once.
    #[must_use]
    pub fn feeding(&self, track: usize) -> Vec<bool> {
        let mut incoming = vec![vec![]; self.tracks.len()];
        for (from, ways) in self.dependencies().into_iter().enumerate() {
            for to in ways {
                if let Some(inputs) = incoming.get_mut(to) {
                    inputs.push(from);
                }
            }
        }
        let mut all = vec![false; incoming.len()];
        if let Some(here) = all.get_mut(track) {
            *here = true;
        }
        grow(&mut all, &incoming);
        all
    }

    /// Whether every track goes somewhere that is there, and not round and round.
    pub(crate) fn check_ways(&self) -> Result<(), String> {
        let count = self.tracks.len();
        for (at, track) in self.tracks.iter().enumerate() {
            if self.ways(at).any(|to| to >= count) {
                return Err(format!("track {at} goes into one that is not there"));
            }
            let mut volumes = track.sends.iter().map(|send| send.volume);
            if !volumes.all(|volume| (Mix::QUIETEST..=Mix::LOUDEST).contains(&volume)) {
                return Err(format!("track {at} sends more than it can"));
            }
        }
        let ways: Vec<Vec<_>> = (0..count).map(|from| self.ways(from).collect()).collect();
        if crate::connect::circular(&ways) {
            return Err("the tracks go round in a circle".into());
        }
        Ok(())
    }

    /// Check built-in sidechains even in songs with no plugin ports.
    /// Leave the master's inputs out. Nothing can listen to the master.
    pub(crate) fn check_keys(&self) -> Result<(), &'static str> {
        let mut keys =
            self.tracks
                .iter()
                .enumerate()
                .flat_map(|(at, track)| {
                    track.devices.iter().filter_map(move |device| {
                        device.listens_to().map(|from| (from as usize, at))
                    })
                })
                .peekable();
        if keys.peek().is_none() {
            return Ok(());
        }
        let mut ways: Vec<Vec<_>> = (0..self.tracks.len())
            .map(|at| self.ways(at).collect())
            .collect();
        for (from, to) in keys {
            ways.get_mut(from)
                .ok_or("There is no such track to listen to")?
                .push(to);
        }
        if crate::connect::circular(&ways) {
            return Err("Tracks can't listen to each other in a circle");
        }
        Ok(())
    }

    /// What each side of every track is multiplied by where it goes on, then of
    /// the master, and then of every send, track by track.
    ///
    /// While any track is soloed, a way from one track to another is only open if
    /// it leads to a soloed one or comes from there. What is in a group is soloed
    /// with it.
    #[must_use]
    pub fn gains(&self) -> Vec<[f32; 2]> {
        self.mixed().into_iter().map(|(_, gains)| gains).collect()
    }

    /// Which tracks lead to a solo and which come from one, when there is a solo.
    fn solos(&self) -> Option<(Vec<bool>, Vec<bool>)> {
        let count = self.tracks.len();
        if !self.tracks.iter().any(|track| track.mix.soloed) {
            return None;
        }
        let mut chosen: Vec<_> = self.tracks.iter().map(|track| track.mix.soloed).collect();
        let mut previous = vec![vec![]; count];
        for (from, track) in self.tracks.iter().enumerate() {
            if let Some(group) = track.into.and_then(|n| previous.get_mut(n as usize)) {
                group.push(from);
            }
        }
        grow(&mut chosen, &previous);
        let onward: Vec<Vec<_>> = (0..count).map(|i| self.ways(i).collect()).collect();
        for (from, track) in self.tracks.iter().enumerate() {
            for send in &track.sends {
                if let Some(share) = previous.get_mut(send.to as usize) {
                    share.push(from);
                }
            }
        }
        let mut leads = chosen.clone();
        grow(&mut leads, &previous);
        let mut comes = chosen;
        grow(&mut comes, &onward);

        // A hidden key may itself be a group or a return. Keep
        // feeding it without also opening its way into the mix.
        // Audible groups still have just one sound and keep their
        // existing solo decision about each child.
        let audible = |i: usize| i == count || comes[i] || leads[i];
        let mut needed = vec![false; count];
        for (from, to) in self.listeners() {
            if audible(to) && !audible(from) {
                needed[from] = true;
            } else if !audible(to) {
                previous[to].push(from);
            }
        }
        for (at, inputs) in previous.iter_mut().enumerate() {
            if audible(at) {
                inputs.clear();
            } else {
                inputs.retain(|&i| !audible(i));
            }
        }
        grow(&mut needed, &previous);
        for (to, open) in leads.iter_mut().zip(needed) {
            *to |= open;
        }
        Some((leads, comes))
    }

    /// The paths left open by Solo. First tracks and the master,
    /// then sends in track order. Mute can close an open one.
    #[must_use]
    pub fn open_paths(&self) -> Vec<bool> {
        let solos = self.solos();
        let open = |from: usize, to: Option<u32>| {
            solos.as_ref().is_none_or(|(leads, comes)| {
                comes[from] || to.is_some_and(|to| leads.get(to as usize) == Some(&true))
            })
        };
        let mut paths = vec![];
        for (at, track) in self.tracks.iter().enumerate() {
            paths.push(open(at, track.into));
        }
        paths.push(true);
        for (at, track) in self.tracks.iter().enumerate() {
            paths.extend(track.sends.iter().map(|send| open(at, Some(send.to))));
        }
        paths
    }

    /// The same gains with the name of each. A send keeps its name
    /// even if another one to the same place goes.
    #[must_use]
    pub fn mixed(&self) -> Vec<(Strip, [f32; 2])> {
        let mut paths = self.open_paths().into_iter();
        let mut gains = vec![];
        let mut put = |name, mix: Mix, send: Option<Send>| {
            let gain = if paths.next() != Some(true) || mix.muted {
                [0.0; 2]
            } else if let Some(send) = send {
                let track = if send.before_volume {
                    [1.0; 2]
                } else {
                    mix.gains()
                };
                let share = Mix::level(send.volume);
                track.map(|side| share * side)
            } else {
                mix.gains()
            };
            gains.push((name, gain));
        };
        for track in &self.tracks {
            put(Strip::Track(track.id), track.mix, None);
        }
        put(Strip::Mix, self.master.mix, None);
        for track in &self.tracks {
            for &send in &track.sends {
                let name = Strip::Send {
                    from: track.id,
                    id: send.id,
                };
                put(name, track.mix, Some(send));
            }
        }
        gains
    }
}

/// Each edge is followed at most once, including on a long
/// chain of groups in the opposite order to the tracks.
fn grow(chosen: &mut [bool], ways: &[Vec<usize>]) {
    let mut ready: Vec<_> = (0..chosen.len()).filter(|&i| chosen[i]).collect();
    while let Some(at) = ready.pop() {
        for &to in &ways[at] {
            if let Some(open) = chosen.get_mut(to).filter(|open| !**open) {
                *open = true;
                ready.push(to);
            }
        }
    }
}
