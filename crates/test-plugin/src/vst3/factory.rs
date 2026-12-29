//! What a host finds first.

use std::{ffi::c_void, ptr};

use vst3::{
    Class, ComWrapper,
    Steinberg::{
        FIDString, FUnknown, IPluginFactory2Trait, IPluginFactory3, IPluginFactory3Trait,
        IPluginFactoryTrait, PClassInfo, PClassInfo_::ClassCardinality_::kManyInstances,
        PClassInfo2, PClassInfoW, PFactoryInfo, PFactoryInfo_::FactoryFlags_::kUnicode, TUID,
        Vst::ComponentFlags_::kDistributable, int32, kInvalidArgument, kNoInterface, kResultOk,
        tresult,
    },
    com_scrape_types::{Guid, Unknown},
};

use super::{
    CONTROLLER, PROCESSOR, controller::Controller, give, narrow, number, processor::Processor, wide,
};
use crate::sound::{NAME, VENDOR, VERSION};

/// A class that a host can make something of.
pub(super) struct About {
    id: TUID,
    category: &'static str,
    name: &'static str,
    kinds: &'static str,
    flags: int32,
}

const CLASSES: [About; 2] = [
    About {
        id: PROCESSOR,
        category: "Audio Module Class",
        name: NAME,
        kinds: "Instrument|Fx",
        // Its halves could even be on two computers.
        flags: number(kDistributable),
    },
    About {
        id: CONTROLLER,
        category: "Component Controller Class",
        name: "Exact Controller",
        kinds: "",
        flags: 0,
    },
];

/// The version of the headers that the bindings were made from.
const SDK: &str = "VST 3.8.0";

const MANY: int32 = number(kManyInstances);

pub(super) fn about(index: int32) -> Option<&'static About> {
    CLASSES.get(usize::try_from(index).ok()?)
}

pub(super) struct Factory;

impl Class for Factory {
    type Interfaces = (IPluginFactory3,);
}

impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        let about = PFactoryInfo {
            vendor: narrow(VENDOR),
            url: narrow(""),
            email: narrow(""),
            flags: number(kUnicode),
        };
        // SAFETY: the host has room for one.
        unsafe { give(info, Some(about)) }
    }

    unsafe fn countClasses(&self) -> int32 {
        2
    }

    unsafe fn getClassInfo(&self, index: int32, info: *mut PClassInfo) -> tresult {
        let about = about(index).map(|about| PClassInfo {
            cid: about.id,
            cardinality: MANY,
            category: narrow(about.category),
            name: narrow(about.name),
        });
        // SAFETY: the host has room for one.
        unsafe { give(info, about) }
    }

    unsafe fn createInstance(
        &self,
        class: FIDString,
        interface: FIDString,
        object: *mut *mut c_void,
    ) -> tresult {
        if class.is_null() || interface.is_null() || object.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: ids are 16 bytes, and there is room for a pointer.
        let (class, interface) = unsafe {
            object.write(ptr::null_mut());
            (class.cast::<TUID>().read(), interface.cast::<Guid>().read())
        };
        let made = match class {
            PROCESSOR => ComWrapper::new(Processor::new()).to_com_ptr::<FUnknown>(),
            CONTROLLER => ComWrapper::new(Controller::new()).to_com_ptr::<FUnknown>(),
            _ => None,
        };
        let Some(made) = made else {
            return kInvalidArgument;
        };
        // SAFETY: it is there. What comes back is the host's own part of it.
        match unsafe { FUnknown::query_interface(made.as_ptr(), &interface) } {
            // SAFETY: there is room for a pointer.
            Some(found) => unsafe { give(object, Some(found)) },
            None => kNoInterface,
        }
    }
}

impl IPluginFactory2Trait for Factory {
    unsafe fn getClassInfo2(&self, index: int32, info: *mut PClassInfo2) -> tresult {
        let about = about(index).map(|about| PClassInfo2 {
            cid: about.id,
            cardinality: MANY,
            category: narrow(about.category),
            name: narrow(about.name),
            classFlags: about.flags.cast_unsigned(),
            subCategories: narrow(about.kinds),
            vendor: narrow(VENDOR),
            version: narrow(VERSION),
            sdkVersion: narrow(SDK),
        });
        // SAFETY: the host has room for one.
        unsafe { give(info, about) }
    }
}

impl IPluginFactory3Trait for Factory {
    unsafe fn getClassInfoUnicode(&self, index: int32, info: *mut PClassInfoW) -> tresult {
        let about = about(index).map(|about| PClassInfoW {
            cid: about.id,
            cardinality: MANY,
            category: narrow(about.category),
            name: wide(about.name),
            classFlags: about.flags.cast_unsigned(),
            subCategories: narrow(about.kinds),
            vendor: wide(VENDOR),
            version: wide(VERSION),
            sdkVersion: wide(SDK),
        });
        // SAFETY: the host has room for one.
        unsafe { give(info, about) }
    }

    unsafe fn setHostContext(&self, _: *mut FUnknown) -> tresult {
        kResultOk
    }
}
