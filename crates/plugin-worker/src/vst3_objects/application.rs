//! Who we are, and what a plugin can get from us.

use std::{ffi::c_void, ptr};

use vst3::{
    Class, ComPtr, ComWrapper, Interface,
    Steinberg::{
        FUnknown, IPlugView, TUID,
        Vst::{
            IAttributeList, IAudioProcessor, IComponent, IConnectionPoint, IEditController,
            IHostApplication, IHostApplicationTrait, IMessage, IPlugInterfaceSupport,
            IPlugInterfaceSupportTrait, String128,
        },
        kInvalidArgument, kResultFalse, kResultOk, kResultTrue, tresult,
    },
    com_scrape_types::{Guid, Unknown},
};

use super::{Attributes, Message, put, write_text};

/// What we use of a plugin, if it has it.
const USED: [Guid; 5] = [
    IComponent::IID,
    IAudioProcessor::IID,
    IEditController::IID,
    IConnectionPoint::IID,
    IPlugView::IID,
];

pub(crate) struct Application {
    name: String128,
}

impl Class for Application {
    type Interfaces = (IHostApplication, IPlugInterfaceSupport);
}

impl Application {
    /// A name longer than 127 units is cut short.
    pub(crate) fn new(name: &str) -> ComWrapper<Self> {
        let mut room = [0; 128];
        write_text(name, &mut room);
        ComWrapper::new(Self { name: room })
    }
}

/// Something new of the kind that a plugin asks for.
fn make(kind: &Guid) -> Option<ComPtr<FUnknown>> {
    if *kind == IMessage::IID {
        Message::new().to_com_ptr()
    } else if *kind == IAttributeList::IID {
        Attributes::new().to_com_ptr()
    } else {
        None
    }
}

impl IHostApplicationTrait for Application {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        // SAFETY: it is null or room for a name.
        unsafe { put(name, self.name) }
    }

    unsafe fn createInstance(
        &self,
        kind: *mut TUID,
        interface: *mut TUID,
        made: *mut *mut c_void,
    ) -> tresult {
        // SAFETY: it is null or room for a pointer.
        let went = unsafe { put(made, ptr::null_mut()) };
        if went != kResultOk || kind.is_null() || interface.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: both are ids, which are 16 bytes that may lie anywhere.
        let (kind, interface) = unsafe { (*kind.cast::<Guid>(), *interface.cast::<Guid>()) };
        let new = make(&kind);
        // SAFETY: it is one of ours. It is counted for the plugin, and `new` lets go
        // of its own count.
        let new =
            new.and_then(|new| unsafe { FUnknown::query_interface(new.as_ptr(), &interface) });
        match new {
            // SAFETY: there is room, or this would be over.
            Some(new) => unsafe { put(made, new) },
            None => kResultFalse,
        }
    }
}

impl IPlugInterfaceSupportTrait for Application {
    unsafe fn isPlugInterfaceSupported(&self, interface: *const TUID) -> tresult {
        if interface.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: it is an id, which is 16 bytes that may lie anywhere.
        let interface = unsafe { *interface.cast::<Guid>() };
        if USED.contains(&interface) {
            kResultTrue
        } else {
            kResultFalse
        }
    }
}
