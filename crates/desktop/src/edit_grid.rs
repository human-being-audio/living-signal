//! The time step is shared by the clip editor and Arrangement. Only the
//! pointer can leave the grid. Arrows always go by the chosen step.

use std::fmt::Write;

use rune::{Align, El, HasPopup, Key, LineCap, Shape, Side, Tx, col, el, row, text};
use timing::Quarters;

use crate::{
    Window,
    bars::Snap,
    notes::beats,
    theme::{self, Theme},
    transport,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Division {
    #[default]
    Auto,
    Bar,
    Beat,
    /// How many steps in a quarter note.
    Parts(u32),
}

const OPTIONS: [(&str, Division); 11] = [
    ("Auto", Division::Auto),
    ("Bar", Division::Bar),
    ("Beat", Division::Beat),
    ("1/4", Division::Parts(1)),
    ("1/8", Division::Parts(2)),
    ("1/16", Division::Parts(4)),
    ("1/32", Division::Parts(8)),
    ("1/64", Division::Parts(16)),
    ("1/8 triplet", Division::Parts(3)),
    ("1/16 triplet", Division::Parts(6)),
    ("1/32 triplet", Division::Parts(12)),
];

#[derive(Default)]
pub(crate) struct EditGrid {
    division: Division,
    free: bool,
    /// Which button opened the list.
    from_clip: Option<bool>,
}

fn fraction(parts: u32) -> Quarters {
    Quarters::new(1, parts).unwrap_or_default()
}

impl EditGrid {
    /// Swing groups straight divisions in pairs. Respect the written
    /// beat, bar or triplet when the musician has chosen one explicitly.
    pub(crate) const fn swing(&self) -> bool {
        matches!(
            self.division,
            Division::Auto | Division::Parts(1 | 2 | 4 | 8 | 16)
        )
    }

    pub(crate) const fn is_free(&self) -> bool {
        self.free
    }

    pub(crate) fn note_label(&self) -> &'static str {
        match self.division {
            Division::Auto => "1/16",
            other => OPTIONS
                .iter()
                .find(|(_, d)| *d == other)
                .map_or("1/16", |(label, _)| label),
        }
    }

    pub(crate) fn toggle(&mut self) {
        self.free = !self.free;
    }

    pub(crate) fn snap(&self, auto: Snap) -> Snap {
        match self.division {
            Division::Auto => auto,
            Division::Bar => Snap::Bar,
            Division::Beat => Snap::Beat,
            Division::Parts(parts) => Snap::Fixed(fraction(parts)),
        }
    }

    pub(crate) fn pointer(&self, auto: Snap, alt: bool) -> Snap {
        if self.free || alt {
            Snap::Fixed(fraction(4_096))
        } else {
            self.snap(auto)
        }
    }

    pub(crate) fn minimum(&self, step: Quarters, alt: bool) -> Quarters {
        if self.free || alt {
            fraction(4_096)
        } else {
            step
        }
    }

    /// The distance pulled, measured from the original spot. Half goes right.
    pub(crate) fn delta(&self, dx: f32, beat: f32, step: Quarters, alt: bool) -> Quarters {
        let step = self.minimum(step, alt);
        Snap::pulled_fixed(dx / beat, step)
    }

    /// A new note starts on the line on the left of the pointer.
    pub(crate) fn before(&self, x: f32, beat: f32, step: Quarters, alt: bool) -> Quarters {
        let step = self.minimum(step, alt);
        Snap::floor_fixed(x.max(0.0) / beat, step)
    }
}

impl Window {
    /// Open the grid beside the clip editor or the Arrangement.
    pub const fn show_grid(&mut self, clip: bool) {
        self.edit_grid.from_clip = Some(clip);
    }

    pub(crate) fn note_step(&self) -> Quarters {
        let meter = self.clip_meter();
        match self.edit_grid.snap(Snap::Sixteenth) {
            Snap::Bar => meter.bar(),
            Snap::Beat => meter.beat(),
            Snap::Sixteenth => fraction(4),
            Snap::Fixed(step) => step,
        }
    }

    pub(crate) fn clip_snap(&self) -> Snap {
        self.edit_grid.snap(self.arranged.snap())
    }

    pub(crate) fn pointer_snap(&self, alt: bool) -> Snap {
        self.edit_grid.pointer(self.arranged.snap(), alt)
    }

    fn choose_grid(&mut self, division: Division) {
        self.edit_grid.division = division;
        self.edit_grid.free = false;
        let step = self.note_step();
        if let Some(open) = &mut self.open {
            open.set_step(step);
        }
    }
}

fn key(clip: bool) -> &'static str {
    if clip {
        "clip-grid"
    } else {
        "arrangement-grid"
    }
}

pub(crate) fn button(window: &Window, clip: bool, theme: &Theme) -> El {
    grid_button(window, clip, false, theme)
}

pub(crate) fn grid_button(window: &Window, clip: bool, beside: bool, theme: &Theme) -> El {
    let grid = &window.edit_grid;
    let name = if clip {
        "Clip grid"
    } else {
        "Arrangement grid"
    };
    let choice = OPTIONS
        .iter()
        .find(|(_, division)| *division == grid.division);
    let label = choice.map_or("Auto", |&(name, _)| name);
    let words = if grid.free {
        "Free".to_owned()
    } else {
        label.replace(" triplet", "T")
    };
    let value = if grid.free {
        format!("Free, arrows by {label}")
    } else {
        label.to_owned()
    };
    transport::button(key(clip), name, theme)
        .has_popup(HasPopup::Menu)
        .expanded(grid.from_clip == Some(clip))
        .a11y_value(value.as_str())
        .press_on_return()
        .gap(5.0)
        .child(
            text("Grid")
                .font(if beside {
                    theme::label()
                } else {
                    theme::small()
                })
                .color(if beside { theme.text } else { theme.quiet }),
        )
        .children(beside.then(|| el().grow(1.0)))
        .child(text(words.as_str()).font(theme::label()).color(theme.text))
        .on_press(move |window: &mut Window, tx: &mut Tx| {
            window.show_grid(clip);
            tx.focus("snap-to-grid", true);
        })
}

pub(crate) fn menu(window: &Window, theme: &Theme) -> Option<El> {
    let grid = &window.edit_grid;
    let clip = grid.from_clip?;
    let side = if clip { Side::Top } else { Side::Bottom };
    let close = move |window: &mut Window, tx: &mut Tx| {
        window.edit_grid.from_clip = None;
        tx.focus(key(clip), true);
    };
    let item = |index: usize, label: &str, on| {
        let item_key = |at| {
            if at == 0 {
                "snap-to-grid".to_owned()
            } else {
                format!("grid-{at}")
            }
        };
        transport::button(&item_key(index), label, theme)
            .on_key(move |_: &mut Window, key, tx| {
                let last = OPTIONS.len();
                let next = match key.key {
                    Key::Down => (index + 1) % (last + 1),
                    Key::Up => index.checked_sub(1).unwrap_or(last),
                    Key::Right if (1..=6).contains(&index) => (index + 6).min(last),
                    Key::Left if index > 6 => index - 6,
                    Key::Home => 0,
                    Key::End => last,
                    _ => return false,
                };
                tx.focus(item_key(next), true);
                tx.scroll_into_view(item_key(next));
                true
            })
            .w_full()
            .role("menuitemradio")
            .checked(on)
            .press_on_return()
            .justify_start()
            .fill(if on { theme.on } else { theme.control })
            .child(
                text(if on { "✓" } else { "" })
                    .w(18.0)
                    .font(theme::label())
                    .color(theme.text),
            )
            .child(text(label).font(theme::label()).color(theme.text))
    };
    let snap = item(0, "Snap to grid", !grid.free)
        .role("menuitemcheckbox")
        .on_press(move |window: &mut Window, tx: &mut Tx| {
            window.edit_grid.toggle();
            close(window, tx);
        });
    let list = transport::list("edit-grid", key(clip), (side, Align::Start), theme)
        .w(284.0)
        .role("menu")
        .label("Grid")
        .modal_tx(true, close)
        .child(snap)
        .child(el().h(1.0).w_full().fill(theme.line));
    let mut first = col().w(112.0).gap(2.0);
    let mut rest = col().grow(1.0).gap(2.0);
    for (i, (name, division)) in OPTIONS.into_iter().enumerate() {
        let choice = item(i + 1, name, grid.division == division).on_press(
            move |window: &mut Window, tx: &mut Tx| {
                window.choose_grid(division);
                close(window, tx);
            },
        );
        if i < 6 {
            first = first.child(choice);
        } else {
            if i == 8 {
                rest = rest.child(el().w_full().h(1.0).fill(theme.line));
            }
            rest = rest.child(choice);
        }
    }
    Some(list.child(row().gap(6.0).child(first).child(rest)))
}

/// Draw only lines far enough apart to distinguish. Bound the work even
/// for a very long song. The step itself never changes to fit the screen.
pub(crate) fn grid_lines(
    shape: Shape,
    (width, height): (f32, f32),
    beat: f32,
    step: Quarters,
    theme: &Theme,
) -> Shape {
    divisions(shape, (width, height), beat, step, theme.control)
}

pub(crate) fn divisions(
    shape: Shape,
    (width, height): (f32, f32),
    beat: f32,
    step: Quarters,
    ink: rune::Color,
) -> Shape {
    let gap = beat * beats(step);
    if gap < 5.0 || width / gap > 16_384.0 {
        return shape;
    }
    let mut lines = String::new();
    for i in 1..=16_384_u16 {
        let x = f32::from(i) * gap;
        if x >= width {
            break;
        }
        let _always = write!(lines, "M{x} 0 V{height} ");
    }
    shape.stroke_svg(&lines, 1.0, LineCap::Butt, ink)
}
