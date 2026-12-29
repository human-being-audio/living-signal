//! Where the editor lives is independent of which notes it edits.
use project::{Id, Placement, Slot};
use rune::{El, KeyEvent, Tx, text};

use super::{Open, Window, entry, inspector, sources::Sources};
use crate::{
    glyph, grid,
    theme::Theme,
    transport::button,
    window::{Showing, Stage},
};

/// A clip can be linked to several cells. Only the cell we came from
/// can launch from the editor, even after rows have been reordered.
#[derive(Clone, Copy)]
pub(super) struct Launch {
    track: Id,
    scene: Id,
    trigger: bool,
}

/// Moves and their history steps keep the editor on the cell that
/// travelled. A remaining link must never inherit the launch button.
pub(crate) struct Cells {
    clip: Id,
    at: std::collections::HashSet<(Id, Id)>,
}

impl Cells {
    pub(crate) fn before(w: &Window, command: &studio::Command) -> Option<Self> {
        if !matches!(
            command,
            studio::Command::Edit(project::Edit::MoveSlot { .. })
                | studio::Command::Undo
                | studio::Command::Redo
        ) {
            return None;
        }
        let open = w.open.as_ref().or(w.behind.as_deref())?;
        open.launch?;
        let song = w.studio.project();
        Some(Self {
            clip: song.clips.get(open.clip)?.id,
            at: cells(song, open.clip).collect(),
        })
    }

    pub(crate) fn follow(self, w: &mut Window) {
        let Some(open) = w.open.as_mut().or(w.behind.as_deref_mut()) else {
            return;
        };
        let Some(from) = &mut open.launch else { return };
        let song = w.studio.project();
        if song.clips.get(open.clip).is_none_or(|c| c.id != self.clip) {
            return;
        }
        let after: std::collections::HashSet<_> = cells(song, open.clip).collect();
        if after.len() == self.at.len() && !after.contains(&(from.track, from.scene)) {
            let mut added = after.difference(&self.at);
            if let Some(&destination) = added.next()
                && added.next().is_none()
            {
                (from.track, from.scene) = destination;
            }
        }
    }
}

fn cells(song: &project::Project, clip: usize) -> impl Iterator<Item = (Id, Id)> {
    song.scenes.iter().flat_map(move |s| {
        song.tracks
            .iter()
            .zip(&s.slots)
            .filter_map(move |(track, slot)| match slot {
                Slot::Clip(i) if *i as usize == clip => Some((track.id, s.id)),
                _ => None,
            })
    })
}

impl Open {
    pub(super) fn slot(&self, w: &Window) -> Option<(usize, usize)> {
        let from = self.launch?;
        let song = w.studio.project();
        let track = song.tracks.iter().position(|t| t.id == from.track)?;
        let scene = song.scenes.iter().position(|s| s.id == from.scene)?;
        match w.studio.slot(track, scene) {
            Slot::Clip(c) if c as usize == self.clip => Some((track, scene)),
            _ => None,
        }
    }

    pub(crate) fn paint(&self, w: &Window, t: &Theme) -> crate::theme::Paint {
        self.track(w)
            .map_or_else(|| w.paint_of(self.clip, t), |i| w.paint(Some(i), t))
    }

    pub(super) fn track(&self, w: &Window) -> Option<usize> {
        let song = w.studio.project();
        self.slot(w)
            .map(|(track, _)| track)
            .or_else(|| self.sources.track(song, song.clips.get(self.clip)?.id))
    }
}

impl Window {
    pub(crate) fn roll_expanded(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.expanded)
    }

    pub(super) fn keep_slot(&mut self, track: usize, row: usize, trigger: bool) {
        let source = Launch {
            track: self.track_id(track),
            scene: self.scene_id(row),
            trigger,
        };
        if let Some(o) = &mut self.open {
            o.launch = Some(source);
            o.sources = Sources::default();
        }
    }

    pub(crate) fn open_placement(&mut self, placed: (usize, Placement)) {
        self.open_clip(placed.1.clip as usize);
        if let Some(o) = &mut self.open {
            o.launch = None;
            o.sources = Sources::from_selection(self.studio.project(), &[placed]);
        }
    }

    pub(crate) fn check_roll_source(&mut self) {
        if self
            .open
            .as_ref()
            .or(self.behind.as_deref())
            .is_some_and(|o| o.launch.is_some() && o.slot(self).is_none())
        {
            (self.open, self.behind) = (None, None);
        }
    }

    pub(crate) fn leave_expanded(&mut self) {
        self.open.take_if(|o| o.expanded);
        if let Some(o) = &mut self.behind {
            o.expanded = false;
        }
    }
}

/// Focus the actual return target, even if the grid was unmounted.
pub(super) fn close(w: &mut Window, tx: &mut Tx) {
    let Some(open) = w.open.take() else { return };
    match w.showing {
        Showing::Launcher => {
            if let Some((t, r)) = open.slot(w) {
                let key = grid::slot_key(w, t, r);
                let body = w.stage == Stage::Play
                    && !w.gestures.live
                    && open.launch.is_some_and(|l| !l.trigger);
                tx.focus(if body { format!("select-{key}") } else { key }, true);
            } else if let Some(t) = open.track(w) {
                tx.focus(format!("chain-{}", w.track_id(t)), true);
            }
        }
        Showing::Arrangement => {
            if let Some(clip) = w.studio.project().clips.get(open.clip)
                && let Some(id) = open.sources.placement(clip.id)
            {
                tx.focus(format!("placed-{id}"), true);
            } else if let Some(t) = open.track(w) {
                tx.focus(format!("io-{}", w.track_id(t)), true);
            }
        }
    }
}

pub(crate) fn shortcut(w: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    if !key.is_command('e') || !key.mods.alt || key.mods.shift {
        return false;
    }
    // Consume even with the roll closed. This chord must never split a clip.
    if !tx.key_repeat()
        && w.menu.is_none()
        && !w.naming.is_on()
        && !w.typing_units()
        && !w.is_searching()
    {
        toggle(w, tx);
    }
    true
}

fn toggle(w: &mut Window, tx: &mut Tx) {
    let Some(o) = &mut w.open else { return };
    if o.held.is_some() || o.timing.is_some() || !o.typed.is_empty() {
        return;
    }
    o.expanded = !o.expanded;
    prepare(w, tx);
    tx.focus("notes", true);
}

pub(super) fn switch(open: &Open, large: bool, theme: &Theme) -> El {
    let (label, caption) = if open.expanded {
        ("Dock piano roll", "Dock")
    } else {
        ("Expand piano roll", "Expand")
    };
    let key = if cfg!(target_os = "macos") {
        "⌘⌥E"
    } else {
        "Ctrl+Alt+E"
    };
    button("roll-size", label, theme)
        .press_on_return()
        .help(format!("{label} ({key})"))
        .h(if large { 32. } else { 24. })
        .gap(5.)
        .radius(theme.edge(5.))
        .child(glyph::roll_size(open.expanded, theme.text))
        .child(text(caption).font(theme.label()).color(theme.text))
        .on_press(toggle)
}

/// In a short window the same controls form a strip above the roll.
/// A dock with a side panel keeps the clip settings in its header.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tools {
    Column,
    Dock,
    Bar,
}

impl Tools {
    pub(super) fn of(open: &Open, c: &project::Clip, width: f32, height: f32) -> Self {
        if c.sounds.is_empty() {
            if open.expanded && inspector::fits(width, height) {
                return Self::Column;
            }
            if !open.expanded && height >= 330. && width >= 1000. {
                return Self::Dock;
            }
        }
        Self::Bar
    }

    fn viewport(self, o: &Open, c: &project::Clip, width: f32, height: f32) -> [f32; 2] {
        let strip = if o.expanded { super::first::STRIP } else { 0. };
        let tools = match self {
            Self::Column => 0.,
            Self::Dock => DOCK,
            Self::Bar if super::tools::two_rows(c, width) => 2. * super::TOP,
            Self::Bar => super::TOP,
        };
        let grid = if self == Self::Bar {
            width
        } else {
            width - inspector::WIDTH
        };
        [grid, (height - strip - tools - 1.).max(1.)]
    }
}

pub(super) const DOCK: f32 = 38.;

/// Size a newly opened page before the next frame. In particular,
/// replacing a clip need not change any layout bounds.
pub(crate) fn prepare(w: &mut Window, tx: &mut Tx) {
    let (width, room) = w.roll_room.get();
    let Some(o) = w.open.as_ref() else { return };
    let Some(c) = w.studio.project().clips.get(o.clip) else {
        return;
    };
    if width <= 0. || room <= 0. {
        return;
    }
    let height = super::height(w, room).min(room);
    let mode = Tools::of(o, c, width, height);
    entry::resize(w, mode.viewport(o, c, width, height), tx);
}
