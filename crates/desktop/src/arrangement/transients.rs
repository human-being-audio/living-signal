//! Place a cut on the waveform at the frame the player would hear.
//! Navigating the selection does not move Start or seek playback.

mod panel;
pub(crate) use panel::view;

use super::{Window, actions::KEY};
use crate::selection::Revision;
use project::Phrase;
use rune::Tx;
use studio::{Command, Transient, Transients};
use timing::Quarters;

const MARK: &str = "selected-transient";
const STEPS: [i64; 3] = [1, 8, 64];

pub(crate) struct Preview {
    revision: Revision,
    points: Transients,
    index: usize,
    adjustment: i64,
    zoom: usize,
    grabbed: i64,
    at: Quarters,
    across: usize,
}

impl Preview {
    fn new(window: &Window) -> Result<Self, &'static str> {
        let points = window.studio.transients(&window.arranged.selected)?;
        if points.is_empty() {
            return Err("No transients in the selected clips");
        }
        let index = points.index_at(window.studio.start());
        let mut p = Self {
            revision: window.revision(),
            points,
            index,
            adjustment: 0,
            zoom: 1,
            grabbed: 0,
            at: Quarters::ZERO,
            across: 0,
        };
        p.position(&window.arranged.selected, 0)?;
        Ok(p)
    }

    pub(super) const fn at(&self) -> Quarters {
        self.at
    }

    fn hit(&self) -> Option<Transient<'_>> {
        self.points.get(self.index, self.adjustment)
    }

    fn position(
        &mut self,
        selection: &[super::Placed],
        adjustment: i64,
    ) -> Result<(), &'static str> {
        let hit = self
            .points
            .get(self.index, adjustment)
            .ok_or("This frame cannot be placed on the timeline")?;
        self.adjustment = hit.adjustment;
        self.at = hit.at;
        self.across = selection
            .iter()
            .filter(|(_, p)| p.at < hit.at && p.at.plus(p.length).is_ok_and(|end| hit.at < end))
            .count();
        Ok(())
    }

    fn change(window: &mut Window, change: impl FnOnce(&mut Self) -> i64) {
        let Some(p) = &mut window.arranged.transients else {
            return;
        };
        let adjustment = change(p);
        if let Err(why) = p.position(&window.arranged.selected, adjustment) {
            window.arranged.transients = None;
            window.studio.report(why.into());
        }
    }

    fn step(window: &mut Window, by: i32, fine: bool) {
        Self::change(window, |p| {
            if fine {
                return p.adjustment.saturating_add(i64::from(by));
            }
            p.index = p
                .index
                .saturating_add_signed(by as isize)
                .min(p.points.len() - 1);
            0
        });
    }
}

impl Window {
    /// Show the next transient across the tracks at the start mark.
    pub fn show_transients(&mut self) {
        self.show_clip_actions();
        self.arranged.actions = false;
        if let Ok(mut preview) = Preview::new(self) {
            preview.index = 1.min(preview.points.len() - 1);
            if preview.position(&self.arranged.selected, 0).is_ok() {
                self.arranged.transients = Some(preview);
            }
        }
    }

    pub(crate) fn tidy_transients(&mut self) {
        if self
            .arranged
            .transients
            .as_ref()
            .is_some_and(|p| p.revision != self.revision())
        {
            self.arranged.transients = None;
        }
    }
}

pub(super) fn open(window: &mut Window, tx: &mut Tx) {
    match Preview::new(window) {
        Ok(p) => {
            window.arranged.transients = Some(p);
            tx.focus(MARK, true);
        }
        Err(why) => window.studio.report(why.into()),
    }
}

pub(crate) fn close(window: &mut Window, tx: &mut Tx) {
    window.arranged.transients = None;
    tx.focus(KEY, true);
}

#[derive(Clone, Copy)]
enum Action {
    Trim,
    Split,
    Start,
}

impl Action {
    fn apply(self, window: &mut Window, tx: &mut Tx) {
        let Some(p) = &window.arranged.transients else {
            return;
        };
        if p.revision != window.revision() {
            close(window, tx);
            return;
        }
        let at = p.at;
        let change = match self {
            Self::Trim => Phrase::TrimTo { at },
            Self::Split => Phrase::Split { at },
            Self::Start => {
                close(window, tx);
                window.act(Command::StartAt(at));
                return;
            }
        };
        if p.across == 0 {
            return;
        }
        if let Some(edit) = window
            .studio
            .project()
            .phrase(&window.arranged.selected, change)
        {
            close(window, tx);
            window.edit_group(edit);
        } else {
            window
                .studio
                .report("The selected clips cannot all be cut at this frame".into());
        }
    }
}
