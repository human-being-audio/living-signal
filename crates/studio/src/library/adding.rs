//! Read a new sound for the song, the browser or the keys.

use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
};

use sound::{Pages, Recording, Sound};

use super::{Added, Checked, Disk, Pick, source::Found};

fn at(bytes: Vec<u8>, rate: Option<u32>) -> Result<(Sound, (u32, u64, u16)), String> {
    let recording = Recording::read(&bytes).map_err(|error| error.to_string())?;
    drop(bytes);
    let about = (
        recording.rate,
        recording.frames.len() as u64,
        recording.channels,
    );
    let sound = recording
        .at(rate.unwrap_or(about.0))
        .map_err(|error| error.to_string())?;
    Ok((sound, about))
}

/// Even a file that another reader knows is hashed afresh when
/// adding it after an audition.
pub(super) fn add_pick(pick: &Pick, rate: u32, pages: Pages) -> Added {
    pick.check()?;
    let disk = Disk {
        checked: Checked::default(),
        pages,
    };
    let (file, sound) = read(&pick.path, rate, &disk, None)?;
    if pick.heard.as_ref().is_some_and(|hash| hash != &file.hash) {
        return Err("the file changed. Audition it again".into());
    }
    Ok((file, sound))
}

/// A preview has a separate pool and remembers just this file.
pub(crate) fn audition(
    path: &Path,
    rate: u32,
    pages: Pages,
    checked: Checked,
    stop: Arc<AtomicBool>,
) -> Added {
    read(path, rate, &Disk { checked, pages }, Some(stop))
}

/// The waveform is in original frames even when the output rate
/// differs. Opening a draft neither adds a file nor starts playback.
pub(crate) fn sample_file(
    pick: &Pick,
    rate: u32,
    pages: Pages,
    checked: Checked,
    stop: Arc<AtomicBool>,
) -> Added {
    pick.check()?;
    let disk = Disk { checked, pages };
    let (info, original) = read_for(&pick.path, rate, &disk, Some(stop), None)?;
    if pick.heard.as_ref().is_some_and(|hash| hash != &info.hash) {
        return Err("The file changed. Audition it again".into());
    }
    Ok((info, original))
}

pub(super) fn read(path: &Path, rate: u32, disk: &Disk, stop: Option<Arc<AtomicBool>>) -> Added {
    read_for(path, rate, disk, stop, Some(rate))
}

fn read_for(
    path: &Path,
    rate: u32,
    disk: &Disk,
    stop: Option<Arc<AtomicBool>>,
    at_rate: Option<u32>,
) -> Added {
    let (found, hash) = disk
        .open_for(path, rate, stop)
        .map_err(|error| error.to_string())?;
    let (sound, about) = match found {
        Found::Short(bytes) => at(bytes, at_rate)?,
        Found::Long(file, about) => {
            let long = disk.long((file, about), at_rate.unwrap_or(about.rate));
            long.map_err(|error| error.to_string())?
        }
        Found::Neither(why) => return Err(why.to_string()),
    };
    Ok((project::Sound::new(path, hash, about), sound))
}
