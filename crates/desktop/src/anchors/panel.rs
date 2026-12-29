//! A modal like Edit sound. The order on screen is the keyboard order.

use rune::{Align, El, HasPopup, Side, Tx, el, row, text};

use super::{
    BUTTON, Preview, Target, WIDTH, Window, apply, close, finish, input, open, pitch, waveform,
};
use crate::{
    shape,
    theme::{self, Theme},
    transport::{self, button},
};

pub(crate) fn opener(clip: &project::Clip, compact: bool, theme: &Theme) -> Option<El> {
    (!clip.sounds.is_empty()).then(|| {
        let name = format!("Beat anchors for {}", clip.name);
        let words = if compact { "Anchors" } else { "Beat anchors" };
        button(BUTTON, &name, theme)
            .gap(5.)
            .children((theme.look != theme::Look::Original).then(|| waveform::pin(theme)))
            .has_popup(HasPopup::Dialog)
            .help("Put beats on frames of this recording")
            .child(text(words).font(theme.label()).color(theme.text))
            .on_press(|window: &mut Window, tx: &mut Tx| open(window, Target::Clip, tx))
    })
}

pub(super) fn word(key: &str, name: &str, enabled: bool, theme: &Theme) -> El {
    button(key, name, theme)
        .disabled(!enabled)
        .press_on_return()
        .fill(theme.well)
        .child(
            text(name)
                .font(theme.label())
                .color(if enabled { theme.text } else { theme.quiet }),
        )
}

fn arrow(key: &str, name: &str, next: bool, enabled: bool, theme: &Theme) -> El {
    let ink = if enabled { theme.text } else { theme.quiet };
    button(key, name, theme)
        .w(24.0)
        .help(name)
        .disabled(!enabled)
        .press_on_return()
        .fill(theme.well)
        .child(if next {
            shape::later(ink)
        } else {
            shape::earlier(ink)
        })
}

fn title(p: &Preview, theme: &Theme) -> El {
    let file = &p.draft.file().name;
    let role = if p.side().outgoing {
        "Fading out · "
    } else {
        ""
    };
    let direction = if p.side().backwards {
        "Reversed · "
    } else {
        ""
    };
    let name = format!("{role}{direction}{file}");
    let mut line = row()
        .w_full()
        .h(24.0)
        .items_center()
        .gap(6.0)
        .child(
            text("Beat anchors")
                .font(theme.device_title())
                .color(theme.text),
        )
        .child(
            text(name)
                .font(theme.label())
                .color(theme.quiet)
                .shrink()
                .truncate()
                .help(file),
        )
        .child(el().grow(1.0));
    if p.draft.tuning().is_some() {
        let file = p.draft.file();
        let details = format!("{} Hz · {} frames", file.rate, file.frames);
        line = line.child(
            text(&details)
                .font(theme::small())
                .color(theme.quiet)
                .shrink()
                .truncate()
                .help(&details),
        );
    }
    let n = p.selection.sides.len();
    if n > 1 {
        let page = |next| {
            let (key, name, i) = if next {
                ("anchor-next-cut", "Next cut", p.side + 1)
            } else {
                ("anchor-prev-cut", "Previous cut", p.side.saturating_sub(1))
            };
            let enabled = !p.dirty && i < n && i != p.side;
            arrow(key, name, next, enabled, theme).on_press(move |w: &mut Window| {
                if let Some(p) = &mut w.anchors
                    && !p.dirty
                {
                    p.reset(&mut w.studio, i);
                }
            })
        };
        line = line
            .child(page(false))
            .child(
                text(format!("Cut {} of {n}", p.side + 1))
                    .font(theme::small())
                    .color(theme.text),
            )
            .child(page(true));
    }
    line
}

fn controls(p: &Preview, theme: &Theme) -> El {
    let count = p.draft.points().len();
    let step = |next| {
        let (key, name, i) = if next {
            ("anchor-next", "Next anchor", p.active + 1)
        } else {
            ("anchor-prev", "Previous anchor", p.active.saturating_sub(1))
        };
        arrow(key, name, next, i < count && i != p.active, theme).on_press(move |w: &mut Window| {
            if let Some(p) = &mut w.anchors {
                p.select(i);
            }
        })
    };
    let hit = |next| {
        let (key, name) = if next {
            ("anchor-next-hit", "Move to next transient")
        } else {
            ("anchor-prev-hit", "Move to previous transient")
        };
        arrow(key, name, next, p.hit(next).is_some(), theme).on_press(move |w: &mut Window| {
            if let Some(p) = &mut w.anchors
                && let Some(at) = p.hit(next)
            {
                p.move_to(at);
            }
        })
    };
    let zoom = |more| {
        let (key, name, s, enabled) = if more {
            ("anchor-zoom-in", "Zoom in", "+", p.closer())
        } else {
            ("anchor-zoom-out", "Zoom out", "−", p.zoom > 0)
        };
        button(key, name, theme)
            .w(24.0)
            .help(name)
            .press_on_return()
            .disabled(!enabled)
            .fill(theme.well)
            .child(text(s).font(theme.label()).color(if enabled {
                theme.text
            } else {
                theme.quiet
            }))
            .on_press(move |w: &mut Window| {
                if let Some(p) = &mut w.anchors {
                    if more && p.closer() {
                        p.zoom += 1;
                    }
                    if !more {
                        p.zoom = p.zoom.saturating_sub(1);
                    }
                }
            })
    };
    let position = format!("{} of {count}", p.active + 1);
    row()
        .w_full()
        .items_center()
        .gap(4.0)
        .child(step(false))
        .child(text(position).font(theme::small()).color(theme.text))
        .child(step(true))
        .child(
            word("anchor-add", "Add anchor", p.between(None).is_ok(), theme).on_press(
                |w: &mut Window| {
                    if let Some(p) = &mut w.anchors {
                        p.add(None);
                    }
                },
            ),
        )
        .child(
            word("anchor-remove", "Remove", count > 2, theme)
                .label("Remove anchor")
                .on_press(|w: &mut Window| {
                    if let Some(p) = &mut w.anchors {
                        p.remove();
                    }
                }),
        )
        .child(el().grow(1.0))
        .child(hit(false))
        .child(text("Transient").font(theme::small()).color(theme.quiet))
        .child(hit(true))
        .child(el().w(6.0))
        .child(zoom(false))
        .child(zoom(true))
}

fn summary(window: &Window, p: &Preview, theme: &Theme) -> El {
    let n = p.draft.readings();
    let mut words = if n == 1 {
        "One cut".to_owned()
    } else {
        format!("Shared by {n} cuts")
    };
    let microphones = p.side().microphones;
    if microphones > 1 {
        words = format!("{microphones} linked microphones · {words}");
    }
    let places = u32::try_from(p.side().clip).map_or(0, |i| window.parts.uses(i));
    if places > 1 {
        words = format!("{words} · Clip linked in {places} places");
    }
    if let Some(cents) = p.draft.tuning() {
        if cents == 0 {
            words.push_str(" · Original pitch");
        } else {
            words = format!("{words} · {cents:+} cents");
        }
    } else {
        words.push_str(" · Pitch follows speed");
    }
    let value = p.problem().unwrap_or(&words);
    let status = text(value)
        .key("anchor-status")
        .role("status")
        .font(theme.label())
        .h(18.0)
        .shrink()
        .help(value)
        .color(if p.problem().is_some() {
            theme.text
        } else {
            theme.quiet
        })
        .truncate();
    row()
        .w_full()
        .items_center()
        .gap(10.0)
        .child(pitch::toggle(p, theme))
        .child(status)
}

fn actions(p: &Preview, theme: &Theme) -> El {
    let mut bar = row().w_full().items_center().gap(5.0);
    let mark = || {
        text("✓")
            .font(theme.label())
            .color(theme.text)
            .a11y_hidden()
    };
    if p.can_stop() {
        bar = bar.child(
            word("anchor-stop", "Stop following", true, theme)
                .help("Keep this cut’s file interval and return to original speed")
                .on_press(|w: &mut Window, tx: &mut Tx| finish(w, tx, true)),
        );
    }
    if p.draft.can_separate() {
        bar = bar.child(
            word("anchor-separate", "Make independent", !p.linked, theme)
                .help(if p.side().microphones > 1 {
                    "Give this phrase its own beat anchors on all linked microphones"
                } else {
                    "Give this cut its own beat anchors"
                })
                .checked(p.separate)
                .children(p.separate.then(mark))
                .fill(if p.separate { theme.on } else { theme.well })
                .on_press(|w: &mut Window| {
                    if let Some(p) = &mut w.anchors {
                        p.separate(&mut w.studio);
                    }
                }),
        );
    }
    if p.selection.linkable {
        let help = "Share anchors across selected recordings of the same length and rate. Use only files from the same clock with the same first frame.";
        bar = bar.child(
            word("anchor-link", "Link selected", !p.separate, theme)
                .checked(p.linked)
                .children(p.linked.then(mark))
                .help(help)
                .description_static(help)
                .fill(if p.linked { theme.on } else { theme.well })
                .on_press(|w: &mut Window| {
                    if let Some(p) = &mut w.anchors {
                        p.link(&mut w.studio);
                    }
                }),
        );
    }
    if p.dirty || p.error.is_some() || p.fields.invalid.is_some() || p.tuner.invalid.is_some() {
        bar = bar.child(
            word("anchor-reset", "Reset", true, theme).on_press(|w: &mut Window| {
                if let Some(p) = &mut w.anchors {
                    p.reset(&mut w.studio, p.side);
                }
            }),
        );
    }
    bar.child(el().grow(1.0))
        .child(word("anchor-cancel", "Cancel", true, theme).on_press(close))
        .child(
            word("anchor-apply", "Apply", p.ready(), theme)
                .fill(if p.ready() { theme.on } else { theme.well })
                .on_press(apply),
        )
}

pub(crate) fn view(window: &Window, room: f32, theme: &Theme) -> Option<El> {
    let p = window.anchors.as_ref()?;
    let side = if p.selection.target == Target::Clip {
        Side::Top
    } else {
        Side::Bottom
    };
    let height = (room - 290.0).clamp(54.0, 138.0);
    Some(
        transport::list(
            "anchor-editor",
            p.selection.anchor(),
            (side, Align::Start),
            theme,
        )
        .role("dialog")
        .label("Beat anchors")
        .w(WIDTH + 22.0)
        .gap(6.0)
        .modal_tx(true, close)
        .child(title(p, theme))
        .child(waveform::view(window, p, height, theme))
        .child(controls(p, theme))
        .child(input::view(p, theme))
        .child(summary(window, p, theme))
        .child(actions(p, theme)),
    )
}
