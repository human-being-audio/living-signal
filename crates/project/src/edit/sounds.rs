//! Clips that play sounds.

use timing::{ProjectFrame, Quarters};

use super::Onto;
use crate::{Clip, Cut, Id, Placement, Project, Reading, Slot, Sound, Track};

/// How much longer than whole bars a sound can be and still count as that long. Loops are
/// often cut a little late.
const SPARE: (i64, u32) = (1, 16);

impl Project {
    /// How long a clip has to be to hold a sound that begins at a place: whole bars, as
    /// long as the one it begins in.
    fn bars_for(&self, sound: &Sound, at: Quarters) -> Quarters {
        let bar = self.bar_at(at);
        let lasts = || {
            let tempo = self.pulse(sound.rate).ok()?.tempo;
            let begins = tempo.frame_at(at).ok()?.get();
            let ends = begins.checked_add(i64::try_from(sound.frames).ok()?)?;
            let ends = tempo.quarters_at(ProjectFrame::new(ends));
            ends.minus(at).ok()
        };
        let bars = |lasts: Quarters| {
            let spare = Quarters::new(SPARE.0, SPARE.1)?;
            let whole = lasts.minus(spare).ok()?.whole_steps(bar).ok()?;
            bar.times(whole.max(0).checked_add(1)?).ok()
        };
        lasts().and_then(bars).unwrap_or(bar)
    }

    /// The id that the song has for a sound. One that it has already isn't added again.
    pub(super) fn add_sound(&mut self, sound: &Sound) -> Id {
        // The library shares file bytes. An import does not become a
        // tape or acquire a recording's gaps by sharing its bytes.
        let known = self.sounds.iter().find(|known| {
            known.hash == sound.hash
                && known.recorded == sound.recorded
                && known.lost == sound.lost
                && (known.rate, known.frames, known.channels)
                    == (sound.rate, sound.frames, sound.channels)
        });
        if let Some(known) = known {
            return known.id;
        }
        self.sounds.push(sound.clone());
        sound.id
    }

    /// A failed placement cannot leave an empty track or an unused sound.
    fn on_new_track(&mut self, sound: &Sound, at: Quarters) {
        let mut next = self.clone();
        let track = self.tracks.len();
        next.insert_track(
            track,
            Track {
                name: sound.name.clone(),
                ..Track::default()
            },
        );
        next.put_sound(sound, Onto::At { track, at });
        if next.clips.len() > self.clips.len() {
            *self = next;
        }
    }

    pub(super) fn put_sound(&mut self, sound: &Sound, onto: Onto) {
        let is_there = match onto {
            Onto::Slot { track, row } => track < self.tracks.len() && row < self.scenes.len(),
            Onto::At { track, at } => track < self.tracks.len() && at >= Quarters::ZERO,
            Onto::New { at } => {
                self.on_new_track(sound, at);
                return;
            }
            Onto::Clip(clip) => self.clips.get(clip).is_some(),
        };
        if !is_there {
            return;
        }
        let at = match onto {
            Onto::New { at } | Onto::At { at, .. } => at,
            // One in the Launcher can be played in any bar. The first is as good as any.
            Onto::Slot { .. } | Onto::Clip(_) => Quarters::ZERO,
        };
        let number = match onto {
            Onto::Clip(clip) => self.clips[clip].count().next(),
            Onto::Slot { .. } | Onto::At { .. } | Onto::New { .. } => Ok(1),
        };
        let Ok(number) = number else {
            return;
        };
        let length = self.bars_for(sound, at);
        if let Onto::Clip(clip) = onto {
            let is_empty = self.clips[clip].notes.is_empty() && self.clips[clip].sounds.is_empty();
            if is_empty && !self.set_length(clip, length) {
                return;
            }
        }
        let cut = Cut {
            number,
            reading: Reading::new(self.add_sound(sound), 0),
            ..Cut::default()
        };
        if let Onto::Clip(clip) = onto {
            let clip = &mut self.clips[clip];
            clip.sounds = vec![cut];
            clip.keep_highest();
            return;
        }
        let Ok(clip) = u32::try_from(self.clips.len()) else {
            return;
        };
        self.clips.push(Clip {
            name: sound.name.clone(),
            length,
            sounds: vec![cut],
            numbers: number,
            ..Clip::default()
        });
        let is_put = match onto {
            Onto::Slot { track, row } => {
                self.set_slot(track, row, Slot::Clip(clip));
                Some(())
            }
            Onto::At { track, at } => {
                let placed = Placement {
                    id: Id::new(),
                    clip,
                    at,
                    length,
                    offset: Quarters::ZERO,
                    continues: false,
                    rolls: None,
                };
                self.put_clip(track, placed).ok()
            }
            Onto::Clip(_) | Onto::New { .. } => None,
        };
        if is_put.is_none() {
            self.clips.pop();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_bytes_do_not_give_an_import_anothers_lost_frames_or_clock() {
        let mut p = Project::default();
        let file = || {
            Sound::new(
                std::path::Path::new("Hit.wav"),
                "01".repeat(32),
                (48_000, 960, 2),
            )
        };
        let mut broken = file();
        broken.lost.push(crate::Gap::new(210, Some(24)));
        let mut sung = file();
        sung.recorded = Some((Id::new(), 52));
        let mut wrong = file();
        wrong.frames = 959;
        let imported = file();
        for sound in [&broken, &sung, &wrong, &imported] {
            assert_eq!(p.add_sound(sound), sound.id);
        }
        // Ordinary repeated drops still use the same sound.
        assert_eq!(p.add_sound(&file()), imported.id);
        assert_eq!(p.sounds.len(), 4);
        assert_eq!(p.sound(imported.id), Some(&imported));
    }
}
