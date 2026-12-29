//! Devices that are the same in a new rig play on in it. Only what has changed is made
//! again and warmed up.

use std::{
    collections::{HashMap, HashSet},
    mem,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicI64, Ordering::Relaxed},
    },
};

use engine::{Kept, Share};
use sound::Patience;
use timing::Latency;

use crate::{
    Elsewhere, Rig,
    devices::Air,
    part::Part,
    reel::Waits,
    rig::Likeness,
    stage::{Joining, Shared},
};

/// The most devices that are worked out a second time, so that a new one has heard what
/// was before. More than that could take as long as the song itself.
const COPIES: usize = 64;

/// How many frames late this side may be with listening to what plays on.
const LATE: u64 = 1 << 13;

/// The devices of an engine that others can go on with.
pub(crate) type Keeps = HashMap<Likeness, Saved>;

#[derive(Debug)]
pub(crate) struct Saved {
    device: Arc<Kept>,
    live: bool,
}

/// What becomes of the devices of a new rig.
#[derive(Debug)]
pub(super) struct Keeping {
    pub(super) keeps: Keeps,
    shares: Vec<Share>,
    /// Up to where the new engine has played something else than what is heard, by its
    /// own count.
    unsure: Arc<AtomicI64>,
    /// How much of what was before the new devices have to hear. `None` if nobody can
    /// say.
    pub(super) remembers: Option<u32>,
    has_begun: bool,
    on_stage: Vec<Arc<AtomicBool>>,
    pub(super) only_inputs: bool,
    /// How long the new engine waits for a disk.
    pub(super) waits: Waits,
}

/// Put every device where others can go on with it, and take those that `now` has too
/// from there. `second` is how many frames that is: what a device remembers for less it
/// doesn't say.
pub(super) fn keep<E>(
    rig: &mut Rig,
    now: Option<&Part<E>>,
    (is_exact, second): (bool, u32),
) -> Keeping {
    let owns = mem::take(&mut rig.owns);
    let is_kept = |like: &Likeness| now.is_some_and(|now| now.keeps.contains_key(like));
    let is_known = |remote: &Elsewhere| {
        let mut others = now.into_iter().flat_map(|now| &now.remotes);
        others.any(|other| other.turn.is_same(&remote.turn))
    };
    // Whatever a new device hears, straight away or through others.
    // An input keeps the stage awake forever but has no past to warm up.
    let new = owns
        .iter()
        .filter(|own| own.on_stage.is_none() && !is_kept(&own.like));
    let mut left: Vec<_> = new.map(|own| own.node.index()).collect();
    // One after another, they remember as long as all of them together.
    let remembers = left.iter().map(|&node| rig.devices[node].warm_up());
    let remembers = remembers.chain([Some(second)]);
    let remembers = remembers.reduce(|one, other| one?.checked_add(other?));
    let remotes = rig.remotes.iter().filter(|remote| !is_known(remote));
    let remotes: Vec<_> = remotes.map(|remote| remote.node.index()).collect();
    // Nobody knows what a plugin remembers.
    let remembers = remembers.flatten().filter(|_| remotes.is_empty());
    left.extend(remotes);
    let has_new = !left.is_empty();
    // A hand-built rig with no devices to keep can still have a past to play.
    // A track that only gains or loses its input cannot.
    let only_inputs = !has_new
        && (owns.iter().any(|own| own.on_stage.is_some())
            || now.is_some_and(|part| part.keeps.values().any(|saved| saved.live)));
    let mut heard: HashSet<_> = left.iter().copied().collect();
    while let Some(node) = left.pop() {
        for input in &rig.graph.nodes[node].inputs {
            let from = input.from.node.index();
            if heard.insert(from) {
                left.push(from);
            }
        }
    }
    let copies = owns.iter().filter(|own| heard.contains(&own.node.index()));
    let is_all_new = !owns.iter().any(|own| is_kept(&own.like));
    let warms_up = has_new && (is_exact || is_all_new || copies.count() <= COPIES);
    let remembers = if warms_up { remembers } else { Some(0) };

    let mut keeping = Keeping {
        keeps: HashMap::with_capacity(owns.len()),
        shares: vec![],
        unsure: Arc::default(),
        remembers,
        has_begun: false,
        only_inputs,
        on_stage: vec![],
        waits: rig.launches.waits.clone(),
    };
    for own in owns {
        let node = own.node.index();
        let notes = rig.receivers.contains_key(&own.node);
        let inputs = rig.graph.nodes[node].inputs.len() - usize::from(notes);
        let live = own.on_stage.is_some();
        let kept = now
            .and_then(|now| now.keeps.get(&own.like))
            .map(|saved| &saved.device);
        let place = &mut rig.devices[node];
        if kept.is_none() && !Kept::can(inputs) {
            continue;
        }
        let device = mem::replace(place, Box::new(Air));
        let (held, turn, kept) = if let Some(kept) = kept {
            let copy =
                (warms_up && own.on_stage.is_none() && heard.contains(&node)).then_some(device);
            let (held, share) = kept.share(own.shift, copy, &keeping.unsure);
            let turn = share.turn.clone();
            keeping.shares.push(share);
            (held, turn, Arc::clone(kept))
        } else {
            keeping.on_stage.extend(own.on_stage);
            let kept = Kept::new(device, inputs);
            let (held, turn) = kept.place(own.shift);
            (held, turn, kept)
        };
        *place = Box::new(held);
        rig.remotes.push(Elsewhere {
            turn,
            node: own.node,
            shift: own.shift,
        });
        keeping.keeps.insert(own.like, Saved { device: kept, live });
    }
    keeping
}

impl Keeping {
    /// An engine that is warming up, or has come back late, must not read the
    /// sound card. A shared source is already on stage and stays there. The audio
    /// thread never waits for a disk, and an engine that isn't there can.
    pub(super) fn listen(&self, on_stage: bool) {
        self.waits.set(if on_stage {
            Patience::None
        } else {
            Patience::Brief
        });
        for gate in &self.on_stage {
            gate.store(on_stage, Relaxed);
        }
    }

    pub(super) const fn shares_any(&self) -> bool {
        !self.shares.is_empty()
    }

    /// The new engine begins on this frame, and knows nothing of what is before.
    pub(super) fn starts(&self, first: i64) {
        self.unsure.store(first, Relaxed);
    }

    /// Listen to the devices that play on, from where the new engine is. `false` if it
    /// does already.
    pub(super) fn begin(&mut self, next: i64, joining: &[Joining]) -> bool {
        if !self.shares_any() || mem::replace(&mut self.has_begun, true) {
            return false;
        }
        // The new engine waits for the one that it is furthest ahead with, while all the
        // others go on.
        let ahead = joining.iter().filter_map(Joining::shared);
        let ahead = ahead.map(|shared| shared.further).max().unwrap_or(0).max(0);
        for share in &self.shares {
            let place = joining.iter().find(|one| one.is_about(&share.turn));
            let Some(Shared { reach, further }) = place.and_then(Joining::shared) else {
                continue;
            };
            let room = further.max(ahead.saturating_sub(further));
            let room = room.unsigned_abs().saturating_add(LATE);
            let room = usize::try_from(room).unwrap_or(usize::MAX);
            share.begin(room, next.saturating_sub(reach));
        }
        true
    }

    /// Whether everything that is heard of a new engine is what it should be, `wait` after
    /// the last that wasn't.
    pub(super) fn is_sure(&self, next: i64, wait: Latency) -> bool {
        !self.shares_any() || next >= self.unsure.load(Relaxed) + i64::from(wait.get())
    }

    /// The change is over, one way or the other.
    pub(super) fn end(self) -> Vec<Share> {
        self.shares.iter().for_each(Share::end);
        self.shares
    }
}
