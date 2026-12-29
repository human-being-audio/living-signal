//! Range ends stay independent. A percent needs three decimal
//! places to distinguish every pair of adjacent attack values.

use project::{
    Id, Layer, RackEdit,
    racks::{EFFECT, NOTES},
};
use rune::{El, Key, KeyEvent, TextEdit, Tx, el, row, text, text_input};

use super::{Page, ROWS, Window, back, button, change, item, show, word};
use crate::theme::{self, Theme};

const INPUT: &str = "chain-value";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Field {
    Name,
    Key(bool),
    Velocity(bool),
    Selector(bool),
    Transpose,
}

fn percent(value: u16) -> String {
    let number = f64::from(value) * 100.0 / f64::from(u16::MAX);
    // Prefer the number a person would type. Even a raw 32,768
    // is 50% for this purpose. Its neighbour is 49.999%.
    for digits in 0..3 {
        let short = format!("{number:.digits$}");
        if velocity(&short) == Some(value) {
            return short;
        }
    }
    format!("{number:.3}")
}

pub(super) fn summary(layer: &Layer, kind: &str) -> String {
    let mut words = vec![];
    if layer.keys != [0, 127] {
        words.push(format!("Keys {}–{}", layer.keys[0], layer.keys[1]));
    }
    if layer.velocity != [0, u16::MAX] {
        let [lo, hi] = layer.velocity.map(percent);
        words.push(format!("Velocity {lo}–{hi}%"));
    }
    if layer.selector != [0, 127] {
        words.push(format!(
            "Selector {}–{}",
            layer.selector[0], layer.selector[1]
        ));
    }
    if layer.transpose != 0 {
        words.push(format!("{:+} semitones", layer.transpose));
    }
    if words.is_empty() {
        return if kind == EFFECT {
            "All positions"
        } else {
            "All notes"
        }
        .into();
    }
    words.join(" · ")
}

fn velocity(value: &str) -> Option<u16> {
    let number: f64 = value
        .strip_suffix('%')
        .unwrap_or(value)
        .trim()
        .parse()
        .ok()?;
    if !(0.0..=100.0).contains(&number) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a checked percentage rounded to a whole velocity"
    )]
    let quantized = (number * f64::from(u16::MAX) / 100.0).round() as u16;
    Some(quantized)
}

impl Field {
    fn title(self) -> &'static str {
        match self {
            Self::Name => "Chain name",
            Self::Key(false) => "Lowest key",
            Self::Key(true) => "Highest key",
            Self::Velocity(false) => "Lowest velocity",
            Self::Velocity(true) => "Highest velocity",
            Self::Selector(false) => "Selector start",
            Self::Selector(true) => "Selector end",
            Self::Transpose => "Transpose",
        }
    }

    fn value(self, chain: &Layer) -> String {
        match self {
            Self::Name => chain.name.clone(),
            Self::Key(high) => chain.keys[usize::from(high)].to_string(),
            Self::Velocity(high) => percent(chain.velocity[usize::from(high)]),
            Self::Selector(high) => chain.selector[usize::from(high)].to_string(),
            Self::Transpose => chain.transpose.to_string(),
        }
    }

    fn unit(self) -> &'static str {
        match self {
            Self::Velocity(_) => "%",
            Self::Transpose => " semitones",
            _ => "",
        }
    }

    fn changed(self, chain: &Layer, raw: &str) -> Result<Layer, &'static str> {
        let raw = raw.trim();
        let mut layer = chain.clone();
        let point = || {
            raw.parse::<u8>()
                .ok()
                .filter(|&n| n <= 127)
                .ok_or("Enter a whole number from 0 to 127.")
        };
        match self {
            Self::Name => {
                if raw.is_empty() || raw.chars().any(char::is_control) {
                    return Err("Give the chain a name on one line.");
                }
                layer.name = raw.into();
            }
            Self::Key(high) => layer.keys[usize::from(high)] = point()?,
            Self::Velocity(high) => {
                layer.velocity[usize::from(high)] =
                    velocity(raw).ok_or("Enter 0 to 100 percent.")?;
            }
            Self::Selector(high) => layer.selector[usize::from(high)] = point()?,
            Self::Transpose => {
                layer.transpose = raw
                    .parse::<i8>()
                    .ok()
                    .filter(|&n| n > i8::MIN)
                    .ok_or("Enter −127 to 127 whole semitones.")?;
            }
        }
        if layer.keys[0] > layer.keys[1]
            || layer.velocity[0] > layer.velocity[1]
            || layer.selector[0] > layer.selector[1]
        {
            return Err("The start cannot be higher than the end.");
        }
        Ok(layer)
    }

    fn key(self) -> String {
        format!("chain-{}", self.title().to_lowercase().replace(' ', "-"))
    }

    fn line(self, layer: &Layer, t: &Theme) -> El {
        let id = layer.id;
        let value = self.value(layer);
        let label = format!("{value}{}", self.unit());
        item(&self.key(), self.title(), t)
            .a11y_value(&label)
            .child(word(self.title(), t))
            .child(el().grow(1.0))
            .child(word(&label, t).truncate().shrink())
            .on_press(move |w: &mut Window, tx: &mut Tx| {
                show(w, Page::Field(id, self), tx);
                w.search = TextEdit::new(&value);
                w.search.anchor = 0;
                tx.focus(INPUT, true);
            })
    }
}

pub(super) fn lines(layer: &Layer, kind: &str, t: &Theme) -> Vec<El> {
    let mut fields = vec![Field::Name];
    if kind != EFFECT {
        fields.extend([
            Field::Key(false),
            Field::Key(true),
            Field::Velocity(false),
            Field::Velocity(true),
        ]);
    }
    fields.extend([Field::Selector(false), Field::Selector(true)]);
    if kind == NOTES {
        fields.push(Field::Transpose);
    }
    fields.into_iter().map(|f| f.line(layer, t)).collect()
}

pub(super) fn restore(w: &mut Window, id: Id, field: Field, tx: &mut Tx) {
    show(w, Page::Layer(id), tx);
    tx.focus(field.key(), tx.focus_visible());
}

fn apply(w: &mut Window, id: Id, field: Field, tx: &mut Tx) {
    let Some((_, _, layer)) = super::find(w, id) else {
        tx.focus(ROWS, true);
        return;
    };
    if let Ok(next) = field.changed(layer, &w.search.text)
        && (next == *layer || change(w, RackEdit::Set(next)))
    {
        restore(w, id, field, tx);
    }
}

pub(super) fn input(w: &Window, layer: &Layer, field: Field, t: &Theme) -> (String, Vec<El>) {
    let id = layer.id;
    let title = format!("{} · {}", layer.name, field.title());
    let error = field.changed(layer, &w.search.text).err();
    let label = match field {
        Field::Velocity(_) => format!("{}, percent", field.title()),
        _ => format!("{}{}", field.title(), field.unit()),
    };
    let input = text_input(&w.search, theme::label())
        .key(INPUT)
        .label(&label)
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .h(28.0)
        .px(8.0)
        .py(5.0)
        .fill(t.ground)
        .color(t.text)
        .border(1.0, t.line)
        .on_edit(|w: &mut Window| &mut w.search)
        .on_submit(move |w: &mut Window, tx| apply(w, id, field, tx))
        .on_input_key(|w: &mut Window, key: &KeyEvent, tx| {
            if key.key == Key::Escape {
                back(w, tx);
                return true;
            }
            false
        });
    let done = button("apply-chain", "Apply", t)
        .press_on_return()
        .child(word("Apply", t))
        .disabled(error.is_some())
        .on_press(move |w: &mut Window, tx: &mut Tx| apply(w, id, field, tx));
    let mut rows = vec![
        row()
            .w_full()
            .items_center()
            .gap(8.0)
            .child(input)
            .child(word(field.unit(), t))
            .child(done),
    ];
    if let Some(why) = error {
        rows.push(
            text(why)
                .role("status")
                .label(why)
                .font(theme::label())
                .color(t.text),
        );
    }
    (title, rows)
}

#[test]
fn a_velocity_in_percent_retains_even_the_last_bit() {
    for n in 0..=u16::MAX {
        assert_eq!(velocity(&percent(n)), Some(n));
    }
    assert_eq!(percent(32_768), "50");
    assert_eq!(velocity("50%"), Some(32_768));
    assert_eq!(velocity("49.999"), Some(32_767));
    for bad in ["NaN", "-1", "101", "", "45%%"] {
        assert_eq!(velocity(bad), None);
    }
}
