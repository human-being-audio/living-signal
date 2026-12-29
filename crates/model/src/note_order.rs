//! More than one gesture can reach an instrument on one frame.
//! A file without explicit positions keeps its original order. Hands
//! follow what was already scheduled, in the order they arrived.

use std::num::NonZeroU16;

use timing::Occurrence;

use crate::NoteEvent;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Source {
    Written(Option<NonZeroU16>),
    Hand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Gesture {
    pub(crate) at: Occurrence,
    pub(crate) event: NoteEvent,
    source: Source,
}

impl Gesture {
    pub(crate) const fn written(
        at: Occurrence,
        event: NoteEvent,
        order: Option<NonZeroU16>,
    ) -> Self {
        Self {
            at,
            event,
            source: Source::Written(order),
        }
    }

    pub(crate) const fn hand(at: Occurrence, event: NoteEvent) -> Self {
        Self {
            at,
            event,
            source: Source::Hand,
        }
    }

    pub(crate) const fn written_order(self) -> Option<NonZeroU16> {
        match self.source {
            Source::Written(order) => order,
            Source::Hand => None,
        }
    }

    pub(crate) const fn key(self) -> u8 {
        let (NoteEvent::On { key, .. } | NoteEvent::Off { key, .. }) = self.event;
        key
    }
}

/// On one pitch, a release precedes its replacement and a harder
/// simultaneous attack wins. Keep the places of the other pitches.
/// Only collect the indices when a pitch actually occurs twice.
pub(crate) fn repeated<T: Copy, K: Ord>(
    frame: &mut [T],
    key: impl Fn(T) -> u8,
    order: impl Fn(T) -> K,
) {
    if let [a, b] = frame {
        if key(*a) == key(*b) && order(*a) > order(*b) {
            std::mem::swap(a, b);
        }
        return;
    }
    let mut used = 0_u128;
    let again = frame.iter().any(|item| {
        let bit = 1_u128 << key(*item);
        let seen = used & bit != 0;
        used |= bit;
        seen
    });
    if !again {
        return;
    }
    let mut places: Vec<_> = (0..frame.len()).collect();
    places.sort_by_key(|&i| key(frame[i]));
    let mut events = frame.to_vec();
    events.sort_by_key(|&item| (key(item), order(item)));
    for (at, event) in places.into_iter().zip(events) {
        frame[at] = event;
    }
}

type Notes = Vec<(Occurrence, NoteEvent)>;

/// The song is already in the old order, followed by the live keys.
/// Give the caller the exact positions of the latter. Two identical
/// messages can draw on different amounts of room.
pub(crate) fn finish(mut events: Vec<Gesture>, start: Occurrence) -> (Notes, Vec<usize>) {
    if events
        .iter()
        .any(|item| item.source != Source::Written(None))
    {
        events.sort_by_key(|item| (item.at, item.source));
        for frame in events.chunk_by_mut(|a, b| a.at == b.at) {
            if frame.len() > 1 {
                repeated(frame, Gesture::key, |item| item.event);
            }
        }
    }
    if events.first().is_some_and(|first| first.at < start) {
        pick_up(&mut events, start);
    }
    let mut hands = vec![];
    let notes = events
        .into_iter()
        .enumerate()
        .map(|(i, item)| {
            if item.source == Source::Hand {
                hands.push(i);
            }
            (item.at, item.event)
        })
        .collect();
    (notes, hands)
}

/// A new instrument needs one start for each key already down, in
/// strike order, followed by the messages that belong to this frame.
/// A new press or release on that frame supersedes the old attack.
fn pick_up(events: &mut Vec<Gesture>, start: Occurrence) {
    let mut last = [0; touch::KEYS as usize];
    for (i, item) in events
        .iter()
        .enumerate()
        .take_while(|(_, item)| item.at <= start)
    {
        last[usize::from(item.key())] = i;
    }
    let mut position = 0;
    events.retain_mut(|item| {
        let keep = item.at >= start || last[usize::from(item.key())] == position;
        position = position.saturating_add(1_usize);
        item.at = item.at.max(start);
        keep
    });
}
