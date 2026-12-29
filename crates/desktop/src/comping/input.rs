//! A swipe keeps its original row and remembers both ends until Up.

use project::{Comp, TakeEdit};
use rune::{Drag, Key, KeyEvent, Phase, Tx};
use studio::Command;
use timing::Quarters;

use super::{Selection, Window, apply, change, close, focus, hear, history, pick, stop};
use crate::notes::beats;

pub(super) fn choose(window: &mut Window, pass: u64, tx: &mut Tx) {
    if let Some(editor) = window.comp.as_ref()
        && editor.before.is_none()
    {
        change(
            window,
            Selection {
                pass,
                ..editor.selected
            },
        );
        focus(window, tx);
    }
}

pub(super) fn step(window: &mut Window, by: isize, tx: &mut Tx) {
    let Some(editor) = window.comp.as_ref() else {
        return;
    };
    let Some((_, member)) = editor.channel(window) else {
        return;
    };
    let lanes = &member.lanes;
    let at = lanes.partition_point(|l| l.pass < editor.selected.pass);
    let index = at
        .saturating_add_signed(by)
        .min(lanes.len().saturating_sub(1));
    if let Some(lane) = lanes.get(index) {
        choose(window, lane.pass, tx);
    }
}

pub(super) fn phrase_index(comp: &Comp, at: Quarters) -> usize {
    comp.picks.partition_point(|p| p.at <= at).saturating_sub(1)
}

pub(super) fn phrase(window: &mut Window, by: isize, tx: &mut Tx) {
    let Some(editor) = &window.comp else { return };
    let Some((comp, _)) = editor.channel(window) else {
        return;
    };
    let i = phrase_index(comp, editor.selected.start).saturating_add_signed(by);
    if let Some(p) = comp.picks.get(i) {
        select_phrase(window, p.at, tx);
    }
}

pub(super) fn select_phrase(window: &mut Window, at: Quarters, tx: &mut Tx) {
    let Some(editor) = &window.comp else { return };
    if editor.before.is_none()
        && let Some((comp, _)) = editor.channel(window)
        && let Some((p, end)) = comp.phrase(at)
    {
        change(
            window,
            Selection {
                pass: p.pass,
                start: p.at,
                end,
            },
        );
        focus(window, tx);
        super::describe(window, tx, "Selected");
    }
}

fn shifted(window: &Window, at: Quarters, steps: i64, fine: bool) -> Quarters {
    let step = if fine {
        window.edit_grid.minimum(window.note_step(), true)
    } else {
        window.note_step()
    };
    step.times(steps).and_then(|d| at.plus(d)).unwrap_or(at)
}

pub(super) fn edge(window: &mut Window, tx: &mut Tx, end: bool, steps: i64, fine: bool) {
    let Some(editor) = &window.comp else { return };
    let Some((comp, _)) = editor.channel(window) else {
        return;
    };
    let mut s = editor.selected;
    if end {
        s.end = shifted(window, s.end, steps, fine).min(comp.length);
    } else {
        s.start = shifted(window, s.start, steps, fine).max(Quarters::ZERO);
    }
    if s.start < s.end {
        change(window, s);
        super::describe(window, tx, "Selected");
    }
}

pub(super) fn move_join(window: &mut Window, tx: &mut Tx, steps: i64, fine: bool) {
    let Some(editor) = &window.comp else { return };
    if let Some((comp, _)) = editor.channel(window)
        && let Some((p, _)) = comp.phrase(editor.selected.start)
        && p.at > Quarters::ZERO
    {
        let to = shifted(window, p.at, steps, fine);
        apply(window, tx, TakeEdit::Move { join: p.at, to });
    }
}

pub(super) fn swipe(window: &mut Window, pass: u64, d: &Drag, tx: &mut Tx) {
    if d.phase == Phase::Down {
        stop(window);
        if let Some(editor) = window.comp.as_mut() {
            editor.before = Some(editor.selected);
            editor.selected.pass = pass;
            editor.message = None;
            tx.focus(format!("lane-{pass}"), false);
        }
    }
    let Some(editor) = window.comp.as_mut() else {
        return;
    };
    let Some(before) = editor.before else { return };
    if d.cancelled || editor.selected.pass != pass {
        editor.cancel_drag();
        return;
    }
    let Some((group, _)) = window.studio.project().take_lanes(editor.source.clip) else {
        return;
    };
    let length = group.length;
    let beat = d.w / beats(length);
    let at = |x: f32| {
        if x >= d.w {
            return length;
        }
        window
            .edit_grid
            .delta(x, beat, window.note_step(), d.press_mods.alt)
            .clamp(Quarters::ZERO, length)
    };
    let (a, b) = (at(d.start_x), at(d.x));
    let pulled = a != b && d.dx.abs() >= 3.0;
    let Some(editor) = window.comp.as_mut() else {
        return;
    };
    editor.selected = if pulled {
        Selection {
            pass,
            start: a.min(b),
            end: a.max(b),
        }
    } else {
        Selection { pass, ..before }
    };
    if d.phase == Phase::Up {
        editor.before = None;
        super::nearby(window);
        if pulled {
            pick(window, tx);
        }
    }
}

pub(super) fn escape(window: &mut Window, tx: &mut Tx) {
    if let Some(editor) = window.comp.as_mut()
        && editor.cancel_drag()
    {
        focus(window, tx);
    } else if window.studio.auditioning_phrase().is_some() {
        stop(window);
    } else {
        close(window, tx);
    }
}

pub(crate) fn keys(window: &mut Window, key: &KeyEvent, tx: &mut Tx) -> bool {
    if matches!(key.key, Key::Escape) {
        if !tx.key_repeat() {
            escape(window, tx);
        }
        return true;
    }
    if window.comp.as_ref().is_some_and(|e| e.before.is_some()) {
        return true;
    }
    match &key.key {
        _ if key.is_command('z') => history(window, key.mods.shift, tx),
        _ if key.is_command('4') => {
            if !tx.key_repeat() {
                window.edit_grid.toggle();
            }
        }
        _ if key.is_command('k') => {
            if !tx.key_repeat() {
                close(window, tx);
            }
        }
        Key::Up => step(window, -1, tx),
        Key::Down => step(window, 1, tx),
        Key::Home => step(window, isize::MIN, tx),
        Key::End => step(window, isize::MAX, tx),
        Key::Left => edge(window, tx, key.mods.shift, -1, key.mods.alt),
        Key::Right => edge(window, tx, key.mods.shift, 1, key.mods.alt),
        Key::Text(k) if !key.mods.cmd => match k.as_str() {
            "," => move_join(window, tx, -1, key.mods.alt),
            "." => move_join(window, tx, 1, key.mods.alt),
            "[" => phrase(window, -1, tx),
            "]" => phrase(window, 1, tx),
            " " | "p" | "h" | "j" if tx.key_repeat() => (),
            " " => window.act(Command::PlayOrStop),
            "p" => pick(window, tx),
            "h" => hear(window, true),
            "j" => hear(window, false),
            _ => return false,
        },
        _ => return matches!(key.key, Key::Command(_)),
    }
    true
}
