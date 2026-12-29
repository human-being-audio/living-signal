//! Clip and Devices share a place in the window. While inspecting the
//! chain, keep the same editor alive without sending it any input.

use super::{Open, Window};
use crate::{theme::Theme, transport::button};
use rune::{El, KeyEvent, Tx, text};

const RETURN: &str = "return-to-clip";

impl Window {
    pub(crate) fn change_view(&mut self, showing: crate::window::Showing, tx: &mut Tx) {
        self.show(showing);
        if self.open.is_some() && self.menu.is_none() && !self.naming.is_on() {
            tx.focus("notes", true);
        } else {
            super::first::focus(self, tx);
        }
    }

    /// The track under the pencil can differ from the one played by the keys.
    pub(crate) fn clip_track(&self) -> Option<usize> {
        self.open.as_ref()?.track(self)
    }

    pub(crate) fn keep_clip(&mut self) {
        if let Some(mut o) = self.open.take() {
            // A double-click also selected the placement. A new selection
            // in Devices must get Escape before we return to the clip.
            self.arranged.selected.clear();
            self.arranged.actions = false;
            o.held = None;
            o.actions = false;
            o.timing = None;
            o.typed.clear();
            o.sources.close();
            o.pages.remember();
            self.behind = Some(Box::new(o));
        }
    }

    pub(crate) fn close_chain(&mut self, tx: &mut Tx) {
        self.chain = None;
        self.layer = None;
        if self.resume_clip() {
            tx.focus("notes", true);
        }
    }

    /// The chain may also go away when its track is removed.
    pub(crate) fn resume_clip(&mut self) -> bool {
        let Some(o) = self.behind.take() else {
            return false;
        };
        self.arranged.selected.clear();
        self.arranged.actions = false;
        self.open = Some(*o);
        true
    }
}

fn show(w: &mut Window, tx: &mut Tx) {
    if let Some(track) = w.clip_track() {
        w.show_devices(track);
        tx.focus(RETURN, true);
    }
}

pub(crate) fn shortcut(w: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    if !key.mods.alt || key.mods.shift || !(key.is_command('4') || key.is_command('3')) {
        return false;
    }
    if tx.key_repeat()
        || w.menu.is_some()
        || w.naming.is_on()
        || w.typing_units()
        || w.is_searching()
        || crate::library::typing(w, tx)
    {
        return true;
    }
    if key.is_command('4') {
        if w.behind.is_some() {
            tx.focus(RETURN, true);
        } else if w
            .open
            .as_ref()
            .is_some_and(|o| o.held.is_none() && o.timing.is_none() && o.typed.is_empty())
        {
            show(w, tx);
        }
    } else if w.behind.is_some() {
        w.close_chain(tx);
    } else if w.open.is_some() {
        tx.focus("notes", true);
    }
    true
}

const MODS: &str = if cfg!(target_os = "macos") {
    "⌘⌥"
} else {
    "Ctrl+Alt+"
};

/// Keep the action legible when the track title has to be shortened.
pub(super) fn devices(w: &Window, o: &Open, compact: bool, t: &Theme) -> Option<El> {
    let track = o.track(w)?;
    let title = &w.labels.tracks[track];
    let name = format!("Devices for {title}");
    let id = w.track_id(track);
    let song = w.studio.opened();
    let panel = button("clip-devices", &name, t)
        .press_on_return()
        .help(format!("{name} ({MODS}4)"))
        .px(6.)
        .gap(5.)
        .children(
            (compact || w.roll_room.get().0 >= 710.)
                .then(|| crate::glyph::devices(o.paint(w, t).drawn)),
        )
        .child(text("Devices").color(t.text).font(t.label()))
        .on_press(move |w: &mut Window, tx: &mut Tx| {
            if w.studio.opened() == song && w.clip_track().is_some_and(|at| w.track_id(at) == id) {
                show(w, tx);
            }
        });
    Some(if compact {
        panel
    } else {
        panel.child(
            text(title)
                .font(t.label())
                .color(t.quiet)
                .max_w(96.)
                .truncate(),
        )
    })
}

pub(crate) fn back(w: &Window, t: &Theme) -> Option<El> {
    let o = w.behind.as_ref()?;
    let clip = w.studio.project().clips.get(o.clip)?;
    let track = o.track(w).and_then(|i| w.labels.tracks.get(i));
    let from = track.map_or_else(|| clip.name.clone(), |s| format!("{s}, {}", clip.name));
    let caption = if o.track(w) == w.chain {
        &clip.name
    } else {
        &from
    };
    let name = format!("Back to {from}");
    Some(
        button(RETURN, &name, t)
            .press_on_return()
            .px(6.)
            .gap(5.)
            .help(format!("{name} ({MODS}3)"))
            .child(crate::glyph::step(false, o.paint(w, t).drawn))
            .child(text("Clip").font(t.label()).color(t.text))
            .child(
                text(caption.as_str())
                    .font(t.label())
                    .color(t.quiet)
                    .max_w(96.)
                    .truncate(),
            )
            .on_press(Window::close_chain),
    )
}
