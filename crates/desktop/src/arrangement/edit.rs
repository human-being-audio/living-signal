//! Move, resize or duplicate a selection in a single project edit.

use project::{Phrase, Placement};
use rune::{Drag, Key, KeyEvent, Phase, Tx};
use timing::Quarters;

use super::{Held, Placed, Window, actions, handle_width, select};

/// Clips moved together, this much later and so many tracks further down. They stop
/// at the first beat and at the outer tracks without changing how they lie to each
/// other.
pub(super) fn moved(placed: &[Placed], tracks: usize, later: Quarters, by: i64) -> Vec<Placed> {
    let first = placed.iter().map(|(_, placed)| placed.at).min();
    let Ok(back) = Quarters::ZERO.minus(first.unwrap_or_default()) else {
        return placed.to_vec();
    };
    let ahead = later.max(back);
    let number = |track: usize| i64::try_from(track).unwrap_or(i64::MAX);
    let on = placed.iter().map(|&(track, _)| number(track));
    let (top, bottom) = (on.clone().min().unwrap_or(0), on.max().unwrap_or(0));
    let by = by.clamp(-top, (number(tracks) - 1 - bottom).max(-top));
    let move_one = |&(track, placed): &Placed| {
        let at = placed.at.plus(ahead).ok()?;
        at.plus(placed.length).ok()?;
        let track = usize::try_from(number(track).checked_add(by)?).ok()?;
        Some((track, Placement { at, ..placed }))
    };
    placed
        .iter()
        .map(move_one)
        .collect::<Option<_>>()
        .unwrap_or_else(|| placed.to_vec())
}

pub(super) fn stretched(placed: &[Placed], by: Quarters, step: Quarters) -> Vec<Placed> {
    // Stop the group when its shortest member would lose its last step.
    let shortest = placed
        .iter()
        .map(|(_, p)| p.length)
        .min()
        .unwrap_or_default();
    let Ok(back) = step.min(shortest).minus(shortest) else {
        return placed.to_vec();
    };
    let by = by.max(back);
    let stretch_one = |&(track, placed): &Placed| {
        let length = placed.length.plus(by).ok()?;
        placed.at.plus(length).ok()?;
        Some((track, Placement { length, ..placed }))
    };
    placed
        .iter()
        .map(stretch_one)
        .collect::<Option<_>>()
        .unwrap_or_else(|| placed.to_vec())
}

/// Where the first of some clips begins, and the last one ends.
pub(super) fn around(placed: &[Placed]) -> (Quarters, Quarters) {
    let first = placed.iter().map(|(_, placed)| placed.at).min();
    let ends = placed
        .iter()
        .filter_map(|(_, placed)| placed.at.plus(placed.length).ok());
    let first = first.unwrap_or_default();
    (first, ends.max().unwrap_or(first))
}

impl Window {
    pub(super) fn change_clips(&mut self, remove: Vec<Placed>, add: Vec<Placed>) {
        self.arranged.held = None;
        self.edit_placements(remove, add);
    }

    /// Keys for the clips that are selected. `false` if it isn't one.
    pub(crate) fn press_on_clips(&mut self, key: &KeyEvent, tx: &mut Tx) -> bool {
        if key.is_command('a') {
            let tracks = self.studio.project().tracks.iter().enumerate();
            let all = tracks.flat_map(|(index, track)| {
                let placements = track.placements.iter();
                placements.map(move |&placed| (index, placed))
            });
            self.arranged.selected = all.collect();
            return true;
        }
        if self.arranged.selected.is_empty() {
            return key.is_command('v')
                && self
                    .open
                    .as_ref()
                    .is_none_or(|open| open.selected.is_empty())
                && actions::press(self, key, tx);
        }
        let selected = self.arranged.selected.clone();
        if actions::press(self, key, tx) {
            return true;
        }
        let (snap, tracks) = (self.clip_snap(), self.size().0);
        let (meters, still) = (self.studio.meters(), Quarters::ZERO);
        // A step goes by the bars where the first of them is.
        let (first, end) = around(&selected);
        let step = |from, steps| snap.later(meters, from, steps).minus(from);
        let step = |from, steps| step(from, steps).unwrap_or_default();
        let shift = |later, by| moved(&selected, tracks, later, by);
        let after = match key.key {
            Key::Left if key.mods.shift => stretched(&selected, step(end, -1), step(first, 1)),
            Key::Right if key.mods.shift => stretched(&selected, step(end, 1), step(first, 1)),
            Key::Left => shift(step(first, -1), 0),
            Key::Right => shift(step(first, 1), 0),
            Key::Up => shift(still, -1),
            Key::Down => shift(still, 1),
            Key::Enter if selected.len() > 1 => {
                self.edit_together(tx);
                return true;
            }
            Key::Enter => {
                self.open_placement(selected[0]);
                tx.focus("notes", true);
                return true;
            }
            Key::Escape => {
                self.arranged.selected.clear();
                return true;
            }
            _ => return false,
        };
        self.change_clips(selected, after);
        true
    }
}

/// Press a clip to select it, pull it to move it, or pull its end. Pressing
/// twice opens its notes.
pub(super) fn take(window: &mut Window, placed: Placed, drag: &mut Drag, tx: &mut Tx) {
    match drag.phase {
        Phase::Down => {
            if drag.clicks == 2 {
                window.open_placement(placed);
                tx.focus("notes", true);
            }
            let (at, snap) = (placed.1.at, window.pointer_snap(drag.press_mods.alt));
            let step = snap.later(window.studio.meters(), at, 1).minus(at);
            let more = drag.press_mods.shift;
            if more || !window.arranged.selected.contains(&placed) {
                select::choose(window, placed, more);
            }
            let arranged = &mut window.arranged;
            let by = Quarters::ZERO;
            let step = step.unwrap_or_default();
            arranged.held = Some(if drag.x >= drag.w - handle_width(drag.w) {
                Held::Stretch { by, step }
            } else if drag.x < handle_width(drag.w) {
                Held::Phrase(Phrase::Trim { by, step })
            } else if drag.press_mods.cmd {
                Held::Phrase(Phrase::Slip { by })
            } else {
                Held::Move { by, tracks: 0 }
            });
        }
        Phase::Move => {
            let (snap, points) = (
                window.pointer_snap(drag.press_mods.alt),
                drag.dx / window.arranged.beat(),
            );
            let meters = window.studio.meters();
            let by = |from| snap.pulled(meters, from, points).minus(from);
            let by = |from| by(from).unwrap_or_default();
            let down = select::down(window, placed.0, drag.start_y + 1.0 + drag.dy);
            let (at, end) = around(&[placed]);
            match &mut window.arranged.held {
                Some(Held::Move { by: later, tracks }) => (*later, *tracks) = (by(at), down),
                Some(Held::Stretch { by: longer, .. }) => *longer = by(end),
                Some(Held::Phrase(Phrase::Trim { by: later, .. })) => *later = by(at),
                Some(Held::Phrase(Phrase::Slip { by: into })) => {
                    *into = Quarters::ZERO.minus(by(at)).unwrap_or_default();
                }
                Some(Held::Phrase(
                    Phrase::Split { .. } | Phrase::TrimTo { .. } | Phrase::RollAgain,
                ))
                | None => {}
            }
        }
        Phase::Up if drag.cancelled() => window.arranged.held = None,
        Phase::Up if window.arranged.held.is_some() => {
            if let Some(Held::Phrase(change)) = window.arranged.held {
                window.change_phrase(change);
                return;
            }
            let after = window.arranged.changed(window.studio.project());
            let before = window.arranged.selected.clone();
            window.change_clips(before, after);
        }
        Phase::Up => {}
    }
}

#[cfg(test)]
mod tests {
    use super::{Placement, Quarters, moved, stretched};

    #[test]
    fn one_unrepresentable_time_keeps_the_whole_selection_where_it_was() {
        let small = Quarters::from_ratio(1, 1_i128 << 80).unwrap();
        let ordinary = Placement {
            length: Quarters::whole(1),
            ..Placement::default()
        };
        let late = Placement {
            at: small,
            ..ordinary
        };
        let long = Placement {
            length: Quarters::from_ratio((1_i128 << 80) + 1, 1_i128 << 80).unwrap(),
            ..ordinary
        };
        let step = Quarters::new(1, 4).unwrap();
        let pair = [(0, ordinary), (1, late)];
        assert_eq!(moved(&pair, 3, small, 1), pair);
        assert_eq!(stretched(&pair, small, step), pair);
        let pair = [(0, ordinary), (1, long)];
        assert_eq!(stretched(&pair, small, step), pair);
        assert_eq!(moved(&pair, 3, small, 1), pair);
    }
}
