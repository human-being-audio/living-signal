//! Commands that operate on the whole selection. The ruler supplies
//! the split point even while playback goes on past it.

use project::{Edit, Phrase, Region};
use rune::{El, HasPopup, Key, KeyEvent, Side, Tx, text};
use studio::exact_point;
use timing::Quarters;

use super::{Placed, Theme, Window, button, edit, theme};
use crate::{
    actions::{self, Action as _},
    sound_edits::Target,
    transport,
    window::Stage,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Split,
    RollAgain,
    Reverse,
    SoundEdits,
    Anchors,
    Crossfade,
    RemoveCrossfades,
    Transients,
    Slice,
    Comp,
    Bounce,
    Loop,
    Follow,
    Trim(i64),
    Slip(i64),
    Copy,
    Cut,
    Paste,
    MakeScene,
    Independent,
    Crop,
    Together,
    Duplicate,
    Delete,
}

const CHOICES: [(Action, &str, &str); 26] = [
    (Action::Split, "Split at start", "E"),
    (Action::Loop, "Loop selection", "L"),
    (Action::Follow, "Automation follows clips", ""),
    (Action::Reverse, "Reverse sound", "R"),
    (Action::SoundEdits, "Edit sound", "Shift+R"),
    (Action::Crossfade, "Crossfade", "Shift+F"),
    (Action::RemoveCrossfades, "Remove crossfades", ""),
    (Action::Anchors, "Beat anchors", "B"),
    (Action::Transients, "Find transients", "T"),
    (Action::Slice, "Slice sound", "Shift+T"),
    (Action::Comp, "Take lanes", "K"),
    (Action::Trim(-1), "Trim start left", "Alt+Shift+←"),
    (Action::Trim(1), "Trim start right", "Alt+Shift+→"),
    (Action::Slip(-1), "Slip left", "Alt+←"),
    (Action::Slip(1), "Slip right", "Alt+→"),
    (Action::Together, "Edit notes together", "Return"),
    (Action::MakeScene, "New scene from clips", "Shift+C"),
    (Action::Independent, "Make independent", "Shift+D"),
    (Action::Crop, "Crop to selection", "Shift+J"),
    (Action::Bounce, "Bounce in place", "Shift+B"),
    (Action::RollAgain, "Roll again", ""),
    (Action::Duplicate, "Duplicate clips", "D"),
    (Action::Copy, "Copy clips", "C"),
    (Action::Cut, "Cut clips", "X"),
    (Action::Paste, "Paste at start", "V"),
    (Action::Delete, "Delete clips", "Delete"),
];

fn region(selected: &[Placed]) -> Option<Region> {
    let (at, end) = edit::around(selected);
    let length = end.minus(at).ok()?;
    (length >= Region::SHORTEST).then_some(Region {
        at,
        length,
        on: true,
    })
}

impl actions::Action for Action {
    fn checked(self, window: &Window) -> Option<bool> {
        (self == Self::Follow).then_some(window.arranged.follows_clips)
    }

    fn hide_when_disabled(self) -> bool {
        matches!(
            self,
            Self::RollAgain
                | Self::Crossfade
                | Self::RemoveCrossfades
                | Self::Slice
                | Self::Comp
                | Self::Reverse
                | Self::SoundEdits
                | Self::Anchors
                | Self::Transients
        )
    }

    fn available(self, window: &Window) -> bool {
        let selected = &window.arranged.selected;
        if self == Self::Paste {
            return matches!(window.clipboard, crate::selection::Clipboard::Clips(..));
        }
        if self == Self::Follow {
            return !selected.is_empty() || window.arranged.follows_clips;
        }
        if selected.is_empty() {
            return false;
        }
        match self {
            Self::RollAgain => selected
                .iter()
                .any(|(_, p)| window.studio.project().can_roll(p)),
            Self::Split => {
                let at = window.studio.start();
                selected
                    .iter()
                    .any(|(_, p)| p.at < at && p.at.plus(p.length).is_ok_and(|end| at < end))
            }
            Self::Crossfade => {
                matches!(selected.as_slice(), [(a,_),(b,_)] if a==b)
                    && selected.iter().all(|(_, p)| {
                        window
                            .studio
                            .project()
                            .clips
                            .get(p.clip as usize)
                            .is_some_and(|clip| !clip.sounds.is_empty())
                    })
            }
            Self::RemoveCrossfades => selected.iter().any(|(_, p)| {
                window
                    .studio
                    .project()
                    .clips
                    .get(p.clip as usize)
                    .is_some_and(|clip| clip.sounds.iter().any(|c| c.crossfade.is_some()))
            }),
            Self::Reverse | Self::SoundEdits | Self::Anchors | Self::Transients | Self::Slice => {
                selected.iter().any(|(_, p)| {
                    window
                        .studio
                        .project()
                        .clips
                        .get(p.clip as usize)
                        .is_some_and(|clip| !clip.sounds.is_empty())
                })
            }
            Self::Comp => crate::comping::available(window),
            Self::Loop => region(selected).is_some(),
            Self::Independent => selected
                .iter()
                .any(|(_, p)| window.parts.uses(p.clip) > 1 || window.parts.shares_map(p.clip)),
            Self::Crop => selected.iter().any(|(_, p)| {
                p.offset != Quarters::ZERO
                    || window.parts.uses(p.clip) > 1
                    || window
                        .studio
                        .project()
                        .clips
                        .get(p.clip as usize)
                        .is_some_and(|source| p.length != source.length)
            }),
            Self::Bounce => window.studio.bouncing().is_none(),
            Self::Together => selected.len() > 1,
            _ => true,
        }
    }

    fn perform(self, window: &mut Window, tx: &mut Tx) {
        if !self.available(window) {
            return;
        }
        let selected = &window.arranged.selected;
        let (first, _) = edit::around(selected);
        let step = |n| {
            let next = window.clip_snap().later(window.studio.meters(), first, n);
            next.minus(first).unwrap_or_default()
        };
        match self {
            Self::RollAgain => window.change_phrase(Phrase::RollAgain),
            Self::Split => window.change_phrase(Phrase::Split {
                at: window.studio.start(),
            }),
            Self::Trim(n) => window.change_phrase(Phrase::Trim {
                by: step(n),
                step: step(1),
            }),
            // Pulling the content to the left plays a later part at the same beat.
            Self::Slip(n) => {
                if let Ok(by) = Quarters::ZERO.minus(step(n)) {
                    window.change_phrase(Phrase::Slip { by });
                }
            }
            Self::Follow => window.set_automation_follows_clips(!window.arranged.follows_clips),
            Self::Loop => {
                if let Some(region) = region(selected) {
                    window.edit_group(Edit::Loop(region));
                }
            }
            Self::Transients => super::transients::open(window, tx),
            Self::Slice => super::slicing::open(window, tx),
            Self::Comp => crate::comping::arrangement(window, tx),
            Self::Anchors => crate::anchors::open(window, Target::Arrangement, tx),
            Self::SoundEdits => Target::Arrangement.show(window, tx),
            Self::Reverse => Target::Arrangement.reverse(window),
            Self::Crossfade => super::crossfade::open(window, tx),
            Self::RemoveCrossfades => {
                let plan = window.studio.project().remove_crossfades(selected);
                window.change_sources(plan, tx);
            }
            Self::Copy | Self::Cut => window.copy_clips(self == Self::Cut),
            Self::Paste => window.paste_clips(tx),
            Self::Independent | Self::Crop => {
                let project = window.studio.project();
                let edit = if self == Self::Crop {
                    project.crop(selected)
                } else {
                    project.make_independent(selected)
                };
                window.change_sources(edit, tx);
            }
            Self::MakeScene => window.make_scene(tx),
            Self::Bounce => window.act(studio::Command::Bounce(selected.clone())),
            Self::Together => window.edit_together(tx),
            Self::Duplicate => window.duplicate_clips(tx),
            Self::Delete => window.change_clips(selected.clone(), vec![]),
        }
    }
}

pub(super) fn press(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    if window.is_searching() || window.naming.is_on() {
        return false;
    }
    let action = match key.key {
        Key::Left | Key::Right if key.mods.alt => {
            let n = if key.key == Key::Left { -1 } else { 1 };
            if key.mods.shift {
                Action::Trim(n)
            } else {
                Action::Slip(n)
            }
        }
        Key::Backspace | Key::Delete => Action::Delete,
        _ if key.is_command('c') && key.mods.shift => Action::MakeScene,
        _ if key.is_command('c') => Action::Copy,
        _ if key.is_command('x') => Action::Cut,
        _ if key.is_command('v') => Action::Paste,
        _ if key.is_command('r') && key.mods.shift => Action::SoundEdits,
        _ if key.is_command('r') => Action::Reverse,
        _ if key.is_command('f') && key.mods.shift => Action::Crossfade,
        _ if key.is_command('b') && key.mods.shift => Action::Bounce,
        _ if key.is_command('b') => Action::Anchors,
        _ if key.is_command('t') && key.mods.shift => Action::Slice,
        _ if key.is_command('t') => Action::Transients,
        _ if key.is_command('e') => Action::Split,
        _ if key.is_command('l') => Action::Loop,
        _ if key.is_command('j') && key.mods.shift => Action::Crop,
        _ if key.is_command('d') && key.mods.shift => Action::Independent,
        _ if key.is_command('d') => Action::Duplicate,
        _ => return false,
    };
    if !tx.key_repeat() || matches!(action, Action::Slip(_) | Action::Trim(_)) {
        action.perform(window, tx);
    }
    true
}

impl Window {
    /// For this open song only. The choice is neither saved nor undone.
    pub fn set_automation_follows_clips(&mut self, on: bool) {
        self.arranged.follows_clips = on;
    }

    /// Show the actions for the clips under the start mark.
    pub fn show_clip_actions(&mut self) {
        self.show_arrangement();
        let at = self.studio.start();
        let tracks = self.studio.project().tracks.iter().enumerate();
        self.arranged.selected = tracks
            .filter_map(|(track, row)| {
                let p = row
                    .placements
                    .iter()
                    .find(|p| p.at <= at && p.at.plus(p.length).is_ok_and(|end| at < end))?;
                Some((track, *p))
            })
            .collect();
        self.arranged.actions = !self.arranged.selected.is_empty();
    }

    pub(super) fn change_phrase(&mut self, change: Phrase) {
        self.arranged.held = None;
        let selected = &self.arranged.selected;
        if let Some(edit) = self.studio.project().phrase(selected, change) {
            self.edit_group(edit);
        }
    }
}

pub(super) const KEY: &str = "clip-actions";

const MENU: actions::Menu<Action> = actions::Menu {
    key: KEY,
    name: "Clips",
    choices: &CHOICES,
    breaks: &[0, 3, 11, 13, 15, 21, 25],
    close,
    side: Side::Bottom,
};

pub(crate) fn opener(window: &Window, theme: &Theme) -> El {
    let active = window.stage != Stage::Map
        && (Action::Follow.available(window) || Action::Paste.available(window));
    let color = if active { theme.text } else { theme.quiet };
    let button = button(KEY, "Clip actions", theme);
    let active_lanes = window.arranged.follows_clips;
    let button = if active_lanes {
        button
            .fill(theme.on)
            .a11y_value("Automation follows clips")
            .help("Automation follows clips")
            .px(3.0)
            .gap(3.0)
    } else {
        button.px(5.0)
    };
    button
        .has_popup(HasPopup::Menu)
        .expanded(window.arranged.actions)
        .disabled(!active)
        .press_on_return()
        .child(text("Clips").font(theme::label()).color(color))
        .children(active_lanes.then(|| crate::shape::automation(color)))
        .on_press(|window: &mut Window, tx: &mut Tx| {
            window.arranged.actions = true;
            MENU.first(window, tx);
        })
}

fn close(window: &mut Window, tx: &mut Tx) {
    window.arranged.actions = false;
    tx.focus(KEY, true);
}

pub(crate) fn menu(window: &Window, height: f32, theme: &Theme) -> Option<El> {
    if !window.arranged.actions {
        return None;
    }
    let room = (height - transport::HEIGHT - super::RULER - 6.0).max(84.0);
    let mark = exact_point(window.studio.start(), window.studio.meters());
    let count = window.arranged.selected.len();
    let what = if count == 1 { "clip" } else { "clips" };
    let title = format!("{count} {what}  ·  Start {mark}");
    Some(MENU.view(window, room, &title, theme))
}

pub(super) fn context(w: &mut Window, placed: Placed, at: rune::PointerPress, tx: &mut Tx) {
    if w.stage == Stage::Map {
        return;
    }
    if !w.arranged.selected.contains(&placed) {
        super::select::choose(w, placed, false);
    }
    let mut p = crate::context::Popup::new(
        format!("Clips · {} selected", w.arranged.selected.len()),
        format!("placed-{}", placed.1.id),
    );
    MENU.contextual(w, &mut p);
    p.open(w, at, tx);
}
