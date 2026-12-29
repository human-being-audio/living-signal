//! A lane added during the same take as another was removed must
//! still have a real target in the recovery copy.

use std::collections::HashSet;

use crate::{Id, Project, Track};

impl Project {
    pub(super) fn include_family(
        &mut self,
        target: usize,
        from: &Track,
        slot: usize,
        moved: impl Fn(u32) -> Option<u32>,
        here: &mut HashSet<Id>,
    ) -> bool {
        let Some(old) = self.strip(target) else {
            return false;
        };
        let master = target == self.tracks.len();
        let Ok(layout) = from.layout(master) else {
            return false;
        };
        let instrument = slot < layout.after_instrument;
        let family = if instrument {
            0..layout.after_instrument
        } else {
            let mut roots = layout.children(0..from.devices.len());
            let Some(start) = roots.find(|&i| (i..layout.devices[i].after).contains(&slot)) else {
                return false;
            };
            start..layout.devices[start].after
        };
        let mut copy = from.devices[family].to_vec();
        let ids: HashSet<_> = copy.iter().flat_map(crate::Device::destinations).collect();
        let mut replace = old.devices.len()..old.devices.len();
        if instrument {
            let Ok(old_layout) = old.layout(master) else {
                return false;
            };
            replace = 0..old_layout.after_instrument;
        } else if let Some(start) = old.devices.iter().position(|d| ids.contains(&d.id)) {
            let end = old
                .devices
                .iter()
                .rposition(|d| ids.contains(&d.id))
                .unwrap_or(start);
            replace = start..end + 1;
        }
        let replacing: HashSet<_> = old.devices[replace.clone()]
            .iter()
            .flat_map(crate::Device::destinations)
            .collect();
        let together = replacing.is_subset(&ids)
            && ids
                .iter()
                .all(|id| !here.contains(id) || replacing.contains(id));
        if together {
            for device in &mut copy {
                if let Some(by) = device.listens_to() {
                    device.listen_to(moved(by));
                }
            }
            let mut trial = self.clone();
            if let Some(strip) = trial.strip_mut(target) {
                strip.devices.splice(replace, copy.iter().cloned());
                if trial.check_layer_ids().is_ok()
                    && trial.check_racks().is_ok()
                    && trial.check_keys().is_ok()
                    && trial.check_ports().is_ok()
                {
                    here.extend(ids);
                    *self = trial;
                    return true;
                }
            }
        }
        // Two incompatible versions. Neither can take the other's
        // addresses, worker or side inputs. Keep both sets of lanes.
        let mut extra = Track {
            name: format!("Recovered {}", from.name),
            ..Track::default()
        };
        extra.mix.muted = true;
        crate::racks::remap(&mut copy, |id| here.contains(&id));
        for device in &mut copy {
            here.extend(device.destinations());
            device.inputs = crate::Connections::default();
            if device.listens_to().is_some() {
                device.listen_to(None);
            }
        }
        extra.devices = copy;
        self.tracks.push(extra);
        true
    }
}
