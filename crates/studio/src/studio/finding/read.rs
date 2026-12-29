//! Only the bounded excerpt and a small overview leave the reader.
//! A long sound uses a separate page pool, even on a busy stage.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering::Relaxed},
};

use headless::Frame;
use sound::{Pages, Patience, Sound};

use super::{Pick, SoundChoice, output::FADE};
use crate::library::audition;

const POINTS: usize = 512;
pub(super) const LIMIT: usize = 1_920_000;

#[derive(Debug)]
pub struct Audition {
    pub file: SoundChoice,
    /// A new overview even for the same path after a change on disk.
    pub revision: project::Id,
    /// Whole file, in the rate on disk.
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
    /// Start and length of the prepared excerpt at the output rate.
    pub start: usize,
    pub length: usize,
    pub whole: usize,
    /// Both channels together, from the same view as the excerpt.
    pub peaks: Box<[[f32; 2]]>,
}

/// Keep a single verified view for moving about within a file.
/// Never reuse it across folder changes, rate changes or a stale stamp.
pub(super) struct Recent {
    file: SoundChoice,
    checked: project::Checked,
    info: project::Sound,
    sound: Sound,
}

impl Recent {
    pub(super) fn is_for(&self, file: SoundChoice, rate: u32) -> bool {
        self.file == file && self.sound.rate() == rate
    }
}

pub(super) struct Prepared {
    pub(super) recent: Recent,
    pub(super) about: Audition,
    pub(super) hash: String,
    pub(super) frames: Box<[Frame]>,
}

fn overview(sound: &Sound) -> Box<[[f32; 2]]> {
    let length = sound.length();
    let point = |n: usize| length / POINTS * n + (length % POINTS) * n / POINTS;
    (0..POINTS)
        .map(|n| {
            let at = point(n);
            sound.peak(at, point(n + 1).max(at + 1))
        })
        .collect()
}

pub(super) fn prepare(
    pick: &Pick,
    file: SoundChoice,
    from: u16,
    rate: u32,
    pages: Pages,
    prior: Option<Recent>,
    stop: &Arc<AtomicBool>,
) -> Result<Prepared, String> {
    pick.check()?;
    let valid =
        |recent: &Recent| recent.checked.known(&pick.path).as_ref() == Some(&recent.info.hash);
    let recent = if let Some(known) = prior.filter(valid) {
        known
    } else {
        let checked = project::Checked::default();
        let (info, sound) = audition(&pick.path, rate, pages, checked.clone(), Arc::clone(stop))?;
        Recent {
            file,
            checked,
            info,
            sound,
        }
    };
    let Recent { info, sound, .. } = &recent;
    let whole = sound.length();
    let from = usize::from(from);
    let start = whole / 1000 * from + (whole % 1000) * from / 1000;
    let limit = LIMIT.min((rate as usize).saturating_mul(10));
    let length = whole.saturating_sub(start).min(limit);
    if length == 0 {
        return Err("There is no sound here".into());
    }
    let mut frames = vec![[0.0; 2]; length].into_boxed_slice();
    for (n, block) in frames.chunks_mut(sound::PAGE).enumerate() {
        if stop.load(Relaxed) {
            return Err("Audition stopped".into());
        }
        sound.read(start + n * sound::PAGE, block, Patience::Endless);
        if let Some(why) = sound.trouble() {
            return Err(why.to_string());
        }
    }
    if sound.missed() != 0 {
        return Err("Part of the file could not be read".into());
    }
    level(&mut frames, start > 0, start + length < whole)?;
    Ok(Prepared {
        about: Audition {
            file,
            revision: info.id,
            rate: info.rate,
            channels: info.channels,
            frames: info.frames,
            start,
            length,
            whole,
            peaks: overview(sound),
        },
        hash: info.hash.clone(),
        recent,
        frames,
    })
}

pub(super) fn level(frames: &mut [Frame], inside: bool, short: bool) -> Result<(), String> {
    let mut peak = 1.0_f32;
    for sample in frames.iter().flatten() {
        if !sample.is_finite() {
            return Err("The sound is too loud to audition".into());
        }
        peak = peak.max(sample.abs());
    }
    let gain = 0.25 / peak;
    for frame in frames.iter_mut() {
        frame[0] *= gain;
        frame[1] *= gain;
    }
    if inside {
        taper(frames.iter_mut());
    }
    if short {
        taper(frames.iter_mut().rev());
    }
    Ok(())
}

fn taper<'a>(frames: impl Iterator<Item = &'a mut Frame>) {
    for (n, frame) in (0..FADE).zip(frames) {
        let scale = f32::from(n) / f32::from(FADE);
        frame[0] *= scale;
        frame[1] *= scale;
    }
}
