//! An unreadable clock or bank stays together until it can be repaired.
use super::{super::parts::Group, OrKept, Reader};

impl Reader<'_> {
    pub(super) fn maps(&mut self, all: Group<'_, crate::BeatMap>) -> crate::List<crate::BeatMap> {
        let all = match all {
            OrKept::Part(list) => list,
            OrKept::Kept(raw) => {
                self.beside.keep_map(None, raw);
                self.mends
                    .keep("the list of beat maps, which can't be read and is kept".into());
                return crate::List::default();
            }
        };
        all.into_iter()
            .enumerate()
            .filter_map(|(place, map)| match map {
                OrKept::Part(map) => Some(map.into_owned()),
                OrKept::Kept(raw) => {
                    self.beside.keep_map(Some(place), raw);
                    self.mends.keep(format!(
                        "beat map {}, which can't be read and is kept",
                        place + 1
                    ));
                    None
                }
            })
            .collect::<Vec<_>>()
            .into()
    }
    pub(super) fn banks(&mut self, all: Group<'_, crate::PadBank>) -> crate::List<crate::PadBank> {
        let all = match all {
            OrKept::Part(list) => list,
            OrKept::Kept(raw) => {
                self.beside.keep_bank(None, raw);
                self.mends
                    .keep("the list of slice banks, which can't be read and is kept".into());
                return crate::List::default();
            }
        };
        all.into_iter()
            .enumerate()
            .filter_map(|(place, bank)| {
                let raw = match bank {
                    OrKept::Part(bank) if bank.valid(&self.places.tracks, &self.places.clips) => {
                        self.places.pads.extend(bank.pads.iter().map(|pad| pad.id));
                        return Some(bank.into_owned());
                    }
                    OrKept::Part(bank) => serde_json::to_value(bank).unwrap_or_default(),
                    OrKept::Kept(raw) => raw,
                };
                self.beside.keep_bank(Some(place), raw);
                self.mends.keep(format!(
                    "slice bank {}, which can't play and is kept",
                    place + 1
                ));
                None
            })
            .collect()
    }
}

impl Reader<'_> {
    pub(super) fn comps<'s>(
        &mut self,
        all: Group<'_, crate::Comp>,
        clips: &[crate::Clip],
        file: &impl Fn(crate::Id) -> Option<&'s crate::Sound>,
        clocks: &crate::anchors::Maps,
    ) -> crate::List<crate::Comp> {
        let all = match all {
            OrKept::Part(list) => list,
            OrKept::Kept(raw) => {
                self.beside.keep_comp(None, raw);
                self.mends
                    .keep("the list of take lanes, which can't be read and is kept".into());
                return crate::List::default();
            }
        };
        let mut checked = crate::comp::check::Checked::default();
        let find = |id| clips.get(*self.places.clips.get(&id)? as usize);
        all.into_iter()
            .enumerate()
            .filter_map(|(place, comp)| {
                let raw = match comp {
                    OrKept::Part(comp) if checked.include(&comp, &find, file, clocks) => {
                        return Some(comp.into_owned());
                    }
                    // A repaired id must never silently give a damaged group
                    // the power to change a different clip.
                    OrKept::Part(comp) => serde_json::json!({"unreadable":comp}),
                    OrKept::Kept(raw) => raw,
                };
                self.beside.keep_comp(Some(place), raw);
                self.mends.keep(format!(
                    "take lanes {}, which can't be edited and are kept",
                    place + 1
                ));
                None
            })
            .collect()
    }
}
