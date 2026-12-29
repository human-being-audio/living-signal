//! Give both ends together. A crossed pair reverses the effect.
//! Pushes can be negative and are never limited to the knob's range.
use project::{Id, MacroEdit, Parameter, Push, macros::MAX_PUSH};
use rune::{El, Key, KeyEvent, TextEdit, Tx, el, row, text, text_input};

use super::{Choice, Panel, Theme, View, Window, button, change, open, owner, word};
use crate::theme;

const LOW: &str = "macro-entry";
const HIGH: &str = "macro-end";

fn field(
    w: &Window,
    second: bool,
    label: &str,
    t: &Theme,
    apply: impl Fn(&mut Window, &mut Tx) + 'static,
) -> El {
    let edit = if second { &w.push_end } else { &w.search };
    text_input(edit, theme::label())
        .key(if second { HIGH } else { LOW })
        .label(label)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .h(28.0)
        .px(8.0)
        .py(5.0)
        .fill(t.ground)
        .color(t.text)
        .border(1.0, t.line)
        .on_edit(move |w: &mut Window| {
            if second {
                &mut w.push_end
            } else {
                &mut w.search
            }
        })
        .on_submit(apply)
        .on_input_key(|w: &mut Window, key: &KeyEvent, tx| {
            if key.key == Key::Escape {
                super::super::back(w, tx);
                return true;
            }
            false
        })
}

fn message(why: &str, t: &Theme) -> El {
    text(why)
        .role("status")
        .label(why)
        .font(theme::label())
        .color(t.text)
}

fn done(t: &Theme, disabled: bool, apply: impl Fn(&mut Window, &mut Tx) + 'static) -> El {
    button("apply-macro", "Apply", t)
        .press_on_return()
        .disabled(disabled)
        .child(word("Apply", t))
        .on_press(apply)
}

fn selected(value: &str) -> TextEdit {
    let mut edit = TextEdit::new(value);
    edit.anchor = 0;
    edit
}

pub(super) fn name(w: &mut Window, rack: Id, source: Option<Id>, tx: &mut Tx) {
    open(w, View::Name(rack, source), tx);
    let old = source
        .and_then(|id| owner(w, id))
        .map_or("", |(_, _, m)| m.name.as_str());
    w.search = selected(old);
    tx.focus(LOW, true);
}

fn valid_name(s: &str) -> bool {
    !s.trim().is_empty() && !s.trim().chars().any(char::is_control)
}

fn save_name(w: &mut Window, rack: Id, source: Option<Id>, tx: &mut Tx) {
    let name = w.search.text.trim().to_owned();
    if !valid_name(&name) {
        return;
    }
    if let Some(id) = source {
        let Some((_, _, m)) = owner(w, id) else {
            return;
        };
        if m.name == name || change(w, MacroEdit::Name { source: id, name }) {
            open(w, View::Source(id), tx);
            tx.focus("rename-macro", tx.focus_visible());
        }
    } else if change(w, MacroEdit::Add { rack, name })
        && let Some(knob) = w
            .studio
            .project()
            .device(rack)
            .and_then(|d| d.macros().last())
    {
        open(w, View::Source(knob.id), tx);
        tx.focus("add-mapping", tx.focus_visible());
    }
}

pub(super) fn rename(w: &Window, rack: Id, id: Option<Id>, t: &Theme) -> Option<Panel> {
    let old = w.studio.project().device(rack)?.macros();
    let title = if let Some(id) = id {
        format!("Rename {}", old.iter().find(|m| m.id == id)?.name)
    } else {
        "Add macro".to_owned()
    };
    let apply = move |w: &mut Window, tx: &mut Tx| save_name(w, rack, id, tx);
    let input = field(w, false, "Macro name", t, apply);
    let invalid = !valid_name(&w.search.text);
    let mut rows = vec![
        row()
            .key("name-macro")
            .w_full()
            .gap(6.0)
            .items_center()
            .child(input)
            .child(done(t, invalid, apply)),
    ];
    if invalid {
        rows.push(message("Give the macro a name on one line.", t));
    }
    Some((title, rows))
}

fn unit(knob: Parameter) -> &'static str {
    match knob.unit {
        "ratio" => "%",
        "position" => "positions",
        "" => "steps",
        unit => unit,
    }
}

fn display(knob: Parameter, v: f64) -> f64 {
    if knob.unit == "ratio" { v * 100.0 } else { v }
}

fn number(knob: Parameter, v: f64) -> String {
    display(knob, v).to_string()
}

pub(super) fn summary(knob: Parameter, push: &Push) -> String {
    let signed = |v: f64| {
        let value = studio::plain(display(knob, v));
        if v > 0.0 { format!("+{value}") } else { value }
    };
    format!(
        "{} to {} {}",
        signed(push.low),
        signed(push.high),
        unit(knob)
    )
}

pub(super) fn edit(w: &mut Window, choice: Choice, tx: &mut Tx) {
    let Some(target) = choice.find(w) else { return };
    let existing = choice.existing(w);
    let at_zero = existing.map_or_else(|| "0".into(), |p| number(target.knob, p.low));
    let at_full = existing.map_or_else(String::new, |p| number(target.knob, p.high));
    open(w, View::Push(choice), tx);
    w.search = selected(&at_zero);
    w.push_end = selected(&at_full);
    tx.focus(if choice.route.is_none() { HIGH } else { LOW }, true);
}

fn parse(knob: Parameter, s: &str, old: Option<f64>) -> Option<f64> {
    let raw = s.trim().replace('−', "-").to_ascii_lowercase();
    if let Some(before) = old
        && raw == number(knob, before)
    {
        return Some(before);
    }
    let u = unit(knob).to_ascii_lowercase();
    let (digits, by) = match knob.unit {
        "Hz" if raw.ends_with("khz") => (raw.strip_suffix("khz")?, 1000.0),
        "×" if raw.ends_with('x') => (raw.strip_suffix('x')?, 1.0),
        _ => (raw.strip_suffix(&u).unwrap_or(&raw), 1.0),
    };
    let value = digits.trim().parse::<f64>().ok()? * by;
    let value = if knob.unit == "ratio" {
        value / 100.0
    } else {
        value
    };
    (value.abs() <= MAX_PUSH).then_some(value)
}

fn amounts(w: &Window, choice: Choice, knob: Parameter) -> Option<[f64; 2]> {
    let old = choice.existing(w);
    let low = parse(knob, &w.search.text, old.map(|p| p.low))?;
    let high = parse(knob, &w.push_end.text, old.map(|p| p.high))?;
    Some([low, high])
}

fn save(w: &mut Window, choice: Choice, tx: &mut Tx) {
    let Some(target) = choice.find(w) else { return };
    let Some([low, high]) = amounts(w, choice, target.knob) else {
        return;
    };
    let push = if let Some(route) = choice.route {
        let Some(old) = choice.existing(w) else {
            return;
        };
        if old.low.to_bits() == low.to_bits() && old.high.to_bits() == high.to_bits() {
            super::back(w, View::Push(choice), tx);
            return;
        }
        Push {
            id: route,
            low,
            high,
            ..old.clone()
        }
    } else {
        Push::new(choice.part, choice.what, low, high)
    };
    let key = format!("mapping-{}", push.id);
    if change(
        w,
        MacroEdit::Route {
            source: choice.source,
            push,
        },
    ) {
        open(w, View::Source(choice.source), tx);
        tx.focus(key, tx.focus_visible());
    }
}

pub(super) fn ends(w: &Window, choice: Choice, t: &Theme) -> Option<Panel> {
    let target = choice.find(w)?;
    let unit = unit(target.knob);
    let name = &owner(w, choice.source)?.2.name;
    let title = format!("{name} to {}", target.name);
    let apply = move |w: &mut Window, tx: &mut Tx| save(w, choice, tx);
    let input = |high: bool| {
        let at = if high { "At 100%" } else { "At 0%" };
        let label = format!("Push on {}, {at}, {unit}", target.name);
        let edit = if high {
            field(w, true, &label, t, apply)
        } else {
            field(w, false, &label, t, |_: &mut Window, tx: &mut Tx| {
                tx.focus(HIGH, true);
            })
        };
        row()
            .key(if high { "push-full" } else { "push-zero" })
            .w_full()
            .items_center()
            .gap(8.0)
            .child(word(at, t).w(86.0))
            .child(edit)
            .child(word(unit, t).w(70.0))
    };
    let bad = amounts(w, choice, target.knob).is_none();
    let mut rows = vec![
        text(&target.path)
            .key("push-target")
            .label(&target.path)
            .font(theme::label())
            .color(t.text)
            .truncate(),
        input(false),
        input(true),
    ];
    let mut last = row().key("push-apply").w_full().gap(6.0).items_center();
    if bad {
        last = last.child(message("Enter a signed amount at each end.", t));
    }
    rows.push(last.child(el().grow(1.0)).child(done(t, bad, apply)));
    Some((title, rows))
}
