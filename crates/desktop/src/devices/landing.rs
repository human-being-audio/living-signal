//! Keep the destination readable even when the edge of a card is off screen.
use crate::{
    Window,
    dragging::{Destination, Source},
    theme::Theme,
};
use project::{Chain, Edit};
use rune::{El, row, text};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Move,
    Insert,
    Replace,
    Stay,
    Refuse(&'static str),
}

#[derive(PartialEq, Eq)]
pub(crate) struct Cue {
    action: Action,
    what: String,
    chain: String,
    place: String,
}

impl Cue {
    pub(crate) fn at(
        w: &Window,
        source: Source,
        to: Destination,
        edit: Option<&Edit>,
    ) -> Option<Self> {
        let track = to.chain()?;
        let strip = w.studio.project().strip(track)?;
        let name = |i| Some(w.device_name(track, i, strip.devices.get(i)?));
        let (what, refusal) = match source {
            Source::Browser { version, at } => (
                crate::library::drag_name(w, version, at)?.to_owned(),
                "Cannot insert",
            ),
            Source::Device { index, .. } => (name(index)?, "Cannot move"),
            Source::Slot(_) => return None,
        };
        let mut chain = w
            .labels
            .tracks
            .get(track)
            .map_or("Mix", String::as_str)
            .to_owned();
        let path = w.path(track);
        for layer in path.names {
            chain.push_str(" · ");
            chain.push_str(&layer);
        }
        // Count one card per rack, including when the lift is itself a rack.
        let at = |i| path.places.iter().take_while(|p| p.at < i).count();
        let total = path.places.len();
        let last = path
            .places
            .last()
            .filter(|_| matches!(source, Source::Device { .. }));
        let edge = to.edge(last.map(|p| p.at));
        let (action, what, place) = match edit {
            Some(Edit::Chain {
                change: Chain::Move { from, .. },
                ..
            }) => {
                let (i, after) = edge?;
                let pos = at(i) + usize::from(after) + usize::from(*from > i);
                (Action::Move, what, format!("{pos} of {total}"))
            }
            Some(Edit::Chain {
                change: Chain::Add { at: i, .. },
                ..
            }) => (
                Action::Insert,
                what,
                format!("{} of {}", at(*i) + 1, total + 1),
            ),
            Some(Edit::Chain {
                change: Chain::Replace { at: i, .. },
                ..
            }) => (
                Action::Replace,
                format!("{} with {what}", name(*i)?),
                format!("{} of {total}", at(*i) + 1),
            ),
            None => {
                // Both the lifted card and its adjacent gaps mean stay here.
                if let Source::Device { index, .. } = source
                    && let Some((i, after)) = edge
                {
                    let slot = at(index);
                    let gap = at(i) + usize::from(after);
                    if gap == slot || gap == slot + 1 {
                        return Some(Self {
                            action: Action::Stay,
                            what,
                            chain,
                            place: format!("{} of {total}", slot + 1),
                        });
                    }
                }
                let place = match edge {
                    Some((i, true)) => format!("after {}", name(i)?),
                    Some((i, false)) => format!("before {}", name(i)?),
                    None if matches!(to, Destination::Instrument(_)) => "at the instrument".into(),
                    None => "at the end".into(),
                };
                (Action::Refuse(refusal), what, place)
            }
            _ => return None,
        };
        Some(Self {
            action,
            what,
            chain,
            place,
        })
    }

    pub(crate) fn words(&self) -> String {
        let Self {
            action,
            what,
            chain,
            place,
        } = self;
        match action {
            Action::Move => format!("Move {what} on {chain}, position {place}"),
            Action::Insert => format!("Insert {what} on {chain}, position {place}"),
            Action::Replace => format!("Replace {what} on {chain}, position {place}"),
            Action::Stay => format!("{what} on {chain}, current position {place}"),
            Action::Refuse(why) => format!("{why} {what} on {chain} {place}"),
        }
    }

    pub(crate) fn header(&self, w: &Window, track: usize, t: &Theme) -> El {
        let paint = w.paint(Some(track), t);
        let title = match self.action {
            Action::Move => "Move to",
            Action::Insert => "Insert at",
            Action::Replace => "Replace",
            Action::Stay => "Current",
            Action::Refuse(why) => why,
        };
        let refused = matches!(self.action, Action::Refuse(_));
        let neutral = refused || self.action == Action::Stay;
        let (fill, ink) = if neutral {
            (t.control, t.text)
        } else {
            (paint.signal, paint.ink)
        };
        let badge = row()
            // Start the new fill and its ink together, without a blend from
            // the old badge that can leave the number unreadable.
            .key(if neutral { "neutral" } else { "allowed" })
            .h(22.)
            .px(9.)
            .gap(10.)
            .items_center()
            .radius(4.)
            .fill(fill)
            .child(text(title).font(t.title()).color(ink))
            .children((!refused).then(|| text(&self.place).font(t.label()).color(ink)));
        row()
            .key("drop-position")
            .role("status")
            .label("Drop position")
            .a11y_value(self.words())
            .w_full()
            .h(30.)
            .px(8.)
            .gap(10.)
            .items_center()
            .fill(t.panel)
            .child(badge)
            .child(
                text(&self.what)
                    .font(t.title())
                    .color(t.text)
                    .truncate()
                    .shrink(),
            )
            .children(refused.then(|| {
                text(&self.place)
                    .font(t.label())
                    .color(t.text)
                    .truncate()
                    .shrink()
            }))
            .child(rune::el().grow(1.))
            .child(
                text(&self.chain)
                    .font(t.label())
                    .color(t.quiet)
                    .truncate()
                    .shrink(),
            )
    }
}
