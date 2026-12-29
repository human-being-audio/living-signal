//! What one half of a plugin tells the other. Either may do so from any thread.

use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_void},
    ptr, slice,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
};

use vst3::{
    Class, ComWrapper,
    Steinberg::{
        FIDString,
        Vst::{
            IAttributeList, IAttributeList_::AttrID, IAttributeListTrait, IMessage, IMessageTrait,
            TChar,
        },
        kInvalidArgument, kResultFalse, kResultOk, tresult,
    },
};

use super::put;

/// Values by name. Setting one again replaces it, whatever kind it was.
pub(crate) struct Attributes(Mutex<HashMap<CString, Value>>);

enum Value {
    Whole(i64),
    Real(f64),
    /// Without the null at its end.
    Text(Vec<TChar>),
    /// Plugins get a pointer to these bytes. They stay where they are when the
    /// value moves.
    Bytes(Arc<[u8]>),
}

impl Class for Attributes {
    type Interfaces = (IAttributeList,);
}

impl Attributes {
    pub(crate) fn new() -> ComWrapper<Self> {
        ComWrapper::new(Self(Mutex::default()))
    }

    fn values(&self) -> MutexGuard<'_, HashMap<CString, Value>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// # Safety
    ///
    /// Unless `id` is null, it is a text that ends.
    unsafe fn set(&self, id: AttrID, value: Value) -> tresult {
        if id.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: the caller promises that it ends.
        let id = unsafe { CStr::from_ptr(id) };
        self.values().insert(id.to_owned(), value);
        kResultOk
    }

    /// What `take` makes of a value. It gets nothing out of the wrong kind.
    ///
    /// # Safety
    ///
    /// Unless `id` is null, it is a text that ends.
    unsafe fn get<T>(
        &self,
        id: AttrID,
        take: impl FnOnce(&Value) -> Option<T>,
    ) -> Result<T, tresult> {
        if id.is_null() {
            return Err(kInvalidArgument);
        }
        // SAFETY: the caller promises that it ends.
        let id = unsafe { CStr::from_ptr(id) };
        self.values().get(id).and_then(take).ok_or(kResultFalse)
    }
}

/// Hand over what was found. Without any, the plugin's own value stays.
///
/// # Safety
///
/// Unless `to` is null, there is room for a `T`.
unsafe fn give<T>(to: *mut T, found: Result<T, tresult>) -> tresult {
    match found {
        // SAFETY: the caller promises the same.
        Ok(found) => unsafe { put(to, found) },
        Err(why) => why,
    }
}

/// How much of a text there is room for. Some letters are two units long, and
/// half of one is not a letter.
fn fitting(text: &[TChar], room: usize) -> usize {
    // The first half of a letter, and then the second.
    let is_split = |units: &[TChar]| matches!(units, [0xD800..=0xDBFF, 0xDC00..=0xDFFF]);
    match room.checked_sub(1).and_then(|last| text.get(last..=room)) {
        Some(units) if is_split(units) => room - 1,
        _ => text.len().min(room),
    }
}

impl IAttributeListTrait for Attributes {
    unsafe fn setInt(&self, id: AttrID, value: i64) -> tresult {
        // SAFETY: names end.
        unsafe { self.set(id, Value::Whole(value)) }
    }

    unsafe fn getInt(&self, id: AttrID, value: *mut i64) -> tresult {
        let whole = |found: &Value| match found {
            Value::Whole(whole) => Some(*whole),
            _ => None,
        };
        // SAFETY: names end, and `value` is null or a number of the plugin's.
        unsafe { give(value, self.get(id, whole)) }
    }

    unsafe fn setFloat(&self, id: AttrID, value: f64) -> tresult {
        // SAFETY: names end.
        unsafe { self.set(id, Value::Real(value)) }
    }

    unsafe fn getFloat(&self, id: AttrID, value: *mut f64) -> tresult {
        let real = |found: &Value| match found {
            Value::Real(real) => Some(*real),
            _ => None,
        };
        // SAFETY: names end, and `value` is null or a number of the plugin's.
        unsafe { give(value, self.get(id, real)) }
    }

    unsafe fn setString(&self, id: AttrID, string: *const TChar) -> tresult {
        if string.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: it ends with a null, and nothing after that is read.
        let units = (0..).map(|at| unsafe { string.add(at).read_unaligned() });
        let text = units.take_while(|&unit| unit != 0).collect();
        // SAFETY: names end.
        unsafe { self.set(id, Value::Text(text)) }
    }

    /// The size is in bytes. What doesn't fit is left out, and there is always a
    /// null at the end, which the SDK's own forgets.
    unsafe fn getString(&self, id: AttrID, string: *mut TChar, size: u32) -> tresult {
        let room = size as usize / size_of::<TChar>();
        let (false, Some(room)) = (string.is_null(), room.checked_sub(1)) else {
            return kInvalidArgument;
        };
        let copy = |found: &Value| {
            let Value::Text(text) = found else {
                return None;
            };
            let length = fitting(text, room);
            let bytes = length * size_of::<TChar>();
            // SAFETY: there is room for these and a null after them. They are copied
            // as bytes, because the plugin's may lie anywhere.
            unsafe {
                let from = text.as_ptr().cast::<u8>();
                string.cast::<u8>().copy_from_nonoverlapping(from, bytes);
                string.add(length).write_unaligned(0);
            }
            Some(())
        };
        // SAFETY: names end.
        match unsafe { self.get(id, copy) } {
            Ok(()) => kResultOk,
            Err(why) => why,
        }
    }

    unsafe fn setBinary(&self, id: AttrID, data: *const c_void, size: u32) -> tresult {
        let bytes = match (data.is_null(), size) {
            (_, 0) => &[],
            (true, _) => return kInvalidArgument,
            // SAFETY: there are that many bytes, and nobody changes them meanwhile.
            (false, _) => unsafe { slice::from_raw_parts(data.cast::<u8>(), size as usize) },
        };
        // SAFETY: names end.
        unsafe { self.set(id, Value::Bytes(bytes.into())) }
    }

    /// The bytes are lent until this value is set again or the list is gone.
    unsafe fn getBinary(&self, id: AttrID, data: *mut *const c_void, size: *mut u32) -> tresult {
        if data.is_null() || size.is_null() {
            return kInvalidArgument;
        }
        let bytes = |found: &Value| match found {
            Value::Bytes(bytes) => Some((Arc::as_ptr(bytes).cast(), bytes.len())),
            _ => None,
        };
        // SAFETY: names end, and there is room for both answers.
        unsafe {
            match self.get(id, bytes) {
                Ok((bytes, length)) => {
                    put(data, bytes);
                    // It was one of these when it was set.
                    put(size, u32::try_from(length).unwrap_or(u32::MAX));
                    kResultOk
                }
                Err(why) => {
                    put(size, 0);
                    why
                }
            }
        }
    }
}

pub(crate) struct Message {
    id: Mutex<Option<Arc<CStr>>>,
    attributes: ComWrapper<Attributes>,
}

impl Class for Message {
    type Interfaces = (IMessage,);
}

impl Message {
    /// It has no name until it is given one.
    pub(crate) fn new() -> ComWrapper<Self> {
        ComWrapper::new(Self {
            id: Mutex::default(),
            attributes: Attributes::new(),
        })
    }

    fn id(&self) -> MutexGuard<'_, Option<Arc<CStr>>> {
        self.id.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl IMessageTrait for Message {
    /// It is lent until it is set again or the message is gone. Null if there is
    /// none, as it is in the SDK's own.
    unsafe fn getMessageID(&self) -> FIDString {
        let id = self.id();
        id.as_ref().map_or(ptr::null(), |id| id.as_ptr())
    }

    unsafe fn setMessageID(&self, id: FIDString) {
        let id = (!id.is_null()).then(|| {
            // SAFETY: it ends.
            Arc::from(unsafe { CStr::from_ptr(id) })
        });
        *self.id() = id;
    }

    /// It is lent, and stays as long as the message does.
    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        let list = self.attributes.as_com_ref();
        list.map_or(ptr::null_mut(), |list| list.as_ptr())
    }
}
