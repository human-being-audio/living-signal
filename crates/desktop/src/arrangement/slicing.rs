//! The player edits a draft and then performs its pads. Only Slice
//! changes the song. The first hit uses the ordinary performance path.

mod pads;
mod panel;
mod waveform;

use super::{Window, actions::KEY};
use crate::{selection::Revision, theme::Theme, transport::button, window::Stage};
use project::{Edit, Id};
use rune::{El, Key, KeyEvent, Tx};
use studio::{SliceBy, SliceDraft, SliceMark};
use timing::Quarters;

pub(crate) use pads::{Playing, open_pads, opener};

const WIDTH: f32 = 468.0;
const WAVE: &str = "slice-wave";
const STEPS: [i64; 4] = [1, 8, 64, 256];

pub(crate) struct Preview {
    revision: Revision,
    draft: SliceDraft,
    index: usize,
    zoom: usize,
    method: Option<SliceBy>,
    omitted: usize,
    problem: Option<&'static str>,
    grabbed: Option<waveform::Grab>,
}

impl Preview {
    fn new(window: &Window) -> Result<Self, &'static str> {
        let draft = window.studio.slices(&window.arranged.selected)?;
        let mut p = Self {
            revision: window.revision(),
            draft,
            index: 0,
            zoom: 2,
            method: None,
            omitted: 0,
            problem: None,
            grabbed: None,
        };
        p.suggest(SliceBy::Transients);
        if p.draft.marks().is_empty() && p.problem.is_none() {
            p.suggest(SliceBy::Grid(Quarters::whole(1)));
        }
        Ok(p)
    }

    fn suggest(&mut self, by: SliceBy) {
        match self.draft.suggest(by) {
            Ok(count) => {
                self.method = Some(by);
                self.omitted = count;
                self.index = 0;
                self.problem = None;
            }
            Err(why) => self.problem = Some(why),
        }
    }

    fn mark(&self) -> Option<SliceMark> {
        self.draft.marks().get(self.index).copied()
    }

    fn select(&mut self, i: usize) {
        self.index = i.min(self.draft.marks().len().saturating_sub(1));
        self.problem = None;
    }

    fn step(&mut self, by: i32, fine: bool) {
        if fine {
            if let Some(m) = self.mark() {
                self.move_to(m.frame.saturating_add(i64::from(by)));
            }
        } else {
            self.select(self.index.saturating_add_signed(by as isize));
        }
    }

    fn move_to(&mut self, frame: i64) {
        self.problem = self.draft.move_to(self.index, frame).err();
    }

    fn remove(&mut self) {
        self.draft.remove(self.index);
        self.select(self.index);
    }

    fn add(&mut self, before: bool) {
        let [begin, end] = self.draft.edges();
        let marks = self.draft.marks();
        let split = (self.index + usize::from(!before)).min(marks.len());
        let (left, right) = marks.split_at(split);
        let left = left.last().copied().unwrap_or(begin);
        let right = right.first().copied().unwrap_or(end);
        self.insert(i64::midpoint(left.frame, right.frame));
    }

    fn insert(&mut self, frame: i64) {
        match self.draft.add(frame) {
            Ok(i) => self.select(i),
            Err(why) => self.problem = Some(why),
        }
    }

    fn zoom(&mut self, closer: bool) {
        self.zoom = if closer {
            self.zoom.saturating_sub(1)
        } else {
            (self.zoom + 1).min(STEPS.len() - 1)
        };
    }
}

impl Window {
    pub(crate) fn clear_previews(&mut self) {
        self.sound_edits = None;
        self.anchors = None;
        self.arranged.transients = None;
        self.arranged.crossfade = None;
        self.arranged.slicing = None;
        self.arranged.pads = None;
    }

    pub(crate) fn tidy_slices(&mut self) {
        if self
            .arranged
            .slicing
            .as_ref()
            .is_some_and(|p| p.revision != self.revision())
        {
            self.arranged.slicing = None;
        }
        if let Some(p) = &mut self.arranged.pads
            && !p.current(&self.studio)
        {
            self.arranged.pads = None;
        }
    }

    /// Open the editor at Start, or show the playable result in a still.
    pub fn show_slices(&mut self, play: bool) {
        self.show_clip_actions();
        self.arranged.actions = false;
        if let Ok(mut p) = Preview::new(self) {
            if play {
                if let Ok(edit) = p.draft.edit(&self.studio) {
                    self.edit_group(edit);
                    self.arranged.pads = Playing::new(self, None);
                }
            } else {
                p.select(2);
                self.arranged.slicing = Some(Box::new(p));
            }
        }
    }
}

pub(super) fn open(window: &mut Window, tx: &mut Tx) {
    match Preview::new(window) {
        Ok(p) => {
            window.arranged.slicing = Some(Box::new(p));
            tx.focus(WAVE, true);
        }
        Err(why) => window.studio.report(why.into()),
    }
}

fn close(window: &mut Window, tx: &mut Tx) {
    window.arranged.slicing = None;
    tx.focus(KEY, true);
}

fn apply(window: &mut Window, tx: &mut Tx) {
    let Some(p) = &mut window.arranged.slicing else {
        return;
    };
    match p.draft.edit(&window.studio) {
        Ok(edit) => {
            let Edit::Slice(plan) = &edit else { return };
            let id = plan.bank().id;
            window.arranged.slicing = None;
            window.edit_group(edit);
            if let Some(p) = Playing::new(window, Some(id)) {
                p.focus_first(window, tx);
                window.arranged.pads = Some(p);
            } else {
                tx.focus(KEY, true);
            }
        }
        Err(why) => p.problem = Some(why),
    }
}

fn change(window: &mut Window, tx: &mut Tx, how: impl FnOnce(&mut Preview)) {
    if let Some(p) = &mut window.arranged.slicing {
        how(p);
        tx.focus(WAVE, true);
    }
}

pub(crate) fn keys(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    if window.arranged.pads.is_some() {
        return pads::keys(window, key, tx);
    }
    if key.is_command('z') {
        close(window, tx);
    }
    matches!(key.key, Key::Command(_))
}

pub(crate) fn view(window: &Window, room: f32, theme: &Theme) -> Option<El> {
    if let Some(p) = &window.arranged.slicing {
        Some(panel::view(window, p, room, theme))
    } else {
        pads::view(window, room, theme)
    }
}
