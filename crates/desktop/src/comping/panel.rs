//! The source clock and the pass being compared stay put while listening.

use project::{Clip, Comp, TakeEdit, TakeLanes};
use rune::{Align, El, Side, Tx, el, row, text};
use studio::exact_point;
use timing::Quarters;

use super::{Editor, Window, apply, close, hear, history, input, microphones, pick, strips};
use crate::{
    sound_edits::duration,
    theme::{self, Theme},
    transport::{button, list},
};

pub(super) fn action(key: &str, label: &str, words: &str, theme: &Theme) -> El {
    button(key, label, theme)
        .press_on_return()
        .fill(theme.ground)
        .child(text(words).font(theme::label()).color(theme.text))
}

pub(super) fn words(label: &str, t: &Theme) -> El {
    text(label)
        .font(theme::label())
        .color(t.quiet)
        .shrink()
        .truncate()
        .help(label)
}

fn point(w: &Window, at: Quarters) -> String {
    exact_point(at, w.studio.meters())
}

pub(super) fn interval(w: &Window, from: Quarters, to: Quarters) -> String {
    format!("{} to {}", point(w, from), point(w, to))
}

fn line() -> El {
    row().w_full().items_center().gap(6.0)
}

fn heading(w: &Window, clip: &Clip, t: &Theme) -> El {
    line()
        .child(text("Take lanes").font(theme::title()).color(t.text))
        .child(words(&clip.name, t))
        .child(el().grow(1.0))
        .child(
            action("comp-undo", "Undo", "Undo", t)
                .disabled(w.studio.undo_step().is_none())
                .on_press(|w: &mut Window, tx: &mut Tx| history(w, false, tx)),
        )
        .child(
            action("comp-redo", "Redo", "Redo", t)
                .disabled(w.studio.redo_step().is_none())
                .on_press(|w: &mut Window, tx: &mut Tx| history(w, true, tx)),
        )
        .child(action("comp-close", "Close take lanes", "Close", t).on_press(close))
}

fn choice(w: &Window, editor: &Editor, member: &TakeLanes, t: &Theme) -> El {
    let lanes = &member.lanes;
    let s = editor.selected;
    let i = lanes.partition_point(|l| l.pass < s.pass);
    let name = format!("Pass {} of {}", i + 1, lanes.len());
    let at = interval(w, s.start, s.end);
    let pass = s.pass.saturating_add(1);
    let missing = lanes.get(i).is_none_or(|l| l.at > s.start || s.end > l.end);
    let heard = w.studio.auditioning_phrase();
    let play = |raw: bool| {
        let chosen = heard == Some(editor.audition(raw));
        let (key, title, desc, help) = if raw {
            (
                "hear-pass",
                "Hear pass",
                format!("pass {pass}"),
                "H plays the original recording",
            )
        } else {
            (
                "hear-comp",
                "Hear comp",
                "comp".into(),
                "J plays the current comp",
            )
        };
        let (label, words) = if chosen {
            (format!("Stop listening to {desc}"), "Stop")
        } else {
            (format!("Hear {desc}, {at}"), title)
        };
        action(key, &label, words, t)
            .help(help)
            .w(90.0)
            .fill(if chosen { t.on } else { t.ground })
            .disabled(raw && missing && !chosen)
            .on_press(move |w: &mut Window| hear(w, raw))
    };
    let label = format!("Pick pass {pass} from {at}");
    line()
        .child(
            action("pass-prev", "Previous pass", "↑", t)
                .disabled(i == 0)
                .on_press(|w: &mut Window, tx: &mut Tx| input::step(w, -1, tx)),
        )
        .child(words(&name, t).color(t.text))
        .child(
            action("pass-next", "Next pass", "↓", t)
                .disabled(i + 1 >= lanes.len())
                .on_press(|w: &mut Window, tx: &mut Tx| input::step(w, 1, tx)),
        )
        .child(el().grow(1.0))
        .child(play(true))
        .child(play(false))
        .child(
            action("comp-pick", &label, "Pick phrase", t)
                .help("P picks the selected interval from this pass")
                .fill(t.on)
                .disabled(missing)
                .on_press(pick),
        )
}

fn ends(w: &Window, editor: &Editor, t: &Theme) -> El {
    let grid = if w.edit_grid.is_free() {
        "Free"
    } else {
        "Grid"
    };
    let controls = |end: bool, name: &str, at: Quarters| {
        let value = point(w, at);
        let button = |by, what: &str, symbol| {
            let key = format!("comp-{}-{what}", name.to_lowercase());
            let label = format!("{name} {what}, now {value}");
            action(&key, &label, symbol, t)
                .on_press(move |w: &mut Window, tx: &mut Tx| input::edge(w, tx, end, by, false))
        };
        row()
            .items_center()
            .gap(5.0)
            .child(words(name, t))
            .child(button(-1, "earlier", "−"))
            .child(words(&value, t).color(t.text).w(91.0))
            .child(button(1, "later", "+"))
    };
    line()
        .child(controls(false, "Start", editor.selected.start))
        .child(el().grow(1.0))
        .child(controls(true, "End", editor.selected.end))
        .child(el().grow(1.0))
        .child(words(&format!("{grid} {}", w.edit_grid.note_label()), t))
}

fn fades(t: &Theme, join: Quarters, frames: u64, rate: u32) -> El {
    const LENGTHS: [u64; 14] = [
        0, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192,
    ];
    let shorter = LENGTHS.into_iter().rfind(|&v| v < frames);
    let longer = LENGTHS.into_iter().find(|&v| v > frames);
    let set = |key: &str, name: &str, symbol: &str, target: Option<u64>| {
        let label = target.map_or_else(|| name.to_owned(), |v| format!("{name} to {v} frames"));
        action(key, &label, symbol, t)
            .help(&label)
            .disabled(join == Quarters::ZERO || target.is_none())
            .on_press(move |w: &mut Window, tx: &mut Tx| {
                if let Some(frames) = target {
                    apply(w, tx, TakeEdit::Fade { join, frames });
                }
            })
    };
    let value = if frames == 0 {
        "Off".to_owned()
    } else {
        duration(frames, rate)
    };
    row()
        .gap(4.0)
        .items_center()
        .child(words("Fade", t))
        .child(set("comp-fade-less", "Shorten crossfade", "−", shorter))
        .child(
            words(&value, t)
                .color(t.text)
                .w(74.0)
                .help(format!("{frames} frames")),
        )
        .child(set("comp-fade-more", "Lengthen crossfade", "+", longer))
}

fn joins(w: &Window, clip: &Clip, group: &Comp, editor: &Editor, t: &Theme) -> Option<El> {
    let i = input::phrase_index(group, editor.selected.start);
    let p = group.picks.get(i)?;
    let at = p.at;
    let rate = editor.revision.rate;
    let frames = clip
        .sounds
        .get(i)
        .filter(|cut| cut.crossfade.is_some())
        .and_then(|cut| w.studio.project().cut(cut, rate))
        .and_then(|cut| cut.window)
        .and_then(|v| u64::try_from(v.fade_in).ok())
        .unwrap_or_default();
    let slip = |key, label, word, frames| {
        action(key, label, word, t)
            .help(label)
            .on_press(move |w: &mut Window, tx: &mut Tx| {
                apply(w, tx, TakeEdit::Slip { at, frames });
            })
    };
    let name = format!("Phrase {} of {}", i + 1, group.picks.len());
    Some(
        line()
            .child(
                action("phrase-prev", "Previous phrase", "‹", t)
                    .disabled(i == 0)
                    .on_press(|w: &mut Window, tx: &mut Tx| input::phrase(w, -1, tx)),
            )
            .child(words(&name, t).color(t.text))
            .child(
                action("phrase-next", "Next phrase", "›", t)
                    .disabled(i + 1 >= group.picks.len())
                    .on_press(|w: &mut Window, tx: &mut Tx| input::phrase(w, 1, tx)),
            )
            .child(el().grow(1.0))
            .child(words("Join", t))
            .child(
                action("join-left", "Move join earlier", "←", t)
                    .disabled(i == 0)
                    .on_press(|w: &mut Window, tx: &mut Tx| input::move_join(w, tx, -1, false)),
            )
            .child(
                action("join-right", "Move join later", "→", t)
                    .disabled(i == 0)
                    .on_press(|w: &mut Window, tx: &mut Tx| input::move_join(w, tx, 1, false)),
            )
            .child(el().grow(1.0))
            .child(fades(t, at, frames, rate))
            .child(el().grow(1.0))
            .child(words("Slip", t))
            .child(slip("slip-left", "Slip to one frame earlier", "−1", -1))
            .child(slip("slip-right", "Slip to one frame later", "+1", 1)),
    )
}

fn status(w: &Window, editor: &Editor, member: &TakeLanes, t: &Theme) -> El {
    let s = editor.selected;
    let pass = s.pass.saturating_add(1);
    let available = member
        .pass(s.pass)
        .filter(|l| l.at > s.start || s.end > l.end)
        .map(|l| format!("Pass {pass} covers {} only", interval(w, l.at, l.end)));
    let problem = if editor.hearing {
        w.studio.audition_problem()
    } else {
        None
    };
    let state = if editor.before.is_some() {
        "Release to pick. Escape cancels."
    } else if w.studio.auditioning_phrase().is_some() {
        "Listening dry, up to ten seconds. Escape stops."
    } else {
        "Drag on a pass or use ↑ ↓ and ← →. Shift moves the end. H hears a pass, J the comp, P picks."
    };
    let info = editor
        .message
        .as_deref()
        .or(problem)
        .or(available.as_deref())
        .unwrap_or(state);
    words(info, t)
        .key("comp-status")
        .role("status")
        .color(t.text)
}

pub(crate) fn view(w: &Window, room: f32, t: &Theme) -> Option<El> {
    let editor = w.comp.as_ref()?;
    let (group, member) = editor.channel(w)?;
    let (index, clip) = w
        .studio
        .project()
        .clips
        .iter()
        .enumerate()
        .find(|(_, c)| c.id == editor.source.clip)?;
    let paint = w.paint_of(index, t);
    let lanes = strips::view(w, editor, (group, member), room, paint, t);
    Some(
        list("take-lanes", "transport", (Side::Bottom, Align::End), t)
            .role("dialog")
            .label("Take lanes")
            .modal_tx(true, input::escape)
            .w(strips::INNER + 22.0)
            .gap(if room < 380.0 { 3.0 } else { 7.0 })
            .child(heading(w, clip, t))
            .children(microphones::view(editor, group, t))
            .child(lanes)
            .child(choice(w, editor, member, t))
            .child(ends(w, editor, t))
            .children(joins(w, clip, group, editor, t))
            .child(status(w, editor, member, t)),
    )
}
