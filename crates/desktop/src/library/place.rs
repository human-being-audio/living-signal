//! A destination is either a new track, a track header (the outer
//! chain), or a particular gap or instrument in the visible chain.
use super::{Family, Item, Role, SEARCH};
use crate::{
    Window,
    dragging::Destination,
    window::{Showing, Stage},
};
use project::{
    Chain, Edit, Id,
    racks::{INSTRUMENT, NOTES},
};
use rune::Tx;
use studio::Command;

/// A position belongs to the visible chain in one edit of one song.
/// Track numbers, device indices and even Undo depth can all be reused.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Context {
    song: u64,
    track: Option<usize>,
    clip_track: Option<usize>,
    layer: Option<Id>,
    step: Option<Id>,
}

impl Context {
    pub(super) fn of(w: &Window) -> Self {
        Self {
            song: w.studio.opened(),
            track: w.chain,
            clip_track: w.clip_track(),
            layer: w.layer,
            step: w.studio.undo_step(),
        }
    }
}

pub(super) fn open_at(w: &mut Window, track: usize, index: usize, tx: &mut Tx) {
    if w.stage != Stage::Play || w.chain != Some(track) {
        return;
    }
    w.show_library();
    let b = &mut w.library;
    b.edit = rune::TextEdit::default();
    b.role = Role::Effects;
    b.family = Family::Any;
    b.folded.clear();
    b.gap = Some(Destination::After(track, index));
    b.filter(false);
    tx.focus(SEARCH, true);
}

#[derive(Clone, Copy)]
pub(super) enum Place {
    New,
    Insert {
        track: usize,
        at: usize,
        layer: Option<Id>,
    },
    Replace {
        track: usize,
        at: usize,
    },
}

impl Place {
    pub(super) fn label(self, w: &Window) -> String {
        let name = |i| w.labels.tracks.get(i).map_or("Mix", String::as_str);
        match self {
            Self::New => "New track".into(),
            Self::Replace { track, at } => {
                let Some(called) = w
                    .studio
                    .project()
                    .strip(track)
                    .and_then(|s| s.devices.get(at))
                else {
                    return "Missing device".into();
                };
                format!("Replace {}", w.device_name(track, at, called))
            }
            Self::Insert { track, at, .. } => {
                if matches!(w.library.gap, Some(Destination::After(..))) {
                    format!("Insert at {} · {}", at + 1, name(track))
                } else {
                    format!("Add to {}", name(track))
                }
            }
        }
    }

    pub(super) fn edit(self, w: &Window, item: &Item) -> Edit {
        let (mut device, control) = item.device();
        match self {
            Self::New => Edit::DeviceTrack {
                name: item.name().into(),
                device: Box::new(device),
                control,
                launcher: w.showing == Showing::Launcher,
            },
            Self::Replace { track, at } => Edit::Chain {
                track,
                change: Chain::Replace { at, device },
            },
            Self::Insert { track, at, layer } => {
                device.layer = layer;
                Edit::Chain {
                    track,
                    change: Chain::Add {
                        at,
                        device,
                        control,
                    },
                }
            }
        }
    }
}

/// Count a rack and all its children as one when using an edge.
/// An instrument may replace a single instrument on explicit request.
/// Never use a dropped instrument to erase an entire rack.
pub(super) fn locate(w: &Window, item: &Item, target: Destination) -> Option<Place> {
    let (track, layer, edge) = match target {
        Destination::NewTrack => return Some(Place::New),
        Destination::Instrument(track) if w.chain == Some(track) && item.instrument() => {
            (track, w.layer, None)
        }
        Destination::After(track, index) if w.chain == Some(track) && !item.instrument() => {
            (track, w.layer, Some((index, true)))
        }
        Destination::Track(i) => (i, None, None),
        Destination::Chain(i) if w.chain == Some(i) => (i, w.layer, None),
        Destination::Device {
            track,
            index,
            after,
        } if w.chain == Some(track) => (track, w.layer, Some((index, after))),
        _ => return None,
    };
    let song = w.studio.project();
    let strip = song.strip(track)?;
    let master = track == song.tracks.len();
    let layout = strip.layout(master).ok()?;
    let (range, can_play) = if layer.is_some() {
        let &(i, j) = strip.ancestry(layer).last()?;
        let kind = strip.devices[i].kind.as_str();
        if kind == NOTES {
            return None;
        }
        (layout.devices[i].chains.get(j)?.clone(), kind == INSTRUMENT)
    } else {
        (0..strip.devices.len(), !master)
    };
    let cut = if let Some((index, after)) = edge {
        if !range.contains(&index) || strip.devices[index].layer != layer {
            return None;
        }
        Some(if after {
            layout.devices.get(index)?.after
        } else {
            index
        })
    } else {
        None
    };
    let mut first = range.start;
    let mut instrument = None;
    for i in layout.children(range.clone()) {
        let part = &layout.devices[i];
        if strip.devices[i].kind == NOTES {
            first = part.after;
        } else {
            if part.instrument {
                instrument = Some(i);
            }
            break;
        }
    }
    if item.instrument() {
        if !can_play {
            return None;
        }
        if let Some(at) = instrument {
            let old = &strip.devices[at];
            if old.is_rack() || edge.map(|e| e.0) != Some(at) {
                return None;
            }
            return Some(Place::Replace { track, at });
        }
        if cut.is_some_and(|at| at != first) {
            return None;
        }
        return Some(Place::Insert {
            track,
            at: first,
            layer,
        });
    }
    let at = cut.unwrap_or(range.end);
    let start = instrument.map_or(first, |i| layout.devices[i].after);
    (at >= start).then_some(Place::Insert { track, at, layer })
}

pub(super) fn actions(w: &Window, item: &Item) -> (Option<Place>, Option<Place>) {
    let new = Some(Place::New);
    if let Some(gap) = w.library.gap {
        return (locate(w, item, gap), new);
    }
    let Some(track) = w.chain else {
        // An open clip names a track, never a hidden device or rack layer.
        let add = w
            .clip_track()
            .and_then(|i| locate(w, item, Destination::Track(i)));
        return if add.is_some() {
            (add, new)
        } else {
            (new, None)
        };
    };
    if let Some(add) = locate(w, item, Destination::Chain(track)) {
        return (Some(add), new);
    }
    let replace = w.visible_instrument(track).and_then(|index| {
        let target = Destination::Device {
            track,
            index,
            after: false,
        };
        locate(w, item, target).filter(|p| matches!(p, Place::Replace { .. }))
    });
    (new, replace)
}

// The window may have changed between drawing an action and receiving it.
fn ready(w: &Window) -> bool {
    w.stage == Stage::Play
        && w.library.browsing()
        && w.library.context == Context::of(w)
        && w.library.current(&w.studio)
}

fn dragged(w: &Window, version: u64, at: usize) -> Option<&Item> {
    let b = &w.library;
    if b.version != version || !b.visible(at) || !ready(w) {
        return None;
    }
    Some(&b.rows.get(at)?.item)
}

pub(crate) fn drag_name(w: &Window, version: u64, at: usize) -> Option<&str> {
    Some(dragged(w, version, at)?.name())
}

pub(crate) fn plan(w: &Window, version: u64, at: usize, target: Destination) -> Option<Edit> {
    let item = dragged(w, version, at)?;
    let place = locate(w, item, target)?;
    Some(place.edit(w, item))
}

pub(super) fn activate(w: &mut Window, at: usize, tx: &mut Tx) {
    if !ready(w) || !w.library.visible(at) {
        return;
    }
    let item = &w.library.rows[at].item;
    if let Some(place) = actions(w, item).0 {
        apply(w, place.edit(w, item), tx);
    }
}

pub(super) fn secondary(w: &mut Window, tx: &mut Tx) {
    if !ready(w) {
        return;
    }
    let Some(item) = w.library.chosen() else {
        return;
    };
    if let Some(place) = actions(w, item).1 {
        apply(w, place.edit(w, item), tx);
    }
}

pub(crate) fn apply(w: &mut Window, edit: Edit, tx: &mut Tx) {
    let before = w.studio.undo_step();
    let (track, at, layer) = match &edit {
        Edit::DeviceTrack { .. } => (w.studio.project().tracks.len(), 0, None),
        Edit::Chain {
            track,
            change: Chain::Add { at, device, .. },
        } => (*track, *at, device.layer),
        Edit::Chain {
            track,
            change: Chain::Replace { at, .. },
        } => (*track, *at, w.layer),
        _ => return,
    };
    w.act(Command::Edit(edit));
    if before != w.studio.undo_step() {
        w.show_devices(track);
        w.layer = layer;
        w.library.gap = None;
        w.library.at = None;
        w.library.restore = None;
        if let Some(id) = w.device_key(track, at) {
            tx.focus(id.clone(), true);
            tx.scroll_into_view(&id);
        }
    }
}
