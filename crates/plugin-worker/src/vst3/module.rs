//! The file that VST3 plugins are in, and what it says about them.

use std::{ffi::c_char, path::Path};

use ::vst3::{
    ComPtr, Interface,
    Steinberg::{
        FIDString, IPluginFactory, IPluginFactory2, IPluginFactory2Trait, IPluginFactory3,
        IPluginFactory3Trait, IPluginFactoryTrait, PClassInfo, PClassInfo2, PClassInfoW,
        PFactoryInfo, TUID, kResultOk,
    },
};
use plugins::Found;

use crate::{Anything, vst3_objects::text};

/// What a class is called that hears and makes sound.
const SOUND: &str = "Audio Module Class";

/// These can't be used on a track the ordinary way.
const UNFIT: [&str; 2] = ["OnlyARA", "OnlyOfflineProcess"];

/// The first category of what makes sound from notes. One that is an effect
/// first and an instrument second is an effect.
const INSTRUMENT: &str = "Instrument";
const EFFECT: &str = "Fx";

pub(crate) struct Module {
    factory: ComPtr<IPluginFactory>,
    /// It holds the code of all the others, so it stays until the end.
    _bundle: Bundle,
}

/// A plugin in the file, and the number that it is made by.
pub(super) struct Class {
    pub(super) id: TUID,
    pub(super) found: Found,
}

#[cfg(target_os = "macos")]
type Bundle = core_foundation::bundle::CFBundle;

#[cfg(not(target_os = "macos"))]
type Bundle = ();

/// Load the code of a file, and get the way to its classes.
#[cfg(target_os = "macos")]
fn open(path: &Path) -> Result<(Bundle, ComPtr<IPluginFactory>), Anything> {
    use std::ffi::c_void;

    use core_foundation::{base::TCFType, error::CFError, string::CFString, url::CFURL};
    use core_foundation_sys::bundle::{CFBundleLoadExecutableAndReturnError, CFBundleRef};

    type Enter = unsafe extern "system" fn(CFBundleRef) -> bool;
    type Factory = unsafe extern "system" fn() -> *mut IPluginFactory;

    // From `FoundationErrors.h`.
    const ANOTHER_COMPUTER: isize = 3585;
    const NOT_ALL_THERE: isize = 3588;

    let closed = "it could not be opened";
    let url = CFURL::from_path(path, true).ok_or(closed)?;
    let bundle = Bundle::new(url).ok_or(closed)?;
    let mut error = std::ptr::null_mut();
    let this = bundle.as_concrete_TypeRef();
    // SAFETY: it is a bundle, and there is room for the error. There is no way to
    // know what its code does, which is why this is a process of its own.
    if unsafe { CFBundleLoadExecutableAndReturnError(this, &raw mut error) } == 0 {
        // SAFETY: if there is one, it is ours.
        let error = (!error.is_null()).then(|| unsafe { CFError::wrap_under_create_rule(error) });
        return Err(match error.map(|error| error.code()) {
            Some(ANOTHER_COMPUTER) => "it is made for another kind of computer".into(),
            Some(NOT_ALL_THERE) => "something that it needs is not installed".into(),
            _ => closed.into(),
        });
    }
    let find = |name| {
        let found: *const c_void =
            bundle.function_pointer_for_name(CFString::from_static_string(name));
        (!found.is_null()).then_some(found)
    };
    let (Some(enter), Some(factory)) = (find("bundleEntry"), find("GetPluginFactory")) else {
        return Err("there are no plugins in it".into());
    };
    // SAFETY: the format says that a function of this name is one of these.
    let enter = unsafe { std::mem::transmute::<*const c_void, Enter>(enter) };
    // SAFETY: the same.
    let factory = unsafe { std::mem::transmute::<*const c_void, Factory>(factory) };
    // SAFETY: that is how it is called, and it is called once and first.
    if !unsafe { enter(bundle.as_concrete_TypeRef()) } {
        return Err("it did not want to be opened".into());
    }
    // SAFETY: that is how it is called. What comes back is ours.
    let factory = unsafe { ComPtr::from_raw(factory()) };
    Ok((bundle, factory.ok_or("there are no plugins in it")?))
}

#[cfg(not(target_os = "macos"))]
fn open(_: &Path) -> Result<(Bundle, ComPtr<IPluginFactory>), Anything> {
    Err("VST3 plugins only work on macOS so far".into())
}

/// Text that ends where it says, or where the room for it does.
fn narrow(text: &[c_char]) -> String {
    let bytes = text.iter().map(|&letter| letter.to_ne_bytes()[0]);
    let bytes: Vec<_> = bytes.take_while(|&byte| byte != 0).collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// A class's number, the way that everyone writes it.
fn written(id: &TUID) -> String {
    use std::fmt::Write;
    let mut text = String::new();
    for byte in id {
        let _never_fails = write!(text, "{:02X}", byte.to_ne_bytes()[0]);
    }
    text
}

impl Module {
    pub(super) fn open(path: &Path) -> Result<Self, Anything> {
        let (bundle, factory) = open(path)?;
        Ok(Self {
            factory,
            _bundle: bundle,
        })
    }

    /// Tell it who we are, if it wants to know.
    pub(super) fn meet(&self, host: *mut ::vst3::Steinberg::FUnknown) {
        if let Some(factory) = self.factory.cast::<IPluginFactory3>() {
            // SAFETY: it is a host, and whoever has it keeps it for as long as this.
            let _no_matter = unsafe { factory.setHostContext(host) };
        }
    }

    /// Every plugin in the file.
    pub(super) fn classes(&self) -> Vec<Class> {
        // SAFETY: that is how it is called.
        let count = unsafe { self.factory.countClasses() };
        // Some files have hundreds. Nobody has this many.
        (0..count.min(1 << 14))
            .filter_map(|index| self.class(index))
            .collect()
    }

    /// What it says about one of its classes, as well as it can.
    fn class(&self, index: i32) -> Option<Class> {
        let wide = self.factory.cast::<IPluginFactory3>().and_then(|factory| {
            // SAFETY: it is only numbers, for which 0 is a value.
            let mut info: PClassInfoW = unsafe { std::mem::zeroed() };
            // SAFETY: there is room for what it writes.
            let went = unsafe { factory.getClassInfoUnicode(index, &raw mut info) };
            (went == kResultOk).then(|| {
                let texts = [text(&info.name), text(&info.vendor), text(&info.version)];
                (
                    info.cid,
                    narrow(&info.category),
                    narrow(&info.subCategories),
                    texts,
                )
            })
        });
        let more = || {
            let factory = self.factory.cast::<IPluginFactory2>()?;
            // SAFETY: it is only numbers, for which 0 is a value.
            let mut info: PClassInfo2 = unsafe { std::mem::zeroed() };
            // SAFETY: there is room for what it writes.
            let went = unsafe { factory.getClassInfo2(index, &raw mut info) };
            (went == kResultOk).then(|| {
                let texts = [
                    narrow(&info.name),
                    narrow(&info.vendor),
                    narrow(&info.version),
                ];
                (
                    info.cid,
                    narrow(&info.category),
                    narrow(&info.subCategories),
                    texts,
                )
            })
        };
        let least = || {
            // SAFETY: it is only numbers, for which 0 is a value.
            let mut info: PClassInfo = unsafe { std::mem::zeroed() };
            // SAFETY: there is room for what it writes.
            let went = unsafe { self.factory.getClassInfo(index, &raw mut info) };
            (went == kResultOk).then(|| {
                let texts = [narrow(&info.name), String::new(), String::new()];
                (info.cid, narrow(&info.category), String::new(), texts)
            })
        };
        let (id, category, kinds, [name, vendor, version]) = wide.or_else(more).or_else(least)?;
        let mut kinds = kinds.split('|');
        if category != SOUND || kinds.clone().any(|kind| UNFIT.contains(&kind)) {
            return None;
        }
        let main = kinds.find(|&kind| kind == INSTRUMENT || kind == EFFECT);
        let vendor = if vendor.is_empty() {
            self.vendor()
        } else {
            vendor
        };
        Some(Class {
            id,
            found: Found {
                id: written(&id),
                name,
                vendor,
                version,
                is_instrument: main == Some(INSTRUMENT),
            },
        })
    }

    /// Who made the file, for classes that don't say.
    fn vendor(&self) -> String {
        // SAFETY: it is only numbers, for which 0 is a value.
        let mut info: PFactoryInfo = unsafe { std::mem::zeroed() };
        // SAFETY: there is room for what it writes.
        let went = unsafe { self.factory.getFactoryInfo(&raw mut info) };
        if went == kResultOk {
            narrow(&info.vendor)
        } else {
            String::new()
        }
    }

    /// Make one of a class, as something that it can do.
    pub(super) fn make<I: Interface>(&self, id: &TUID) -> Option<ComPtr<I>> {
        let mut made = std::ptr::null_mut();
        let (id, wanted): (FIDString, FIDString) = (id.as_ptr(), I::IID.as_ptr().cast());
        // SAFETY: both are 16 bytes long, and there is room for the answer.
        let went = unsafe { self.factory.createInstance(id, wanted, &raw mut made) };
        // SAFETY: what comes back is what was asked for, and ours.
        let made = unsafe { ComPtr::from_raw(made.cast()) };
        made.filter(|_| went == kResultOk)
    }
}
