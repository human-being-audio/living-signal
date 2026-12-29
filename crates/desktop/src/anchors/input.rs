//! Keep both text boxes intact while one number is being typed.
//! No partial or invalid pair can be applied to a song.

use project::Anchor;
use rune::{El, TextEdit, el, row, text, text_input};
use timing::Quarters;

use super::{Preview, WAVE, Window, pitch};
use crate::theme::{self, Theme};

pub(super) struct Fields {
    pub beat: TextEdit,
    pub frame: TextEdit,
    last: (String, String),
    pub invalid: Option<&'static str>,
}

pub(super) fn number(beat: Quarters) -> String {
    let (n, d) = beat.ratio();
    if d == 1 {
        n.to_string()
    } else {
        format!("{n}/{d}")
    }
}

impl Fields {
    pub(super) fn new(a: &Anchor) -> Self {
        let last = (number(a.beat), a.frame.to_string());
        let mut beat = TextEdit::new(last.0.clone());
        let mut frame = TextEdit::new(last.1.clone());
        beat.anchor = 0;
        frame.anchor = 0;
        Self {
            beat,
            frame,
            last,
            invalid: None,
        }
    }
}

fn beat(s: &str) -> Option<Quarters> {
    let s = s.trim();
    if s.len() > 38 {
        return None;
    }
    let Some((whole, fraction)) = s.split_once('.') else {
        return project::read_beat(s);
    };
    if fraction.is_empty()
        || fraction.len() > 8
        || !s.bytes().all(|c| c == b'.' || c.is_ascii_digit())
    {
        return None;
    }
    let n = format!("{whole}{fraction}").parse().ok()?;
    Quarters::from_ratio(n, 10_i128.checked_pow(fraction.len().try_into().ok()?)?)
}

impl Preview {
    pub(super) fn read_fields(&mut self) {
        let fields = &mut self.fields;
        if fields.last.0 == fields.beat.text && fields.last.1 == fields.frame.text {
            return;
        }
        fields.last.0.clone_from(&fields.beat.text);
        fields.last.1.clone_from(&fields.frame.text);
        let beat = beat(&fields.beat.text);
        let frame = fields.frame.text.trim().parse::<u64>();
        self.error = None;
        match (beat, frame) {
            (Some(beat), Ok(frame)) => self.put(beat, frame),
            _ => self.error = Some("Enter a beat such as 2 or 3/2 and a whole frame number"),
        }
        self.fields.invalid = self.error.take();
    }
}

fn field(p: &Preview, is_beat: bool, theme: &Theme) -> El {
    let (id, name, edit, help) = if is_beat {
        (
            "anchor-beat-number",
            "Beat",
            &p.fields.beat,
            "Quarter notes from zero. Enter a number or a fraction such as 5/2.",
        )
    } else {
        (
            "anchor-frame-number",
            "Frame",
            &p.fields.frame,
            "Whole frames of the original file from zero.",
        )
    };
    let input = text_input(edit, theme::label())
        .key(id)
        .label(name)
        .description_static(help)
        .help(help)
        .single_line()
        .size(if is_beat { 112.0 } else { 108.0 }, 24.0)
        .px(6.0)
        .fill(theme.ground)
        .color(theme.text)
        .border(1.0, theme.line)
        .focus_ring(1.5, 1.0, theme.text)
        .on_edit_opt(move |window: &mut Window| {
            let fields = &mut window.anchors.as_mut()?.fields;
            Some(if is_beat {
                &mut fields.beat
            } else {
                &mut fields.frame
            })
        })
        .on_submit(|window: &mut Window, tx| {
            if let Some(p) = &mut window.anchors {
                p.read_fields();
                if p.fields.invalid.is_none() {
                    tx.focus(WAVE, true);
                }
            }
        });
    row()
        .items_center()
        .gap(6.0)
        .child(text(name).font(theme::label()).color(theme.text))
        .child(input)
}

pub(super) fn view(p: &Preview, theme: &Theme) -> El {
    let file = p.draft.file();
    let details = format!("{} Hz · {} frames", file.rate, file.frames);
    let fields = row()
        .items_center()
        .w_full()
        .gap(10.0)
        .child(field(p, true, theme))
        .child(field(p, false, theme))
        .child(el().grow(1.0));
    if let Some(cents) = p.draft.tuning() {
        return fields.child(pitch::controls(p, cents, theme));
    }
    fields.child(
        text(&details)
            .font(theme::small())
            .help(&details)
            .color(theme.quiet)
            .shrink()
            .truncate(),
    )
}

#[cfg(test)]
mod tests {
    use super::{Quarters, beat, number};

    #[test]
    fn a_fraction_or_a_decimal_can_name_the_same_beat() {
        for s in ["2.5", "5/2", "2.50"] {
            assert_eq!(beat(s), Quarters::new(5, 2));
            assert_eq!(number(beat(s).unwrap()), "5/2");
        }
        for s in ["2.", "..", "2..1", "1/0", "0.1/2", "5e3"] {
            assert_eq!(beat(s), None);
        }
    }
}
