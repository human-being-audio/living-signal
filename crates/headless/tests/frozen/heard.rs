//! What a song sounds like, in a form that is small and says where a difference begins.
//!
//! Each line is a quarter of a second. It begins with its first frame and what the mix is
//! on that frame, to the last bit. Then there is a number for all the bits of the mix in
//! it, and one for each stem.

use std::{collections::HashMap, fmt::Write as _, sync::Arc};

use headless::{Export, FindSound, Frame, Quantize, Rig, Session, Setup, Which, build_for, export};
use project::Project;
use sound::Sound;
use timing::Quarters;

use crate::{files, synth};

/// Where the last clip on the Arrangement ends.
pub(crate) const END: Quarters = Quarters::whole(32);

/// A song at one sample rate, with the files that it needs.
pub(crate) struct Band<'a> {
    project: &'a Project,
    rate: u32,
    sounds: HashMap<u64, Sound>,
}

impl<'a> Band<'a> {
    pub(crate) fn new(project: &'a Project, rate: u32) -> Self {
        let sounds = files::sounds(project, rate);
        Self {
            project,
            rate,
            sounds,
        }
    }

    pub(crate) fn rig(&self) -> Rig {
        let synth = synth::synth();
        let find = |track: usize, device: usize| {
            let device = &self.project.tracks.get(track)?.devices[device];
            (device.settings.get("name")? == "Synth").then(|| Arc::clone(&synth))
        };
        let sounds: &FindSound<'_> = &|id| self.sounds.get(&id).cloned();
        let built = build_for(self.project, self.rate, None, (&find, sounds));
        built.expect("it can be played").rig
    }

    fn session(&self, setup: Setup) -> Session {
        let song = self.project.song(self.rate).expect("it can be played");
        Session::new(song, self.rig(), setup).expect("it fits")
    }

    /// The whole Arrangement, until it has rung out.
    pub(crate) fn export(&self) -> Export {
        let song = self.project.song(self.rate).expect("it can be played");
        export(&song, self.rig(), END).expect("nothing fails")
    }

    /// The mix of the Arrangement, from the frame on which an export begins, and in other
    /// blocks than that has.
    pub(crate) fn mix(&self, engine: Which, run_up: u32, frames: usize) -> Vec<Frame> {
        let mut session = self.session(Setup {
            engine,
            ..Setup::default()
        });
        let first = (session.wait().get() - run_up) as usize;
        let mut left = u32::try_from(first + frames).expect("a short song");
        while left > 0 {
            let block = left.min(977);
            session.render(block).expect("nothing fails");
            left -= block;
        }
        session.heard()[first..first + frames].to_vec()
    }

    /// Ten seconds of a performance in the song's own loop. One scene is launched on
    /// beat 1 and lands on beat 4, and another on beat 9 and lands on beat 12.
    pub(crate) fn performed(&self, engine: Which) -> Vec<Frame> {
        let mut session = self.session(Setup {
            engine,
            looping: self.project.looping(),
            ..Setup::default()
        });
        let first = session.wait().get() as usize;
        for beat in 0..20 {
            if let Some(row) = [1, 9].iter().position(|&at| at == beat) {
                let scene = self.project.scene(row).expect("it is there");
                let launch = session.launch(&scene, Quantize::Bar).expect("it fits");
                assert_eq!(launch.position, Quarters::whole([4, 12][row]));
            }
            for _ in 0..50 {
                session.render(self.rate / 100).expect("nothing fails");
            }
        }
        session.heard()[first..].to_vec()
    }
}

/// The bits of a frame. The two signs of zero are the same silence, and nothing else is
/// taken for the same.
pub(crate) fn bits(frame: Frame) -> [u32; 2] {
    frame.map(|side| (side + 0.0).to_bits())
}

/// The first frame on which two mixes are different, if there is one.
pub(crate) fn first_difference(one: &[Frame], other: &[Frame]) -> Option<usize> {
    let mut both = one.iter().zip(other);
    let different = both.position(|(one, other)| bits(*one) != bits(*other));
    let shorter = one.len().min(other.len());
    different.or_else(|| (one.len() != other.len()).then_some(shorter))
}

/// FNV-1a over the bits of every frame.
pub(crate) fn number(frames: &[Frame]) -> u64 {
    let bits = frames.iter().flat_map(|frame| bits(*frame));
    bits.flat_map(u32::to_le_bytes)
        .fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
        })
}

/// The lines for some tracks that begin together and are equally long, the mix first.
pub(crate) fn lines(tracks: &[&[Frame]], rate: u32) -> String {
    let (block, mut text) = (rate as usize / 4, String::new());
    for first in (0..tracks[0].len()).step_by(block) {
        let end = tracks[0].len().min(first + block);
        let [left, right] = bits(tracks[0][first]);
        write!(text, "{first} {left:08x}:{right:08x}").expect("a String takes everything");
        for track in tracks {
            let number = number(&track[first..end]);
            write!(text, " {number:016x}").expect("a String takes everything");
        }
        text.push('\n');
    }
    text
}

/// An export in lines: the mix and the stems in the order of their tracks.
pub(crate) fn exported(file: &Export, rate: u32) -> String {
    let stems = file.stems.iter().map(Vec::as_slice);
    let tracks: Vec<_> = [file.mix.as_slice()].into_iter().chain(stems).collect();
    lines(&tracks, rate)
}
