use std::path::Path;

/// How many bytes there is still room for where a file is, for somebody who isn't an
/// administrator. `None` if the system doesn't say.
#[cfg(unix)]
#[must_use]
pub fn room(file: &Path) -> Option<u64> {
    use std::{ffi::CString, mem::MaybeUninit, os::unix::ffi::OsStrExt};

    let folder = CString::new(file.parent()?.as_os_str().as_bytes()).ok()?;
    let mut room = MaybeUninit::<libc::statvfs>::uninit();
    #[expect(unsafe_code, reason = "the standard library can't ask")]
    // SAFETY: the name ends with a zero, and what is written fits into what it is given.
    let status = unsafe { libc::statvfs(folder.as_ptr(), room.as_mut_ptr()) };
    if status != 0 {
        return None;
    }
    #[expect(unsafe_code, reason = "the standard library can't ask")]
    // SAFETY: it says that it has filled it in.
    let room = unsafe { room.assume_init() };
    #[expect(
        clippy::allow_attributes,
        reason = "how wide these are differs between systems"
    )]
    #[allow(
        clippy::useless_conversion,
        reason = "how wide these are differs between systems"
    )]
    let bytes = u64::from(room.f_bavail).checked_mul(u64::from(room.f_frsize));
    bytes
}

#[cfg(not(unix))]
#[must_use]
pub const fn room(_: &Path) -> Option<u64> {
    None
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn there_is_some_room_here_and_none_nowhere() {
        let here = std::env::temp_dir().join("anything");
        assert!(room(&here).is_some_and(|bytes| bytes > 0));
        assert_eq!(room(Path::new("/no/such/folder/anything")), None);
    }
}
