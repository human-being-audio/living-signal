//! The same instruments and effects can go at the top or in a chain.

use std::sync::Arc;

use project::{Chain, Device, Edit, RackEdit};
use rune::Tx;
use studio::{Command, KNOWN, Known, Listed};

use super::{Choice, Choices, ROWS, beside};
use crate::devices::{DeviceQuery, Rank};
use crate::{Window, window::Menu};

/// The list can change under the pointer or keyboard as files arrive.
/// Keyboard focus follows the installation. A held press belongs to just
/// one catalog, even if the same installation appears in the next one.
enum ResultRow<'a> {
    Native(&'a Known),
    Plugin(usize, &'a Listed),
}

impl ResultRow<'_> {
    fn key(&self, revision: u64) -> String {
        match self {
            Self::Native(k) => format!("choice-{revision}-native-{}", k.kind),
            Self::Plugin(_, p) => {
                format!("choice-{revision}-plugin-{}-{}", p.format.as_str(), p.id)
            }
        }
    }
}

fn hits<'a>(all: &'a [Listed], text: &str, instruments: bool) -> Vec<(Rank, ResultRow<'a>)> {
    let search = DeviceQuery::of(text);
    let own = KNOWN.iter().filter(|known| known.instrument == instruments);
    let own = own.filter_map(|known| Some((search.native(known)?, ResultRow::Native(known))));
    let plugins = all
        .iter()
        .enumerate()
        .filter(|(_, p)| p.is_instrument == instruments);
    let plugins = plugins.filter_map(|(i, p)| Some((search.plugin(p)?, ResultRow::Plugin(i, p))));
    let mut hits: Vec<_> = own.chain(plugins).collect();
    hits.sort_by_key(|(rank, _)| *rank);
    hits
}

#[derive(Default)]
pub(crate) struct Chooser {
    catalog: Option<Arc<[Listed]>>,
    revision: u64,
    paused: Option<String>,
}

impl Window {
    pub(in crate::devices) fn begin_choices(&mut self) {
        self.chooser.catalog = Some(self.studio.plugins());
        self.chooser.paused = None;
    }

    pub(in crate::devices) fn choices_paused(&self) -> bool {
        self.menu.is_some_and(Menu::is_device)
            && self.chooser.paused.as_ref() == Some(&self.search.text)
    }

    pub(crate) fn follow_choices(&mut self, tx: &mut Tx) -> bool {
        let Some(menu) = self.menu.filter(|m| m.is_device()) else {
            self.chooser = Chooser::default();
            return false;
        };
        if !self.choices_paused() {
            self.chooser.paused = None;
        }
        let Some(old) = &self.chooser.catalog else {
            self.begin_choices();
            return false;
        };
        let fresh = self.studio.plugins();
        if Arc::ptr_eq(&fresh, old) || (fresh.is_empty() && old.is_empty()) {
            return false;
        }
        let instruments = menu != Menu::Add;
        let before = hits(old, &self.search.text, instruments);
        let after = hits(&fresh, &self.search.text, instruments);
        let previous = self.chooser.revision;
        self.chooser.revision = previous.wrapping_add(1);
        let first =
            |items: &[(Rank, ResultRow<'_>)]| items.first().map(|(_, row)| row.key(previous));
        // A search with no result yet can accept its first arrival. A
        // different first result needs a choice or a change to the search.
        if !before.is_empty() && first(&before) != first(&after) {
            self.chooser.paused = Some(self.search.text.clone());
        }
        if let Some(id) = tx.focused().filter(|id| id.starts_with("choice-")) {
            if let Some((_, row)) = after
                .iter()
                .take(ROWS)
                .find(|(_, row)| row.key(previous) == id)
            {
                let id = row.key(self.chooser.revision);
                tx.focus(id.clone(), tx.focus_visible());
                tx.scroll_into_view(&id);
            } else {
                self.chooser.paused = Some(self.search.text.clone());
                tx.focus(super::SEARCH, true);
            }
        }
        self.chooser.catalog = Some(fresh);
        true
    }

    pub(super) fn reveal_choice(&self, menu: Option<Menu>, tx: &mut Tx) {
        let Some(track) = self.chain else { return };
        let at = match menu {
            Some(Menu::Instrument) => self.visible_instrument(track),
            Some(Menu::Add) => self.path(track).places.last().map(|place| place.at),
            _ => return,
        };
        if let Some(card) = at.and_then(|at| self.device_key(track, at)) {
            tx.focus(card.clone(), true);
            tx.scroll_into_view_in("chain", card);
        }
    }

    pub(super) fn kinds(&self, menu: Menu) -> Choices {
        let Some((track, devices)) = self.shown() else {
            return Choices::default();
        };
        let path = self.path(track);
        let instruments = menu != Menu::Add;
        let replacing = path.instrument.filter(|_| menu == Menu::Instrument);
        let change = |device: Device, control: Option<String>| {
            if let Menu::Voice(rack) = menu {
                return Edit::Rack(RackEdit::Add {
                    rack,
                    first: Some(device),
                    control,
                });
            }
            let change = if let Some(at) = replacing {
                Chain::Replace { at, device }
            } else if let Some(layer) = path.layer {
                return Edit::Rack(RackEdit::Append {
                    layer,
                    device,
                    control,
                });
            } else {
                let at = if instruments { 0 } else { devices.len() };
                Chain::Add {
                    at,
                    device,
                    control,
                }
            };
            Edit::Chain { track, change }
        };
        let first = replacing.and_then(|at| devices.get(at));
        let choice = |name: &str, on, device, control: Option<&str>| {
            let control = control.map(str::to_owned);
            let edit = Command::Edit(change(device, control));
            Choice::new(name.to_owned(), on, edit)
        };
        let all = self.studio.plugins();
        let hits = hits(&all, &self.search.text, instruments);
        let more = hits.len().saturating_sub(ROWS);

        let playing = self.studio.project().plugins().into_iter();
        let mut playing =
            playing.filter(|plugin| plugin.track == track && Some(plugin.device) == replacing);
        let playing = playing.next().filter(|_| instruments);
        let playing = playing.map(|plugin| (plugin.format, plugin.id));
        let shown = hits
            .into_iter()
            .take(ROWS)
            .map(|(_, hit)| {
                let key = Some(hit.key(self.chooser.revision));
                match hit {
                    ResultRow::Native(known) => {
                        let on = first.is_some_and(|d| d.kind == known.kind);
                        Choice {
                            key,
                            ..choice(known.name, on, known.device(), known.control)
                        }
                    }
                    ResultRow::Plugin(index, plugin) => {
                        let on = playing == Some((plugin.format, plugin.id.as_str()));
                        Choice {
                            key,
                            beside: beside(&all, index),
                            ..choice(&plugin.name, on, plugin.device(), None)
                        }
                    }
                }
            })
            .collect();
        Choices { shown, more }
    }
}
