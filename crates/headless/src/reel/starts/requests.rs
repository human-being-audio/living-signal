//! Keep the first pair of pages for every launch before a jump within
//! any one clip. Then spend the remaining room on continuations.

use std::collections::{BTreeSet, HashSet};

use super::{BTreeMap, ClipId, Groove, Pages, Placement, Quarters, Route, Song, Source};
use model::Cue;
use sound::{PAGE, Sound};

pub(super) type Request = (Sound, usize, bool);

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum Priority {
    Head,
    Change,
    Tail,
}

#[derive(Debug, Default)]
pub(super) struct Starts {
    heads: Vec<Request>,
    changes: Vec<Request>,
    tails: Vec<Request>,
}

pub(super) struct Requests<'a> {
    files: &'a BTreeMap<Source, Groove>,
    song: &'a Song,
    route: &'a Route,
    limit: usize,
    checked: BTreeSet<(ClipId, Quarters)>,
    // A continuation can be the first page of a later slot.
    // Promote it even if it was already requested at lower priority.
    seen: HashSet<(u64, usize, bool, Priority)>,
    starts: Starts,
}

impl<'a> Requests<'a> {
    pub(super) fn new(
        files: &'a BTreeMap<Source, Groove>,
        pages: &Pages,
        song: &'a Song,
        route: &'a Route,
    ) -> Self {
        Self {
            files,
            song,
            route,
            limit: pages.room() / 2,
            checked: BTreeSet::new(),
            seen: HashSet::new(),
            starts: Starts::default(),
        }
    }

    pub(super) fn launch(&mut self, id: ClipId, at: Quarters) {
        if self.starts.heads.len() >= self.limit || !self.checked.insert((id, at)) {
            return;
        }
        if let Some(clip) = self.song.clip(id) {
            self.placed(&Placement {
                rolls: timing::Rolls::default(),
                clip: id,
                at,
                length: clip.length(),
                offset: Quarters::ZERO,
            });
        }
    }

    pub(super) fn placed(&mut self, placed: &Placement) {
        if self.starts.heads.len() >= self.limit {
            return;
        }
        let frames = self.song.tempo().sample_rate().div_ceil(5);
        let Ok(cues) = self.song.opening(self.route, placed, frames) else {
            return;
        };
        let Some(&(first, _)) = cues.first() else {
            return;
        };
        for (when, cue) in cues {
            let priority = if when == first {
                Priority::Head
            } else {
                Priority::Change
            };
            match cue {
                Cue::Sound { sound, at, .. } => self.fixed((sound, None), at, priority),
                Cue::Window {
                    sound, window, at, ..
                }
                | Cue::Continue { sound, window, at } => {
                    self.fixed((sound, Some(window)), at, priority);
                }
                Cue::Crossfade {
                    incoming,
                    outgoing,
                    at,
                    other,
                } => {
                    self.fixed((incoming.0, Some(incoming.1)), at, priority);
                    if at < incoming.1.fade_in {
                        self.fixed(outgoing, other, priority);
                    }
                }
                Cue::Motion {
                    source: (id, window),
                    elapsed,
                    motion: Some(motion),
                    grain,
                    ..
                } => {
                    if let Some(groove) = self.files.get(&(id, Some(window))) {
                        self.curve(
                            groove,
                            window.reverse,
                            motion,
                            elapsed.into(),
                            grain,
                            priority,
                        );
                    }
                }
                Cue::Motion { motion: None, .. } | Cue::Silence => {}
            }
        }
    }

    fn curve(
        &mut self,
        groove: &Groove,
        reverse: bool,
        motion: timing::Motion,
        k: u32,
        grain: Option<timing::Grain>,
        priority: Priority,
    ) {
        let near = |g: &Groove, p: i128| g.near(i64::try_from(p >> 59).ok()?, reverse);
        let position = motion.at(k).0;
        // Another anchor can change the speed immediately.
        let fastest = self.song.tempo().sample_rate().saturating_mul(8);
        if let Some(grain) = grain {
            // First ask for the actual positions. A wide margin before
            // the attack must not displace even one of its own pages.
            if let Some(pair) = grain.at(motion, k) {
                for at in [pair.left, pair.right] {
                    if let Some(place) = near(groove, at) {
                        self.cover(groove, place, 0, priority);
                    }
                }
            }
            let mut wide = groove.clone();
            wide.reach += timing::Grain::REACH;
            if let Some(place) = near(&wide, position) {
                self.cover(&wide, place, fastest, Priority::Change);
            }
        } else if let Some(place) = near(groove, position) {
            self.cover(groove, place, fastest, priority);
        }
    }

    fn fixed(&mut self, key: Source, age: i64, priority: Priority) {
        if key.1.is_some_and(|window| window.map_rate.is_some()) {
            return; // Its motion follows separately.
        }
        if let Some(groove) = self.files.get(&key)
            && let Some(place) = groove.place(age)
        {
            let mut rate = groove.sound.rate();
            if let Some(original) = key.1.and_then(|window| window.original) {
                let (n, d) = original.speed.ratio();
                let speed = u64::from(rate).saturating_mul(n.into()).div_ceil(d.into());
                rate = u32::try_from(speed).unwrap_or(u32::MAX);
            }
            self.cover(groove, place, rate, priority);
        }
    }

    /// Two pages at once, as the page cache takes them. Cover
    /// 200 ms plus the filter on both sides of the original.
    fn cover(&mut self, groove: &Groove, (at, back): (usize, bool), rate: u32, priority: Priority) {
        let file = &groove.sound;
        if at >= file.length() || self.starts.heads.len() >= self.limit {
            return;
        }
        let span = (rate.div_ceil(5) as usize).saturating_add(2 * groove.reach);
        let last = if back {
            at.saturating_sub(span)
        } else {
            at.saturating_add(span).min(file.length().saturating_sub(1))
        };
        let mut page = at / PAGE;
        for i in 0..=page.abs_diff(last / PAGE) / 2 {
            let kind = if i == 0 { priority } else { Priority::Tail };
            let requests = match kind {
                Priority::Head => &mut self.starts.heads,
                Priority::Change => &mut self.starts.changes,
                Priority::Tail => &mut self.starts.tails,
            };
            if requests.len() >= self.limit {
                break;
            }
            if self.seen.insert((file.id(), page, back, kind)) {
                requests.push((file.clone(), page * PAGE, back));
            }
            page = if back {
                page.saturating_sub(2)
            } else {
                page + 2
            };
        }
    }

    pub(super) fn into_starts(self) -> Vec<Request> {
        self.starts
            .heads
            .into_iter()
            .chain(self.starts.changes)
            .chain(self.starts.tails)
            .collect()
    }

    pub(super) fn split(self) -> Starts {
        self.starts
    }

    pub(super) fn keep(self, pages: &Pages, pads: &Starts, arranged: &[Request]) {
        let fallback = self.files.values().filter_map(Groove::begins);
        let starts = self
            .starts
            .heads
            .into_iter()
            .chain(pads.heads.iter().cloned())
            .chain(self.starts.changes)
            .chain(pads.changes.iter().cloned())
            .chain(self.starts.tails)
            .chain(pads.tails.iter().cloned());
        pages.keep(starts.chain(arranged.iter().cloned()).chain(fallback));
    }
}
