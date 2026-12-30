//! Changing a key retires a held pointer. Keyboard focus can follow a
//! surviving control through the same edit, including an Undo before Return.
use super::{Library, SEARCH, Window, place};
use project::{Device, Id};
use rune::Tx;

#[derive(Clone, Copy)]
pub(super) struct Pick {
    version: u64,
    at: Option<usize>,
}

impl Library {
    pub(super) fn pick(&self) -> Pick {
        Pick {
            version: self.version,
            at: self.at,
        }
    }
}

impl Pick {
    fn id(self, control: &str) -> String {
        format!("library-{}-{:?}-{control}", self.version, self.at)
    }

    pub(super) fn row(self, at: usize) -> String {
        Self {
            at: Some(at),
            ..self
        }
        .id("row")
    }

    pub(super) fn action(self, w: &Window, place: place::Place) -> String {
        let (track, at) = match place {
            place::Place::New => return self.id("new"),
            place::Place::Insert { track, layer, .. } => {
                return self.id(&format!(
                    "insert-{}-{}",
                    w.track_id(track),
                    layer.unwrap_or(Id::NOBODY)
                ));
            }
            place::Place::Replace { track, at } => (track, at),
        };
        // A different instrument can occupy this exact slot after Undo.
        let device = w
            .studio
            .project()
            .strip(track)
            .and_then(|s| s.devices.get(at));
        let target = device.map_or(Id::NOBODY, |d| d.id);
        self.id(&format!("replace-{target}"))
    }

    pub(super) fn drop_track(self) -> String {
        self.id("drop-track")
    }

    pub(super) fn append(self, w: &Window, track: usize) -> String {
        self.id(&format!(
            "append-{}-{}",
            w.track_id(track),
            w.layer.unwrap_or(Id::NOBODY)
        ))
    }

    pub(super) fn after(self, device: &Device) -> String {
        self.id(&format!("after-{}", device.id))
    }

    fn surviving(self, w: &Window, focus: &str, next: Pick) -> Option<String> {
        if self.drop_track() == focus {
            return Some(next.drop_track());
        }
        if let Some(track) = w.chain {
            if self.append(w, track) == focus {
                return Some(next.append(w, track));
            }
            if focus.starts_with(&self.id("after-")) {
                let chain = &w.studio.project().strip(track)?.devices;
                let device = chain
                    .iter()
                    .find(|d| d.layer == w.layer && self.after(d) == focus)?;
                return Some(next.after(device));
            }
        }
        let (primary, other) = place::actions(w, w.library.chosen()?);
        [primary, other]
            .into_iter()
            .flatten()
            .find(|&p| self.action(w, p) == focus)
            .map(|p| next.action(w, p))
    }
}

impl Window {
    pub(crate) fn keep_library_focus(&mut self, tx: &mut Tx) {
        super::report::keep_focus(self, tx);
        let Some(old) = self.library.restore.take() else {
            return;
        };
        let b = &self.library;
        let Some(focus) = tx.focused() else { return };
        if !b.open {
            return;
        }
        // Neither a vanished heading nor a placeholder should hand Return to
        // the next command in the tab order or to a newly arrived result.
        let lost_heading = focus.starts_with("maker-")
            && !b
                .rows
                .iter()
                .any(|row| row.group.is_some() && b.sections[row.section].maker.key() == focus);
        let now_actionable = old.at.is_none()
            && b.at.is_some()
            && (focus == old.drop_track() || focus.starts_with(&old.id("append-")));
        if lost_heading || now_actionable {
            self.library.pause_return = true;
            tx.focus(SEARCH, true);
            return;
        }
        if !focus.starts_with(&old.id("")) {
            return;
        }
        let id = b.at.filter(|&i| b.visible(i)).map(|at| b.pick().row(at));
        if old.at.is_some() && id.is_none() {
            tx.focus(SEARCH, true);
            return;
        }
        // A missing control falls back to its result. In particular,
        // replacing a device never transfers focus to a different one.
        let next = old.surviving(self, focus, b.pick()).or(id);
        if let Some(id) = next {
            tx.focus(id.clone(), tx.focus_visible());
            tx.scroll_into_view(&id);
        } else {
            tx.focus(SEARCH, true);
        }
    }
}
