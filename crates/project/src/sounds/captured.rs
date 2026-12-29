//! Restore both sides of a captured cut, including the origins used
//! on the pass that was heard.

use std::{cell::OnceCell, collections::HashMap};

use super::{Crossfade, Cut, Id, Project, Quarters, Reading, Sound};
use crate::{List, Recorded, edit::expansion::Expansion};

const MISSING: &str =
    "This take needs a sound or beat map that was removed. Undo the edit and try Capture again.";

impl Project {
    /// Index the original files once if the take needs them. A recorded
    /// input has a separate identity until it becomes a file.
    pub(crate) fn capture_files<'a>(
        &'a self,
        rate: u32,
        recorded: &'a HashMap<u64, Recorded>,
    ) -> impl Fn(&model::Clip, &mut List<Sound>, &mut Expansion) -> Result<Vec<Cut>, &'static str>
    {
        let sources = OnceCell::new();
        move |clip, files, budget| {
            let mut saved = vec![];
            for (index, cut) in clip.cuts().iter().enumerate() {
                if let Some(Recorded { sound, first }) = recorded.get(&cut.sound) {
                    if files.iter().all(|there| there.id != sound.id) {
                        files.push(sound.clone());
                    }
                    let from = sound.frame_of(cut.from.saturating_sub(*first), rate);
                    saved.push(Cut {
                        reading: Reading::new(sound.id, from),
                        at: cut.at,
                        length: cut.length,
                        offset: cut.offset,
                        ..Cut::default()
                    });
                    continue;
                }
                let (find, maps) =
                    sources.get_or_init(|| (self.sound_index(), crate::anchors::index(&self.maps)));
                let sound = find(Id::numbered(cut.sound)).ok_or(MISSING)?;
                let restored = restore(cut, clip.file_source(index), sound, rate, budget)?;
                // A join can be the only use of the outgoing file.
                Self::prepare_cut(&restored, rate, find, maps).ok_or(MISSING)?;
                saved.push(restored);
            }
            Ok(saved)
        }
    }
}

fn restore(
    cut: &model::Cut,
    source: Option<&model::FileSource>,
    sound: &Sound,
    rate: u32,
    budget: &mut Expansion,
) -> Result<Cut, &'static str> {
    // Two different file frames can round to the same playback frame.
    // Only the piece that played can tell them apart.
    let unknown = source
        .and_then(|s| s.fields.as_deref())
        .map(|text| crate::fields::unpack(text, budget))
        .transpose()?
        .unwrap_or_default();
    let reading = source
        .and_then(|s| s.window.as_deref())
        .map(|text| Reading::unpack(text, budget))
        .transpose()?;
    let reading = reading.unwrap_or_else(|| {
        let from = || sound.frame_of(cut.from, rate);
        Reading::new(sound.id, source.map_or_else(from, |s| s.frame))
    });
    let crossfade = if let Some(other) = &cut.crossfade {
        let text = source
            .and_then(|s| s.crossfade.as_deref())
            .ok_or("The crossfade in this take is missing its file position.")?;
        let mut join = Crossfade::unpack(text, other.before, budget)?;
        if let Some(follow) = &other.follow {
            join.reading.fade_offset = follow.fade_offset;
            join.reading.phase = follow.phase;
        }
        Some(join)
    } else {
        None
    };
    let fade_offset = cut
        .follow
        .as_ref()
        .map_or(Quarters::ZERO, |f| f.fade_offset);
    let offset = cut
        .offset
        .minus(fade_offset)
        .map_err(|_| "The fade in this take starts too far away.")?;
    Ok(Cut {
        number: 0,
        reading: Reading {
            sound: sound.id,
            fade_offset,
            phase: cut.follow.as_ref().and_then(|f| f.phase),
            gain: cut.window().map_or(model::ClipGain::UNITY, |w| w.gain),
            ..reading
        },
        at: cut.at,
        length: cut.length,
        offset,
        crossfade,
        unknown,
    })
}
