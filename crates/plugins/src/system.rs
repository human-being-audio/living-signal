//! What only the operating system can do: share memory between two processes,
//! wake one from the other, and have the audio in time.

#![expect(unsafe_code, reason = "these are calls to the operating system")]

use std::{io, ops::Deref, sync::atomic::AtomicU32, time::Duration};

/// Something that can be in memory that another process writes to at any time.
///
/// # Safety
/// Every pattern of bits is a value, all zeros among them, and every part of it
/// is atomic.
pub(crate) unsafe trait Shared: Sync + Sized {}

/// Memory that two processes see. Neither can make it shorter, because reading
/// past its end would stop the other.
pub(crate) struct Memory<T: Shared + 'static> {
    shared: &'static T,
    /// What the other process opens it by, until it has.
    name: Option<String>,
}

impl<T: Shared> Deref for Memory<T> {
    type Target = T;

    fn deref(&self) -> &T {
        self.shared
    }
}

#[cfg(unix)]
mod memory {
    use std::{
        ffi::CString,
        hash::{BuildHasher, RandomState},
        os::fd::{AsRawFd, FromRawFd, OwnedFd},
        ptr,
    };

    use super::{Memory, Shared, io};

    fn check(result: libc::c_int) -> io::Result<libc::c_int> {
        if result < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(result)
        }
    }

    fn open(name: &str, flags: libc::c_int) -> io::Result<OwnedFd> {
        let name = CString::new(name)?;
        let only_us: libc::c_uint = 0o600;
        // SAFETY: the name ends, and the call keeps nothing of it.
        let file = check(unsafe { libc::shm_open(name.as_ptr(), flags, only_us) })?;
        // SAFETY: it was just opened, and nothing else has it.
        Ok(unsafe { OwnedFd::from_raw_fd(file) })
    }

    /// `file` has to be at least as long as `T`.
    fn map<T: Shared>(file: &OwnedFd) -> io::Result<&'static T> {
        let both = libc::PROT_READ | libc::PROT_WRITE;
        // SAFETY: a new mapping, wherever the system wants it.
        let memory = unsafe {
            let file = file.as_raw_fd();
            libc::mmap(
                ptr::null_mut(),
                size_of::<T>(),
                both,
                libc::MAP_SHARED,
                file,
                0,
            )
        };
        if memory == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: it is long enough, starts on a page, and stays until `Memory`
        // is dropped. Whatever is in it is a `T`, and is only read and written
        // atomically.
        Ok(unsafe { &*memory.cast::<T>() })
    }

    impl<T: Shared> Memory<T> {
        /// New memory with nothing but zeros in it.
        pub(crate) fn new() -> io::Result<Self> {
            // Nobody can guess it, and there is room for 31 letters on macOS.
            let random = [(); 2].map(|()| RandomState::new().hash_one(()));
            let name = format!("/{:08x}{:016x}", random[0] >> 32, random[1]);
            let flags = libc::O_RDWR | libc::O_CREAT | libc::O_EXCL;
            let file = open(&name, flags)?;
            let memory = Self {
                shared: {
                    let size = libc::off_t::try_from(size_of::<T>());
                    let size = size.map_err(io::Error::other)?;
                    // SAFETY: a plain call on a file of ours. On macOS it works
                    // only once for each piece of memory.
                    check(unsafe { libc::ftruncate(file.as_raw_fd(), size) })?;
                    map(&file)?
                },
                name: Some(name),
            };
            Ok(memory)
        }

        /// What another process has made.
        pub(crate) fn open(name: &str) -> io::Result<Self> {
            let file = open(name, libc::O_RDWR)?;
            // SAFETY: all zeros is a `stat`, and the call fills it in.
            let size = unsafe {
                let mut about: libc::stat = std::mem::zeroed();
                check(libc::fstat(file.as_raw_fd(), &raw mut about))?;
                about.st_size
            };
            if usize::try_from(size).is_ok_and(|size| size >= size_of::<T>()) {
                let shared = map(&file)?;
                Ok(Self { shared, name: None })
            } else {
                Err(io::Error::other("the memory is too short"))
            }
        }

        pub(crate) fn name(&self) -> Option<&str> {
            self.name.as_deref()
        }

        /// Nobody else can open it from now on.
        pub(crate) fn hide(&mut self) {
            if let Some(Ok(name)) = self.name.take().map(CString::new) {
                // SAFETY: the name ends. It doesn't matter if it is gone already.
                unsafe { libc::shm_unlink(name.as_ptr()) };
            }
        }
    }

    impl<T: Shared> Drop for Memory<T> {
        fn drop(&mut self) {
            self.hide();
            let memory = ptr::from_ref(self.shared).cast_mut().cast();
            // SAFETY: it is this long, and nothing borrows from it any more.
            unsafe { libc::munmap(memory, size_of::<T>()) };
        }
    }
}

/// What is said on a system where a plugin can't have a process of its own yet.
#[cfg(not(unix))]
pub(crate) const NOT_YET: &str = "plugins can't be used on this system yet";

#[cfg(not(unix))]
mod memory {
    use super::{Memory, NOT_YET, Shared, io};

    impl<T: Shared> Memory<T> {
        pub(crate) fn new() -> io::Result<Self> {
            Err(io::Error::new(io::ErrorKind::Unsupported, NOT_YET))
        }

        pub(crate) fn open(_: &str) -> io::Result<Self> {
            Err(io::Error::new(io::ErrorKind::Unsupported, NOT_YET))
        }

        pub(crate) fn name(&self) -> Option<&str> {
            self.name.as_deref()
        }

        pub(crate) fn hide(&mut self) {
            self.name = None;
        }
    }
}

/// Sleep until someone calls [`wake`], or for this long. It can return sooner for
/// no reason. It doesn't sleep if `word` is not `old` any more.
#[cfg(target_os = "macos")]
pub(crate) fn sleep(word: &AtomicU32, old: u32, longest: Duration) {
    let nanos = u64::try_from(longest.as_nanos()).unwrap_or(u64::MAX).max(1);
    // SAFETY: the address is a word of ours, and it is only compared.
    unsafe {
        libc::os_sync_wait_on_address_with_timeout(
            word.as_ptr().cast(),
            old.into(),
            4,
            libc::OS_SYNC_WAIT_ON_ADDRESS_SHARED,
            libc::OS_CLOCK_MACH_ABSOLUTE_TIME,
            nanos,
        );
    }
}

/// Wake whoever sleeps on `word`, in whatever process.
#[cfg(target_os = "macos")]
pub(crate) fn wake(word: &AtomicU32) {
    let shared = libc::OS_SYNC_WAKE_BY_ADDRESS_SHARED;
    // SAFETY: the address is a word of ours, and it is not even read.
    unsafe { libc::os_sync_wake_by_address_all(word.as_ptr().cast(), 4, shared) };
}

#[cfg(target_os = "linux")]
pub(crate) fn sleep(word: &AtomicU32, old: u32, longest: Duration) {
    let longest = libc::timespec {
        tv_sec: longest.as_secs().try_into().unwrap_or(libc::time_t::MAX),
        tv_nsec: longest.subsec_nanos().into(),
    };
    // SAFETY: the address is a word of ours, and it is only compared.
    unsafe {
        let (word, longest) = (word.as_ptr(), &raw const longest);
        libc::syscall(libc::SYS_futex, word, libc::FUTEX_WAIT, old, longest);
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn wake(word: &AtomicU32) {
    // SAFETY: the address is a word of ours, and it is not even read.
    unsafe {
        libc::syscall(libc::SYS_futex, word.as_ptr(), libc::FUTEX_WAKE, i32::MAX);
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) fn sleep(_: &AtomicU32, _: u32, _: Duration) {
    std::thread::yield_now();
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) const fn wake(_: &AtomicU32) {}

/// End this process at once, without the goodbyes that the usual way says.
pub fn leave() -> ! {
    #[cfg(unix)]
    // SAFETY: it does not come back.
    unsafe {
        libc::_exit(0)
    }
    #[cfg(not(unix))]
    std::process::exit(0)
}

/// Ask for the scheduling that audio threads get, for this one. `period` is how
/// often it has something to do. `false` if there is none to be had.
#[cfg(target_os = "macos")]
#[must_use]
pub fn hurry(period: Duration) -> bool {
    #[expect(deprecated, reason = "what they ask us to use instead only calls it")]
    // SAFETY: plain calls about our own thread. The policy is as long as it says.
    unsafe {
        let mut base = libc::mach_timebase_info { numer: 0, denom: 0 };
        if libc::mach_timebase_info(&raw mut base) != 0 || base.numer == 0 {
            return false;
        }
        let ticks = |time: Duration| {
            let ticks = time.as_nanos() * u128::from(base.denom) / u128::from(base.numer);
            u32::try_from(ticks).unwrap_or(u32::MAX)
        };
        let mut policy = libc::thread_time_constraint_policy_data_t {
            period: ticks(period),
            computation: ticks(period / 4),
            constraint: ticks(period / 2),
            preemptible: 1,
        };
        let count = size_of_val(&policy) / size_of::<libc::integer_t>();
        libc::thread_policy_set(
            libc::mach_thread_self(),
            libc::THREAD_TIME_CONSTRAINT_POLICY.try_into().unwrap_or(2),
            (&raw mut policy).cast(),
            count.try_into().unwrap_or(4),
        ) == 0
    }
}

#[cfg(not(target_os = "macos"))]
#[must_use]
pub const fn hurry(_: Duration) -> bool {
    false
}
