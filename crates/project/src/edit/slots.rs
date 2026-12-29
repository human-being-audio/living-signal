//! Empty cells and actions the player cannot launch yet are different.
//! The latter must survive filling a row, moving clips and saving.
use super::{Edit, Onto};
use crate::{Id, Project, Slot};

impl Project {
    fn slot_ids(&self, track: usize, row: usize) -> Option<(Id, Id)> {
        Some((self.scenes.get(row)?.id, self.tracks.get(track)?.id))
    }

    /// The reader kept an action here that this version cannot play.
    #[must_use]
    pub fn kept_slot(&self, track: usize, row: usize) -> bool {
        self.slot_ids(track, row)
            .is_some_and(|(scene, on)| self.beside.slot(scene, on).is_some())
    }

    /// A short row can grow into this track. Never fill an unknown action.
    #[must_use]
    pub fn vacant_slot(&self, track: usize, row: usize) -> bool {
        track < self.tracks.len()
            && self
                .scenes
                .get(row)
                .is_some_and(|s| s.slots.get(track).is_none_or(|slot| *slot == Slot::Empty))
            && !self.kept_slot(track, row)
    }

    pub(super) fn protect_slot(&self, edit: &Edit) -> Result<(), &'static str> {
        if let Edit::NewClip { track, row }
        | Edit::MoveSlot {
            to: (track, row), ..
        }
        | Edit::Slot {
            track,
            row,
            slot: Slot::Clip(_) | Slot::Empty,
        }
        | Edit::AddSound {
            onto: Onto::Slot { track, row },
            ..
        } = edit
            && self.kept_slot(*track, *row)
        {
            return Err("This slot keeps an unavailable action. Choose another slot.");
        }
        Ok(())
    }

    /// A slot that can be changed. Rows are written without their empty ends.
    fn slot_mut(&mut self, track: usize, row: usize) -> Option<&mut Slot> {
        if track >= self.tracks.len() {
            return None;
        }
        let slots = &mut self.scenes.get_mut(row)?.slots;
        if slots.len() <= track {
            slots.resize(track + 1, Slot::Empty);
        }
        slots.get_mut(track)
    }
}

impl Project {
    pub(super) fn set_slot(&mut self, track: usize, row: usize, slot: Slot) {
        if let Some(ids) = self.slot_ids(track, row)
            && let Some(old) = self.slot_mut(track, row)
            && *old != slot
        {
            *old = slot;
            self.beside.forget_slot(ids);
        }
    }

    pub(super) fn move_slot(
        &mut self,
        (track, row): (usize, usize),
        (onto, scene): (usize, usize),
    ) -> Result<(), &'static str> {
        let Some(clip @ Slot::Clip(_)) = self
            .scenes
            .get(row)
            .and_then(|s| s.slots.get(track))
            .copied()
        else {
            return Err("The clip is gone.");
        };
        let from = self.slot_ids(track, row).ok_or("The track is gone.")?;
        let to = self
            .slot_ids(onto, scene)
            .ok_or("The destination is gone.")?;
        let dest = self
            .slot_mut(onto, scene)
            .ok_or("The destination is gone.")?;
        if *dest != Slot::Empty {
            return Err("Choose an empty slot.");
        }
        *dest = clip;
        self.beside.move_slot(from, to);
        self.scenes[row].slots[track] = Slot::Empty;
        Ok(())
    }
}

#[test]
fn moving_to_a_short_row_keeps_the_clip_and_never_overwrites_a_slot() {
    let mut song = Project::default();
    for edit in [
        Edit::AddTrack,
        Edit::AddTrack,
        Edit::AddScene,
        Edit::AddScene,
        Edit::NewClip { track: 0, row: 0 },
    ] {
        song.try_apply(&edit).unwrap();
    }
    let initial = song.clone();
    for to in [(0, 0), (2, 1), (0, 2)] {
        assert!(
            song.try_apply(&Edit::MoveSlot { from: (0, 0), to })
                .is_err()
        );
        assert_eq!(song, initial);
    }
    let move_clip = Edit::MoveSlot {
        from: (0, 0),
        to: (1, 1),
    };
    song.try_apply(&move_clip).unwrap();
    assert_eq!(song.scenes[1].slots, [Slot::Empty, Slot::Clip(0)]);
    assert_eq!(song.scenes[0].slots[0], Slot::Empty);
    assert_eq!(song.clips, initial.clips);
    let after = song.clone();
    assert!(song.try_apply(&move_clip).is_err());
    assert_eq!(song, after);
    for slot in [Slot::Stop, Slot::BackToArrangement, Slot::Clip(0)] {
        song.scenes[0].slots[0] = slot;
        let before = song.clone();
        assert!(
            song.try_apply(&Edit::MoveSlot {
                from: (1, 1),
                to: (0, 0)
            })
            .is_err()
        );
        assert_eq!(song, before);
    }
}
