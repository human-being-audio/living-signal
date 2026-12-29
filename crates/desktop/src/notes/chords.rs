//! One gesture can touch notes in several clips. The preview and the
//! edit both ask the project how far the whole chord can go.

use project::{Chord, Clip, Edit, Hit, Id, Note, Project};
use rune::{Key, KeyEvent, Tx};
use timing::Quarters;

use super::{Held, NoteLane, Open, Window, sources::Sources};

impl Open {
    /// The active source goes on top. A linked clip appears only once.
    pub(crate) fn layers<'a, 'p: 'a>(
        &'a self,
        song: &'p Project,
    ) -> impl Iterator<Item = &'p Clip> + 'a {
        let active = song.clips.get(self.clip);
        let behind = self.sources.ids().filter_map(move |id| {
            let index = self.sources.index(id)?;
            if index == self.clip {
                return None;
            }
            song.clips.get(index).filter(|clip| clip.id == id)
        });
        behind.chain(active)
    }

    pub(crate) fn select_all(&mut self, song: &Project) {
        let notes = self
            .layers(song)
            .flat_map(|clip| {
                clip.notes.iter().map(|note| Hit {
                    clip: clip.id,
                    note: note.clone(),
                })
            })
            .collect();
        self.select(notes);
    }

    fn drawn(&self, song: &Project) -> Option<Hit> {
        let Held::New {
            at,
            key,
            by,
            minimum,
        } = self.held?
        else {
            return None;
        };
        let clip = song.clips.get(self.clip)?;
        if at >= clip.length {
            return None;
        }
        let length = self.next.length.plus(by).ok()?.max(minimum);
        let end = at.plus(length).ok()?.min(clip.length);
        let note = Note {
            at,
            length: end.minus(at).ok()?,
            key,
            velocity: self.next.velocity,
            release: self.next.release,
            tuning: self.next.tuning,
            chance: self.next.chance,
            ..Note::default()
        };
        Some(Hit {
            clip: clip.id,
            note,
        })
    }

    pub(crate) fn changed(&self, song: &Project) -> Vec<Hit> {
        if let Some(preview) = &self.timing {
            return preview.hits().unwrap_or(&self.selected).to_vec();
        }
        if let Some(held) = self.held {
            if let Some(change) = held.chord(self.lane) {
                return song
                    .preview_chord(&self.selected, change)
                    .unwrap_or_else(|_| self.selected.clone());
            }
            if let Held::Marquee(area) = held {
                return area.extend(self, song);
            }
            return self.drawn(song).into_iter().collect();
        }
        self.selected.clone()
    }
}

impl Held {
    fn chord(self, lane: NoteLane) -> Option<Chord> {
        match self {
            Self::Move { by, keys } => Some(Chord::Move { by, keys }),
            Self::Stretch { by, minimum } => Some(Chord::Stretch { by, minimum }),
            Self::Pin { by, .. } => Some(lane.shifted(by)),
            Self::New { .. } | Self::Marquee(_) => None,
        }
    }
}

impl Window {
    /// Open the distinct source clips in the Arrangement selection.
    pub(crate) fn edit_together(&mut self, tx: &mut Tx) {
        self.open_selection();
        tx.focus("notes", true);
    }

    /// Open the selected placements in clip time.
    pub fn open_selection(&mut self) {
        let Some((_, first)) = self.arranged.selected.first() else {
            return;
        };
        let mut open = Open::new(first.clip as usize);
        open.set_step(self.note_step());
        open.sources = Sources::from_selection(self.studio.project(), &self.arranged.selected);
        self.behind = None;
        self.chain = None;
        self.layer = None;
        self.arranged.actions = false;
        self.open = Some(open);
        self.arranged.selected.clear();
    }

    pub(crate) fn activate_source(&mut self, id: Id) {
        let Some(open) = &mut self.open else { return };
        if let Some(index) = open.sources.index(id) {
            open.clip = index;
            open.held = None;
            open.typed.clear();
            open.unseen = true;
        }
    }

    pub(crate) fn change_chord(&mut self, change: Chord) {
        let Some(open) = &mut self.open else { return };
        open.held = None;
        open.typed.clear();
        if open.selected.is_empty() {
            return;
        }
        let plan = self.studio.project().chord(&open.selected, change);
        self.finish_change(plan);
    }

    pub(super) fn finish_change(&mut self, plan: Result<Edit, &'static str>) {
        let Some(open) = &mut self.open else { return };
        match plan {
            Ok(Edit::Chord(group)) => {
                if let [one] = group.after() {
                    (open.next.length, open.next.velocity) = (one.note.length, one.note.velocity);
                }
                if group.after() != open.selected {
                    self.edit_notes(Edit::Chord(group));
                }
            }
            Err(problem) => self.studio.report(problem.into()),
            Ok(_) => {}
        }
    }

    /// Finish what the pointer was doing.
    pub(crate) fn drop_notes(&mut self) {
        let Some(open) = &mut self.open else { return };
        let Some(held) = open.held else { return };
        if let Some(change) = held.chord(open.lane) {
            self.change_chord(change);
            return;
        }
        let drawn = open.drawn(self.studio.project());
        open.held = None;
        if let Some(hit) = drawn {
            let clip = open.clip;
            open.next.length = hit.note.length;
            self.edit_notes(Edit::Notes {
                clip,
                remove: vec![],
                add: vec![hit.note],
            });
        }
    }

    /// After an edit the list has the keys. A note that had them can be gone, and the
    /// arrows go on with the selection instead of going to the ruler.
    pub(crate) fn keep_roll_focus(&self, before: Option<Id>, tx: &mut Tx) {
        if self.open.is_some()
            && self.studio.undo_step() != before
            && tx.focused().is_some_and(|key| key.starts_with("pitch-"))
        {
            tx.focus("notes", true);
        }
    }

    pub(crate) fn press_on_notes(&mut self, key: &KeyEvent) -> bool {
        let Some(open) = &self.open else { return false };
        if key.is_command('a') {
            self.arranged.selected.clear();
            if let Some(open) = &mut self.open {
                open.select_all(self.studio.project());
            }
            return true;
        }
        if open.selected.is_empty() {
            let close = key.key == Key::Escape;
            if close {
                self.open = None;
            }
            return close;
        }
        let step = self.note_step();
        let octave = if key.mods.shift { 12 } else { 1 };
        let back = Quarters::ZERO.minus(step).unwrap_or_default();
        let change = match key.key {
            Key::Up | Key::Down if key.mods.cmd => {
                let step = if key.mods.shift { 1.0 } else { 5.0 };
                self.nudge_value(if key.key == Key::Up { step } else { -step });
                return true;
            }
            Key::Left if key.mods.shift => Chord::Stretch {
                by: back,
                minimum: step,
            },
            Key::Right if key.mods.shift => Chord::Stretch {
                by: step,
                minimum: step,
            },
            Key::Left => Chord::Move { by: back, keys: 0 },
            Key::Right => Chord::Move { by: step, keys: 0 },
            Key::Up => Chord::Move {
                by: Quarters::ZERO,
                keys: octave,
            },
            Key::Down => Chord::Move {
                by: Quarters::ZERO,
                keys: -octave,
            },
            Key::Delete | Key::Backspace => Chord::Delete,
            Key::Escape => {
                if let Some(open) = &mut self.open {
                    open.select(vec![]);
                }
                return true;
            }
            _ => return false,
        };
        self.change_chord(change);
        true
    }
}
