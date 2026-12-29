//! What the sound card was asked for, and what it actually gives us.

use rune::{El, Tx, col, row, text};
use studio::{AudioHealth, Buffer, Command, Studio, latency};
use timing::Latency;

use super::{button, word};
use crate::{
    Window, shape,
    theme::{self, Theme},
};

/// The panel only needs redrawing when one of these changes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Buffers {
    asked: Buffer,
    output: AudioHealth,
    rate: u32,
    can_change: bool,
    waiting: Option<&'static str>,
}

impl Buffers {
    pub(crate) fn of(studio: &Studio) -> Self {
        Self {
            asked: studio.buffer(),
            output: studio.audio_health(),
            rate: studio.sample_rate(),
            can_change: can_change(studio),
            waiting: if studio.is_playing() {
                Some("Stop to change")
            } else if studio.finishing_recording() {
                Some("Finishing recording")
            } else {
                None
            },
        }
    }

    pub(super) fn focus(self, tx: &mut Tx) {
        if self.can_change {
            tx.focus(key(self.asked), false);
        }
    }

    pub(super) fn view(self, theme: &Theme) -> El {
        let title = text("Buffer size")
            .font(theme::title())
            .color(theme.text)
            .a11y_hidden();
        let stop = self.waiting.map(|why| word(why, theme));
        let header = row()
            .w_full()
            .justify_between()
            .items_center()
            .child(title)
            .children(stop);
        // Moving focus must never reopen the sound card. Enter chooses.
        let choices = row()
            .key("buffer-size")
            .role("radiogroup")
            .label("Buffer size")
            .focus_group()
            .no_focus_follows()
            .gap(2.0)
            .children(Buffer::ALL.map(|size| self.choice(size, theme)));
        let AudioHealth {
            frames,
            missed,
            dropouts,
        } = self.output;
        let actual = if frames == 0 {
            "Waiting for output".to_owned()
        } else {
            let duration = latency(Latency::new(frames), self.rate);
            format!("{frames} frames · {duration}")
        };
        let output = row()
            .role("status")
            .label("Output")
            .a11y_value(actual.as_str())
            .w_full()
            .justify_between()
            .child(word("Output", theme).a11y_hidden())
            .child(
                text(actual.as_str())
                    .font(theme::label())
                    .color(theme.text)
                    .a11y_hidden(),
            );
        let counts = row()
            .w_full()
            .justify_between()
            .child(count(missed, "missed deadline", theme))
            .child(count(dropouts, "dropout", theme));
        let more = Buffer::ALL
            .iter()
            .any(|size| size.frames() > frames.max(self.asked.frames()));
        let hint = (more && (missed > 0 || dropouts > 0)).then(|| {
            text("Try a larger buffer")
                .font(theme::label())
                .color(theme.text)
        });
        col()
            .w_full()
            .gap(6.0)
            .child(header)
            .child(choices)
            .child(output)
            .child(counts)
            .children(hint)
    }

    fn choice(self, size: Buffer, theme: &Theme) -> El {
        let frames = size.frames();
        let selected = size == self.asked;
        let color = if self.can_change || selected {
            theme.text
        } else {
            theme.quiet
        };
        let choice = button(&key(size), &format!("{frames} frames"), theme)
            .role("radio")
            .checked(selected)
            .w(50.0)
            .px(2.0)
            .gap(3.0)
            .fill(if selected { theme.on } else { theme.panel })
            .children(selected.then(|| shape::on(theme.text)))
            .child(text(frames.to_string()).font(theme::label()).color(color));
        if self.can_change {
            choice
                .press_on_return()
                .on_press(move |window: &mut Window| window.act(Command::Buffer(size)))
        } else {
            choice.disabled(true)
        }
    }
}

/// Whether a choice can be pressed. The one that was just made keeps the focus while
/// the sound card opens again.
pub(super) fn can_change(studio: &Studio) -> bool {
    studio.can_change_buffer() || studio.is_reopening()
}

fn key(size: Buffer) -> String {
    format!("buffer-{}", size.frames())
}

fn count(number: u32, what: &str, theme: &Theme) -> El {
    let ending = if number == 1 { "" } else { "s" };
    let color = if number == 0 { theme.quiet } else { theme.text };
    text(format!("{number} {what}{ending}"))
        .font(theme::label())
        .color(color)
}
