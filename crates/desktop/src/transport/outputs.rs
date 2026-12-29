//! Which output the sound goes to, and through which of its channels.

use rune::{El, ScrollSpec, Tx, col, el, row, text};
use studio::{Command, Destination, Output};

use super::{buffers::can_change, button, word};
use crate::{
    Window, shape,
    theme::{self, Theme},
};

/// How many pairs of channels are beside each other, as wide as the buffer sizes.
const ACROSS: usize = 6;

impl Window {
    /// Asking for all of them can take a moment, so do it only when it is opened.
    pub fn show_outputs(&mut self, open: bool) {
        self.outputs = open.then(|| self.studio.outputs());
    }

    fn switch_outputs(&mut self, tx: &mut Tx) {
        self.show_outputs(self.outputs.is_none());
        if self.outputs.is_none() {
            return;
        }
        let asked = self.studio.output();
        if can_change(&self.studio) {
            tx.focus(key(&asked), false);
        }
        // Either list can be longer than what is shown of it.
        tx.scroll_into_view(key(&asked));
        if let Some(pair) = asked.pair() {
            tx.scroll_into_view(cell(pair.first));
        }
    }

    fn go_to(&mut self, to: Destination) {
        self.act(Command::Output(to));
        // Somebody may have plugged one in or out since.
        self.show_outputs(true);
    }
}

/// What was asked for, and under it everything there is while that is open. The panel
/// that it is in is this tall at most.
pub(super) fn view(window: &Window, tall: f32, theme: &Theme) -> El {
    let asked = window.studio.output();
    let is_open = window.outputs.is_some();
    let shape = if is_open {
        shape::unfolded(theme.quiet)
    } else {
        shape::folded(theme.quiet)
    };
    let title = text("Audio output").font(theme::title()).color(theme.text);
    let name = text(asked.name())
        .font(theme::label())
        .color(theme.text)
        .shrink()
        .truncate();
    let whole = button("audio-output", "Audio output", theme)
        .a11y_value(asked.name())
        .expanded(is_open)
        .press_on_return()
        .w_full()
        .px(0.0)
        .gap(6.0)
        .justify_start()
        .child(shape)
        .child(title)
        .child(el().grow(1.0))
        .child(name)
        .on_press(|window: &mut Window, tx: &mut Tx| window.switch_outputs(tx));
    let list = window.outputs.as_deref();
    let list = list.map(|outputs| choices(window, &asked, outputs, tall, theme));
    col()
        .w_full()
        .gap(6.0)
        .child(whole)
        .children(list.into_iter().flatten())
}

fn choices(
    window: &Window,
    asked: &Destination,
    outputs: &[Output],
    tall: f32,
    theme: &Theme,
) -> Vec<El> {
    let can_change = can_change(&window.studio);
    let line = |to: Destination, name: &str, beside: &str, is_on: bool, can_press: bool| {
        let color = if is_on || can_press {
            theme.text
        } else {
            theme.quiet
        };
        let line = button(&key(&to), name, theme)
            .role("radio")
            .checked(is_on)
            .a11y_value(beside)
            .w_full()
            .gap(6.0)
            .justify_start()
            .fill(if is_on { theme.on } else { theme.control })
            .children(is_on.then(|| shape::on(theme.text)))
            .child(
                text(name)
                    .font(theme::label())
                    .color(color)
                    .shrink()
                    .truncate(),
            )
            .child(el().grow(1.0))
            .child(word(beside, theme).a11y_hidden());
        pressed(line, to, can_press)
    };
    // Which one that is, unless the computer has none.
    let system = outputs.iter().find(|output| output.is_system);
    let system = system.map_or("", |output| &output.name);
    let is_system = *asked == Destination::System;
    let first = line(
        Destination::System,
        &Destination::System.name(),
        system,
        is_system,
        can_change,
    );
    let is_missing = asked.among(outputs).is_none();
    let missing =
        is_missing.then(|| line(asked.clone(), &asked.name(), "Not connected", true, false));
    let all = outputs.iter().filter_map(|output| {
        let first = output.pairs().into_iter().next()?;
        let is_on = !is_missing && is_of(asked, output);
        // Whoever presses the one that is chosen keeps its channels.
        let to = if is_on { asked.clone() } else { first };
        Some(line(to, &output.name, "", is_on, can_change))
    });
    // Moving focus must never reopen the sound card. Enter chooses.
    let list = col()
        .key("audio-outputs")
        .role("radiogroup")
        .label("Outputs")
        .focus_group()
        .no_focus_follows()
        .w_full()
        .gap(2.0)
        // One that is cut in half shows that there are more.
        .max_h((tall - 320.0).clamp(50.0, 168.0))
        .scroll(ScrollSpec::default())
        .child(first)
        .children(missing)
        .children(all);
    let chosen = outputs.iter().find(|output| is_of(asked, output));
    let chosen = chosen.filter(|output| output.channels > 2);
    let channels = chosen.map(|output| channels(asked, output, can_change, tall, theme));
    [list]
        .into_iter()
        .chain(channels.into_iter().flatten())
        .collect()
}

/// The pairs of the output that is chosen. Its other channels stay silent.
fn channels(
    asked: &Destination,
    output: &Output,
    can_change: bool,
    tall: f32,
    theme: &Theme,
) -> [El; 2] {
    let pair = |to: &Destination| {
        let first = to.pair().map_or(0, |pair| pair.first);
        let left = u32::from(first) + 1;
        let is_alone = left == u32::from(output.channels);
        let (name, short) = if is_alone {
            (format!("Channel {left}"), left.to_string())
        } else {
            let right = left + 1;
            (
                format!("Channels {left} and {right}"),
                format!("{left}–{right}"),
            )
        };
        let is_on = to == asked;
        let color = if is_on || can_change {
            theme.text
        } else {
            theme.quiet
        };
        let choice = button(&cell(first), &name, theme)
            .role("radio")
            .checked(is_on)
            .w(50.0)
            .px(2.0)
            .gap(3.0)
            .fill(if is_on { theme.on } else { theme.panel })
            .children(is_on.then(|| shape::on(theme.text)))
            .child(text(short).font(theme::label()).color(color));
        pressed(choice, to.clone(), can_change)
    };
    let pairs = output.pairs();
    let rows = pairs.chunks(ACROSS).map(|pairs| {
        let pairs = pairs.iter().map(pair);
        row().gap(2.0).children(pairs)
    });
    let title = text("Channels")
        .font(theme::label())
        .color(theme.quiet)
        .a11y_hidden();
    let rows = col()
        .key("output-channels")
        .role("radiogroup")
        .label("Channels")
        .focus_group()
        .no_focus_follows()
        .w_full()
        .gap(2.0)
        .max_h((tall - 346.0).clamp(24.0, 64.0))
        .scroll(ScrollSpec::default())
        .children(rows);
    [title, rows]
}

fn pressed(choice: El, to: Destination, can_press: bool) -> El {
    if can_press {
        choice
            .press_on_return()
            .on_press(move |window: &mut Window| window.go_to(to.clone()))
    } else {
        choice.disabled(true)
    }
}

fn is_of(asked: &Destination, output: &Output) -> bool {
    asked.pair().is_some_and(|pair| pair.output == output.id)
}

/// One for each output, whichever of its channels are chosen.
fn key(to: &Destination) -> String {
    let id = to.pair().map_or("", |pair| &pair.output);
    format!("audio-output-{id}")
}

/// The one for the pair that begins with this channel, counted from 0.
fn cell(first: u16) -> String {
    format!("output-channels-{first}")
}
