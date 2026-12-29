//! One local drag protocol. Recheck both ends on release and reject a
//! drag that crossed a song edit, even if the same indices still exist.
use project::{Edit, Id, Slot};
use rune::{DragPayload, El, Tx};
use studio::Command;

use crate::{Window, theme::Theme, window::Stage};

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
            (Source::Device { track, index: from }, Destination::After(on, index))
                if track == on && w.chain == Some(track) =>
            {
                w.reorder(track, from, index, true)
            }
            (Source::Slot(from), Destination::Slot(to)) => move_slot(w, from, to),
            (
                Source::Device { track, index: from },
                Destination::Device {
                    track: on,
                    index,
                    after,
                },
            ) if track == on && w.chain == Some(track) => w.reorder(track, from, index, after),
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
    .on_payload_drag_end(|w: &mut Window, _, _| w.gestures.destination = None)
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

pub(crate) fn target(view: El, w: &Window, target: Destination, t: &Theme) -> El {
    let view = match w.gestures.destination {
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
        payload.downcast_ref::<Lift>().is_some_and(|lift| {
            lift.plan(w, target).is_some() || lift.plan(w, target.side(true)).is_some()
        })
    })
    .on_payload_hover(move |w: &mut Window, event, _| {
        w.gestures.destination = event.point().filter(|_| event.over()).and_then(|point| {
            let d = target.side(point.x >= point.w / 2.);
            event
                .payload()
                .downcast_ref::<Lift>()?
                .plan(w, d)
                .map(|edit| match (d, edit) {
                    (
                        Destination::Device { track, index, .. },
                        Edit::Chain {
                            change: project::Chain::Replace { .. },
                            ..
                        },
                    ) => Destination::Replacement(track, index),
                    _ => d,
                })
        });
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
