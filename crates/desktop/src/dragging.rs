//! One local drag protocol. Recheck both ends on release and reject a
//! drag that crossed a song edit, even if the same indices still exist.
use project::{Chain, Edit, Id, Slot};
use rune::{DragPayload, El, LiveRegion, Tx};
use studio::Command;

use crate::{Window, devices::Cue, theme::Theme, window::Stage};

type Cell = (usize, usize);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Destination {
    NewTrack,
    Track(usize),
    Chain(usize),
    Instrument(usize),
    Replacement(usize, usize),
    After(usize, usize),
    Slot(Cell),
    Device {
        track: usize,
        index: usize,
        after: bool,
    },
}

#[derive(Clone, Copy)]
pub(crate) enum Source {
    Browser { version: u64, at: usize },
    Slot(Cell),
    Device { track: usize, index: usize },
}

#[derive(Clone, Copy)]
struct Lift {
    source: Source,
    opened: u64,
    step: Option<Id>,
    layer: Option<Id>,
}

impl Lift {
    fn current(self, w: &Window) -> bool {
        w.stage == Stage::Play
            && !(w.gestures.live && matches!(self.source, Source::Slot(_)))
            && w.studio.opened() == self.opened
            && w.studio.undo_step() == self.step
            && w.layer == self.layer
    }

    fn plan(self, w: &Window, to: Destination) -> Option<Edit> {
        if !self.current(w) {
            return None;
        }
        match (self.source, to) {
            (Source::Browser { version, at }, destination) => {
                crate::library::plan(w, version, at, destination)
            }
            (Source::Slot(from), Destination::Slot(to)) => move_slot(w, from, to),
            (Source::Device { track, index }, target)
                if target.chain() == Some(track) && w.chain == Some(track) =>
            {
                w.reorder(track, index, target)
            }
            _ => None,
        }
    }
}

pub(crate) fn move_slot(w: &Window, from: Cell, to: Cell) -> Option<Edit> {
    if !matches!(w.studio.slot(from.0, from.1), Slot::Clip(_))
        || !w.studio.project().vacant_slot(to.0, to.1)
    {
        return None;
    }
    Some(Edit::MoveSlot { from, to })
}

pub(crate) fn apply(w: &mut Window, edit: Edit, tx: &mut Tx) {
    let before = w.studio.undo_step();
    let moved = match edit {
        Edit::MoveSlot { to, .. } => Some(to),
        _ => None,
    };
    w.act(Command::Edit(edit));
    if w.studio.undo_step() != before
        && let Some((track, scene)) = moved
    {
        crate::grid::gestures::select(w, track, scene);
        tx.focus(
            format!("select-{}", crate::grid::slot_key(w, track, scene)),
            true,
        );
    }
}

pub(crate) fn source(view: El, source: Source) -> El {
    view.on_drag_payload(move |w: &Window| {
        let lift = Lift {
            source,
            opened: w.studio.opened(),
            step: w.studio.undo_step(),
            layer: w.layer,
        };
        lift.current(w).then(|| DragPayload::new(lift))
    })
    .on_payload_drag_end(|w: &mut Window, _, _| w.gestures.hover = Hover::default())
}

impl Destination {
    fn side(self, after: bool) -> Self {
        match self {
            Self::Slot(_)
            | Self::Track(_)
            | Self::NewTrack
            | Self::Chain(_)
            | Self::Instrument(_)
            | Self::After(_, _) => self,
            Self::Replacement(track, index) | Self::Device { track, index, .. } => Self::Device {
                track,
                index,
                after,
            },
        }
    }
}

#[derive(Default)]
pub(crate) struct Hover {
    layer: Option<Id>,
    over: Option<Destination>,
    mark: Option<Destination>,
    last: Option<Cue>,
}

impl Destination {
    pub(crate) fn chain(self) -> Option<usize> {
        match self {
            Self::After(track, _)
            | Self::Device { track, .. }
            | Self::Chain(track)
            | Self::Instrument(track) => Some(track),
            _ => None,
        }
    }

    /// For a card already in this chain, the browser button is the
    /// same gap as the far side of the last card in the layer.
    pub(crate) fn edge(self, last: Option<usize>) -> Option<(usize, bool)> {
        match self {
            Self::Chain(_) => Some((last?, true)),
            Self::After(_, at) => Some((at, true)),
            Self::Device { index, after, .. } => Some((index, after)),
            _ => None,
        }
    }
}

impl Lift {
    /// Rune can only ask about a whole card here. Hear both halves,
    /// including a refusal, then use the exact point for the edit.
    fn hears(self, w: &Window, target: Destination) -> bool {
        let Some(track) = target.chain() else {
            return self.plan(w, target).is_some();
        };
        if w.chain != Some(track) || !self.current(w) {
            return false;
        }
        match self.source {
            Source::Device { track: from, .. } => from == track,
            Source::Browser { version, at } => crate::library::drag_name(w, version, at).is_some(),
            Source::Slot(_) => false,
        }
    }
}

impl Hover {
    fn leave(&mut self) {
        self.over = None;
        self.mark = None;
        // The other half of the same gap may receive Enter immediately.
        // Keep the last words until this lift ends.
    }

    fn point(w: &mut Window, lift: Lift, to: Destination, entered: bool, tx: &mut Tx) {
        if !entered && w.gestures.hover.over == Some(to) {
            tx.live_only();
            return;
        }
        let edit = lift.plan(w, to);
        let mark = edit.as_ref().map(|e| match (to, e) {
            (
                Destination::Device { track, index, .. },
                Edit::Chain {
                    change: Chain::Replace { .. },
                    ..
                },
            ) => Destination::Replacement(track, index),
            _ => to,
        });
        let next = Cue::at(w, lift.source, to, edit.as_ref());
        let hover = &mut w.gestures.hover;
        hover.layer = lift.layer;
        hover.over = Some(to);
        hover.mark = mark;
        if hover.last != next {
            if let Some(cue) = &next {
                tx.announce(cue.words(), LiveRegion::Polite);
            }
            hover.last = next;
        }
    }

    pub(crate) fn header(&self, w: &Window, track: usize, t: &Theme) -> Option<El> {
        let cue = self.last.as_ref()?;
        (self.layer == w.layer && self.over?.chain() == Some(track))
            .then(|| cue.header(w, track, t))
    }
}

pub(crate) fn target(view: El, w: &Window, target: Destination, t: &Theme) -> El {
    let hover = &w.gestures.hover;
    let view = match hover.mark.filter(|_| hover.layer == w.layer) {
        Some(d) if d.side(false) == target => match d {
            Destination::Slot(_)
            | Destination::Track(_)
            | Destination::NewTrack
            | Destination::Instrument(_)
            | Destination::Replacement(_, _)
            | Destination::Chain(_) => view.border(2., t.text),
            Destination::After(_, _) => view.fill(t.on).border(1., t.text),
            Destination::Device { after: true, .. } => view.border_sides([0., 3., 0., 0.], t.text),
            Destination::Device { after: false, .. } => view.border_sides([0., 0., 0., 3.], t.text),
        },
        _ => view,
    };
    view.accepts_payload(move |w: &Window, payload| {
        payload
            .downcast_ref::<Lift>()
            .is_some_and(|lift| lift.hears(w, target))
    })
    .on_payload_hover(move |w: &mut Window, event, tx| {
        if let Some(point) = event.point().filter(|_| event.over())
            && let Some(&lift) = event.payload().downcast_ref::<Lift>()
        {
            let to = target.side(point.x >= point.w / 2.);
            Hover::point(w, lift, to, event.entered(), tx);
        } else {
            w.gestures.hover.leave();
        }
    })
    .on_payload_drop_as(move |w: &mut Window, lift: &Lift, point, tx| {
        if let Some(edit) = lift.plan(w, target.side(point.x >= point.w / 2.)) {
            if matches!(lift.source, Source::Browser { .. }) {
                crate::library::apply(w, edit, tx);
            } else {
                apply(w, edit, tx);
            }
        }
    })
}
