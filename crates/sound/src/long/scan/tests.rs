use std::io::{self, Cursor, Read, Seek, SeekFrom};

use super::{Layout, Overview, PAGE, STEP, SoundError};
use crate::{HEAD, write};

/// Count only the reads of the sound, after finding its layout.
struct Disk {
    file: Cursor<Vec<u8>>,
    seeks: Vec<u64>,
    bytes: usize,
    fail_on: Option<usize>,
}

impl Seek for Disk {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = self.file.seek(to)?;
        self.seeks.push(at);
        Ok(at)
    }
}

impl Read for Disk {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.fail_on == Some(self.seeks.len()) {
            return Err(io::ErrorKind::ConnectionReset.into());
        }
        let read = self.file.read(into)?;
        self.bytes += read;
        Ok(read)
    }
}

fn recording() -> (Disk, Layout) {
    let mut frames = vec![[0.0; 2]; 4 * PAGE + 77];
    frames[PAGE - 1] = [0.0, -0.25];
    frames[2 * PAGE..=3 * PAGE].fill([0.5, -0.75]);
    frames[4 * PAGE + 76] = [f32::MAX, 0.0];
    let mut file = Cursor::new(write(48_000, &frames));
    let length = file.get_ref().len() as u64;
    let layout = Layout::find(&mut file, length).unwrap();
    let disk = Disk {
        file,
        seeks: vec![],
        bytes: 0,
        fail_on: None,
    };
    (disk, layout)
}

#[test]
fn the_forward_search_also_finds_the_peaks_and_the_loud_last_frame() {
    let (mut disk, layout) = recording();
    let overview = Overview::of(&mut disk, &layout).unwrap();
    // Two pages are still there at the turn. The last has only 77 frames.
    let seeks = [0, 1, 2, 3, 4, 2, 1, 0].map(|page| (HEAD + 8 * PAGE * page) as u64);
    assert_eq!(disk.seeks, seeks);
    assert_eq!(disk.bytes, 8 * (7 * PAGE + 77));
    let mut peaks = vec![[0.0; 2]; 4 * PAGE / STEP + 1];
    peaks[PAGE / STEP - 1] = [-0.25, 0.0];
    peaks[2 * PAGE / STEP..=3 * PAGE / STEP].fill([-0.75, 0.5]);
    peaks[4 * PAGE / STEP] = [0.0, f32::MAX];
    assert_eq!(&*overview.peaks, &peaks[..]);
    assert!(!overview.has_headroom);
    assert_eq!(&*overview.attacks[0], &[PAGE - 1, 2 * PAGE, 4 * PAGE + 76]);
    assert_eq!(&*overview.attacks[1], &[PAGE - 1, 3 * PAGE, 4 * PAGE + 76]);
}

#[test]
fn a_failed_page_stops_the_search_in_either_direction() {
    for attempt in [1, 3, 6] {
        let (mut disk, layout) = recording();
        disk.fail_on = Some(attempt);
        let error = Overview::of(&mut disk, &layout).err();
        assert_eq!(
            error,
            Some(SoundError::Unreadable(io::ErrorKind::ConnectionReset))
        );
        assert_eq!(disk.seeks.len(), attempt);
    }
    let (mut disk, layout) = recording();
    disk.file.get_mut().truncate(HEAD + PAGE * 8 + 5);
    assert_eq!(
        Overview::of(&mut disk, &layout).err(),
        Some(SoundError::Broken)
    );
    assert_eq!(disk.seeks.len(), 2);
}
