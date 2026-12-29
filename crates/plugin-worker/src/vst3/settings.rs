//! What can be turned on a plugin.

use std::collections::HashMap;

use ::vst3::{
    ComPtr, ComWrapper,
    Steinberg::{
        Vst::{
            IEditController, IEditControllerTrait, IUnitInfo, IUnitInfoTrait, ParameterInfo,
            UnitInfo, kRootUnitId,
        },
        kResultOk,
    },
};

use super::Vst3;
use crate::{vst3::handler::Turned, vst3_objects::text};

/// The most settings that are looked at. Some samplers have a few thousand.
const SETTINGS: i32 = 1 << 14;

/// How deep groups of settings are looked into.
const DEEPEST: usize = 8;

/// Something of ours as a plugin sees it. It has to outlive the call.
pub(super) fn given<T: ::vst3::Interface, C: ::vst3::Class>(object: &ComWrapper<C>) -> *mut T {
    let given = object.as_com_ref::<T>();
    given.map_or(std::ptr::null_mut(), |given| given.as_ptr())
}

/// Where the window's half has a setting.
pub(super) fn value(controller: &ComPtr<IEditController>, id: u32) -> f64 {
    // SAFETY: that is how it is called.
    unsafe { controller.getParamNormalized(id) }
}

/// The names of the groups that settings are in, with the ones around them in
/// front.
pub(super) fn groups(controller: &ComPtr<IEditController>) -> HashMap<i32, String> {
    let Some(about) = controller.cast::<IUnitInfo>() else {
        return HashMap::new();
    };
    // SAFETY: that is how it is called.
    let count = unsafe { about.getUnitCount() }.clamp(0, SETTINGS);
    let units = (0..count).filter_map(|index| {
        // SAFETY: it is only numbers, for which 0 is a value.
        let mut unit: UnitInfo = unsafe { std::mem::zeroed() };
        // SAFETY: there is room for what it writes.
        let went = unsafe { about.getUnitInfo(index, &raw mut unit) };
        (went == kResultOk).then(|| (unit.id, (unit.parentUnitId, text(&unit.name))))
    });
    let units: HashMap<_, _> = units.collect();
    let whole = |&id: &i32| {
        let (mut names, mut next) = (vec![], id);
        // A group that is in itself has no end.
        while names.len() < DEEPEST
            && next != kRootUnitId
            && let Some((around, name)) = units.get(&next)
        {
            names.push(name.as_str());
            next = *around;
        }
        names.reverse();
        (id, names.join("/"))
    };
    units.keys().map(whole).collect()
}

impl Vst3 {
    pub(super) fn count_settings(&self) -> i32 {
        let controller = self.controller.as_ref();
        // SAFETY: that is how it is called.
        let count = controller.map_or(0, |controller| unsafe { controller.getParameterCount() });
        count.clamp(0, SETTINGS)
    }

    /// Every setting and where it is, as the window's half has it. The unit of each is
    /// remembered.
    pub(super) fn values(&mut self) -> Vec<Turned> {
        let Some(controller) = &self.controller else {
            return vec![];
        };
        let mut units = HashMap::new();
        let values = (0..self.count_settings()).filter_map(|index| {
            // SAFETY: it is only numbers, for which 0 is a value.
            let mut info: ParameterInfo = unsafe { std::mem::zeroed() };
            // SAFETY: there is room for what it writes.
            let went = unsafe { controller.getParameterInfo(index, &raw mut info) };
            if went != kResultOk || !super::automatable(&info) {
                return None;
            }
            units.insert(info.id, text(&info.units).trim().to_owned());
            Some((info.id, value(controller, info.id)))
        });
        let values = values.collect();
        self.units = units;
        values
    }

    /// The settings are somewhere else, and nobody has said where.
    pub(super) fn look_up(&self) {
        if let Some(controller) = &self.controller {
            for id in self.known.ids() {
                self.known.set((id, value(controller, id)));
            }
        }
    }
}
