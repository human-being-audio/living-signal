//! Whether what was written has reached the disk.

use std::{
    fs::File,
    io::{self, ErrorKind},
};

/// Have everything that was written to a file reach its disk, as far as the disk can say
/// so. A Mac asks the drive to empty its own cache too. A network drive can't, and says that
/// it doesn't know how. That is no reason to throw the file away: it is as safe there as
/// that drive makes it.
///
/// # Errors
/// The disk is full, broken or gone. The file may not be whole.
pub fn make_last(file: &File) -> io::Result<()> {
    #[expect(clippy::disallowed_methods, reason = "this is the only place for it")]
    let asked = file.sync_all();
    match asked {
        Err(error) if error.kind() == ErrorKind::Unsupported => Ok(()),
        asked => asked,
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    /// The folder of the devices is a disk of its own that can't do it, and answers with the
    /// same number as a network drive.
    #[test]
    fn a_disk_that_cannot_empty_its_cache_is_no_failure_and_anything_else_is() {
        let folder = File::open("/dev").unwrap();
        #[expect(clippy::disallowed_methods, reason = "to see that it is refused")]
        let refused = folder.sync_all();
        assert_eq!(refused.unwrap_err().raw_os_error(), Some(45));
        make_last(&folder).unwrap();
        // This is no disk at all.
        let nothing = File::open("/dev/null").unwrap();
        assert_eq!(make_last(&nothing).unwrap_err().raw_os_error(), Some(19));
    }
}
