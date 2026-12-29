//! A placement normally draws with its own id. A surviving piece
//! of an edit can remember the first placement and its full turns.

use serde::{Deserialize, Deserializer, Serialize};

use crate::{Clip, Id, Placement, Project};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Rolls {
    #[serde(deserialize_with = "seed")]
    pub seed: Id,
    #[serde(default)]
    pub turn: i64,
}

pub(crate) fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    from: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

fn seed<'de, D: Deserializer<'de>>(from: D) -> Result<Id, D::Error> {
    let seed = Id::deserialize(from)?;
    if seed == Id::NOBODY {
        return Err(serde::de::Error::custom("a roll needs an id"));
    }
    Ok(seed)
}

impl From<Rolls> for timing::Rolls {
    fn from(rolls: Rolls) -> Self {
        Self {
            seed: rolls.seed.get(),
            turn: rolls.turn,
        }
    }
}

impl Rolls {
    pub(crate) fn kept(rolls: timing::Rolls) -> Option<Self> {
        (rolls.seed != 0).then_some(Self {
            seed: Id::numbered(rolls.seed),
            turn: rolls.turn,
        })
    }
}

impl Placement {
    /// The draw this piece would use if it began a fresh attack.
    #[must_use]
    pub fn draws(&self) -> Rolls {
        self.rolls.unwrap_or(Rolls {
            seed: self.id,
            turn: 0,
        })
    }
}

impl Project {
    pub(crate) fn has_chance(&self, clip: u32) -> bool {
        self.clips
            .made_at(clip as usize, Clip::played)
            .and_then(|played| played.as_ref().ok())
            .is_some_and(model::Clip::has_chance)
    }

    pub(crate) fn rolls_fit(&self, p: &Placement) -> bool {
        self.clips
            .made_at(p.clip as usize, Clip::played)
            .and_then(|played| played.as_ref().ok())
            .is_none_or(|clip| !clip.has_chance() || self.play_piece(p).rolls_fit(clip))
    }

    pub(crate) fn play_piece(&self, p: &Placement) -> model::Placement {
        if self.has_chance(p.clip) {
            p.with_draws()
        } else {
            p.played()
        }
    }
}

impl Clip {
    pub(crate) fn draws(&self) -> impl Iterator<Item = ((timing::Quarters, u8), model::Chance)> {
        self.notes
            .iter()
            .filter(|n| n.chance != 1000)
            .filter_map(|n| {
                let original = n.original_roll();
                Some((
                    (n.at, n.key),
                    model::Chance {
                        number: original.map(|old| old.number).or_else(|| n.draw_number())?,
                        turn: original.map_or(0, |old| old.turn),
                        thousandths: n.chance,
                    },
                ))
            })
    }
}

impl Project {
    /// The split may predate the first note with chance. Once there
    /// is one, any piece moved away or trimmed must still have the
    /// draw it had in the joined phrase. Leave plain songs alone.
    pub(crate) fn connect_rolls(&mut self) {
        for t in 0..self.tracks.len() {
            let pieces = &self.tracks[t].placements;
            if !pieces
                .iter()
                .any(|p| p.continues && p.rolls.is_none() && self.has_chance(p.clip))
            {
                continue;
            }
            let order = Placement::in_time(pieces);
            let mut missing = std::collections::HashMap::new();
            for (run, start) in self.runs(&order) {
                if run.len() < 2 || !self.has_chance(start.clip.get()) {
                    continue;
                }
                let cycle = self.clips[start.clip.get() as usize].length;
                for p in &run[1..] {
                    if p.rolls.is_none() {
                        let at = p.at.minus(start.at).and_then(|d| d.plus(start.offset));
                        if let Ok(draw) = at
                            .and_then(|phase| phase.whole_steps(cycle))
                            .and_then(|n| start.rolls.after(n))
                        {
                            missing.insert(p.id, Rolls::kept(draw));
                        }
                    }
                }
            }
            if !missing.is_empty() {
                for p in &mut self.tracks[t].placements {
                    if let Some(&rolls) = missing.get(&p.id) {
                        p.rolls = rolls;
                    }
                }
            }
        }
    }
}

const TOO_MANY: &str = "The clip would repeat too many times";

impl Project {
    /// Note and length edits write no new placements. Walk each old run in
    /// the same order after the edit. A change of phase can break
    /// the join, but an old independent draw stays independent.
    pub(crate) fn recount_rolls(&mut self, before: &Self) -> Result<(), &'static str> {
        let edited = |p: &Placement| {
            let i = p.clip as usize;
            self.clips
                .get(i)
                .zip(before.clips.get(i))
                .is_some_and(|(a, b)| !std::ptr::eq(a, b))
        };
        let mut updates = Vec::new();
        for (t, track) in self.tracks.iter().enumerate() {
            if !track.placements.iter().any(edited) {
                continue;
            }
            let old = Placement::in_time(&before.tracks[t].placements);
            let now = Placement::in_time(&track.placements);
            let mut rest = now.as_ref();
            let mut changes = std::collections::HashMap::new();
            for (run, _) in before.runs(&old) {
                let (pieces, later) = rest.split_at(run.len());
                rest = later;
                if !edited(&pieces[0]) {
                    continue;
                }
                self.recount_run(pieces, &mut changes)?;
            }
            if !changes.is_empty() {
                updates.push((t, changes));
            }
        }
        for (t, changes) in updates {
            for p in &mut self.tracks[t].placements {
                if let Some(&rolls) = changes.get(&p.id) {
                    p.rolls = Some(rolls);
                }
            }
        }
        Ok(())
    }
}

impl Project {
    fn recount_run(
        &self,
        pieces: &[Placement],
        changes: &mut std::collections::HashMap<Id, Rolls>,
    ) -> Result<(), &'static str> {
        let first = pieces[0];
        if !self.has_chance(first.clip) && pieces.iter().all(|p| p.rolls.is_none()) {
            return Ok(());
        }
        if !self.rolls_fit(&first) {
            return Err(TOO_MANY);
        }
        let cycle = self.clips[first.clip as usize].length;
        let mut left = first.with_draws();
        for &piece in &pieces[1..] {
            // Check the new phase separately. Its full turns can
            // differ from those stored before the length change.
            let mut next = piece;
            let phase = Placement {
                rolls: None,
                ..piece
            };
            if let Some(length) = phase.joined_length(&left, cycle) {
                let at = left
                    .offset
                    .plus(left.length)
                    .and_then(|at| at.whole_steps(cycle))
                    .and_then(|n| left.rolls.after(n))
                    .map_err(|_| TOO_MANY)?;
                if let Some(draw) = Rolls::kept(at)
                    && piece.rolls != Some(draw)
                {
                    changes.insert(next.id, draw);
                    next.rolls = Some(draw);
                }
                left.length = length;
            } else {
                left = next.with_draws();
            }
            if !self.rolls_fit(&next) {
                return Err(TOO_MANY);
            }
        }
        Ok(())
    }
}

impl Placement {
    pub(crate) fn with_draws(&self) -> model::Placement {
        model::Placement {
            rolls: self.draws().into(),
            ..self.played()
        }
    }
}

/// Placement identity alone is immaterial until it supplies a
/// seed. Two placements cannot tell that without the source clip.
impl PartialEq for Project {
    fn eq(&self, other: &Self) -> bool {
        let Self {
            name,
            speed,
            tempos,
            meters,
            sounds,
            maps,
            banks,
            comps,
            clips,
            tracks,
            scenes,
            controls,
            mappings,
            master,
            region,
            unknown,
            beside,
        } = self;
        (name, speed, tempos, meters) == (&other.name, &other.speed, &other.tempos, &other.meters)
            && (sounds, maps, banks, comps)
                == (&other.sounds, &other.maps, &other.banks, &other.comps)
            && (clips, tracks, scenes) == (&other.clips, &other.tracks, &other.scenes)
            && (controls, mappings, master) == (&other.controls, &other.mappings, &other.master)
            && (region, unknown, beside) == (&other.region, &other.unknown, &other.beside)
            && tracks.iter().zip(&other.tracks).all(|(a, b)| {
                std::ptr::eq(a, b)
                    || a.placements
                        .iter()
                        .zip(&b.placements)
                        .all(|(p, q)| p.id == q.id || p.rolls.is_some() || !self.has_chance(p.clip))
            })
    }
}
