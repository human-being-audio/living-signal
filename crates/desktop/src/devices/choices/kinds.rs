//! The same instruments and effects can go at the top or in a chain.

use project::{Chain, Device, Edit, RackEdit};
use studio::{Command, KNOWN, Known};

use super::{Choice, Choices, ROWS, Search, beside};
use crate::{Window, window::Menu};

impl Window {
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
        let search = Search::of(&self.search.text);
        let fits = |parts: &[&str]| search.fits(parts);
        let first = replacing.and_then(|at| devices.get(at));
        let choice = |name: &str, on, device, control: Option<&str>| {
            let control = control.map(str::to_owned);
            let edit = Command::Edit(change(device, control));
            Choice::new(name.to_owned(), on, edit)
        };
        let own = KNOWN.iter().filter(|known| known.instrument == instruments);
        let own = own.filter(|known| fits(&[known.name]));
        let own = own.map(|known: &Known| {
            let on = first.is_some_and(|first| first.kind == known.kind);
            choice(known.name, on, known.device(), known.control)
        });
        let mut shown: Vec<_> = own.collect();

        let playing = self.studio.project().plugins().into_iter();
        let mut playing =
            playing.filter(|plugin| plugin.track == track && Some(plugin.device) == replacing);
        let playing = playing.next().filter(|_| instruments);
        let playing = playing.map(|plugin| (plugin.format, plugin.id));
        let all = self.studio.plugins();
        let plugins = all.iter().enumerate();
        let mut plugins = plugins.filter(|(_, plugin)| {
            let parts = [&plugin.name, &plugin.vendor, plugin.format.name()];
            plugin.is_instrument == instruments && fits(&parts)
        });
        let room = ROWS.saturating_sub(shown.len());
        shown.extend(plugins.by_ref().take(room).map(|(index, plugin)| {
            let on = playing == Some((plugin.format, plugin.id.as_str()));
            Choice {
                beside: beside(&all, index),
                ..choice(&plugin.name, on, plugin.device(), None)
            }
        }));
        let more = plugins.count();
        Choices { shown, more }
    }
}
