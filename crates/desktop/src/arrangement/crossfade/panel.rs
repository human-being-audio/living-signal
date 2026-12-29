//! The upper reading fades out. The lower one takes over.
use super::{KEY, LENGTH, Preview, Window, close, commit, duration, press};
use crate::{
    theme::{self, Theme},
    transport::{self, button},
    waves,
};
use rune::{Align, Color, Cursor, El, LineCap, Phase, Shape, Side, Tx, canvas, el, row, text};

const WIDTH: f32 = 376.0;
const HEIGHT: f32 = 41.0;

fn unit(name: &'static str, frames: bool, p: &Preview, theme: &Theme) -> El {
    let active = frames == p.frames;
    button(
        if frames { "join-frames" } else { "join-time" },
        name,
        theme,
    )
    .checked(active)
    .press_on_return()
    .fill(if active { theme.on } else { theme.well })
    .child(
        text(if active {
            format!("✓ {name}")
        } else {
            name.to_owned()
        })
        .font(theme::label())
        .color(theme.text),
    )
    .on_press(move |window: &mut Window, tx: &mut Tx| {
        if let Some(d) = &mut window.arranged.crossfade {
            if let Some(n) = d.valid() {
                d.set(n);
            }
            d.typed = None;
            d.frames = frames;
            tx.focus(LENGTH, true);
        }
    })
}

fn title(p: &Preview, theme: &Theme) -> El {
    row()
        .w_full()
        .items_center()
        .gap(4.0)
        .child(text("Crossfade").font(theme::label()).color(theme.text))
        .child(el().grow(1.0))
        .child(unit("ms", false, p, theme))
        .child(unit("Frames", true, p, theme))
}

fn strip(
    window: &Window,
    p: &Preview,
    (id, view): (project::Id, model::SoundWindow),
    out: bool,
    color: Color,
    theme: &Theme,
) -> El {
    let picture = el().size(WIDTH, HEIGHT).fill(theme.well).clip_rounded(2.0);
    let Some(wave) = waves::preview_file(
        window,
        id,
        view,
        p.plan.following(out),
        (WIDTH, HEIGHT),
        (theme.well, color),
    ) else {
        return picture.items_center().justify_center().child(
            text("Waveform unavailable")
                .role("status")
                .font(theme::small())
                .color(theme.text),
        );
    };
    let (from, to) = if out {
        (3.0, HEIGHT - 3.0)
    } else {
        (HEIGHT - 3.0, 3.0)
    };
    let path = format!("M0 {from} L{WIDTH} {to}");
    let line = Shape::new().stroke_svg(&path, 1.3, LineCap::Round, theme.text);
    picture
        .a11y_hidden()
        .child(
            el().absolute(0.0, HEIGHT / 2.0)
                .size(WIDTH, 1.0)
                .fill(theme.line),
        )
        .child(wave)
        .child(canvas(line).absolute(0.0, 0.0).size(WIDTH, HEIGHT))
}

fn picture(window: &Window, p: &Preview, theme: &Theme) -> El {
    let song = window.studio.project();
    let area = rune::col().w_full().gap(2.0);
    let Some([old, new]) = p.shown().and_then(|n| p.plan.preview(n)) else {
        let text_limit = format!("Use 2 to {} frames", p.plan.limit());
        return area
            .h(104.0)
            .fill(theme.well)
            .items_center()
            .justify_center()
            .child(
                text(text_limit)
                    .role("status")
                    .color(theme.text)
                    .font(theme::label()),
            );
    };
    let a = theme.quiet;
    let b = window.paint(Some(p.selection[0].0), theme).signal;
    let label = |id, color, side| {
        let file = song
            .sound(id)
            .map_or("Missing sound", |file| file.name.as_str());
        row()
            .items_center()
            .gap(5.0)
            .shrink()
            .child(el().size(8.0, 8.0).radius(1.0).fill(color).a11y_hidden())
            .child(
                text(format!("{side} · {file}"))
                    .font(theme::small())
                    .color(theme.text)
                    .truncate()
                    .shrink(),
            )
    };
    area.child(
        row()
            .size(WIDTH, 18.0)
            .items_center()
            .gap(8.0)
            .child(label(old.0, a, "Out"))
            .child(el().grow(1.0))
            .child(label(new.0, b, "In")),
    )
    .child(strip(window, p, old, true, a, theme))
    .child(strip(window, p, new, false, b, theme))
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "a drag resolves screen positions. Typing keeps all the frame digits"
)]
fn slider(p: &Preview, theme: &Theme) -> El {
    let value = p.value();
    let max = p.plan.limit();
    let n = p.shown().unwrap_or(p.length).clamp(2, max);
    let ratio = n as f32 / max as f32;
    let unit = if p.frames {
        1.0
    } else {
        1_000.0 / f64::from(p.revision.rate)
    };
    let words = p.typed.as_ref().map_or_else(
        || value.clone(),
        |s| {
            let unit = if p.frames { "frames" } else { "ms" };
            format!("{s}▏ {unit}")
        },
    );
    row().key(LENGTH).role("slider").label("Crossfade length")
        .description_static("Type a duration or use the arrows. Shift changes by one frame. Enter applies the crossfade.")
        .a11y_value(value.as_str())
        .range_value(n as f64*unit,2.0*unit,max as f64*unit)
        .range_step(1.0)
        .focus_ring(1.5,1.0,theme.text)
        .size(WIDTH,30.0).px(8.0).items_center().fill(theme.well)
        .cursor(Cursor::ResizeEw)
        .child(text("Length").font(theme::label()).color(theme.text))
        .child(el().grow(1.0))
        .child(text(words).font(theme::label()).color(theme.text))
        .child(el().absolute(0.0,27.0).size(WIDTH*ratio,3.0).fill(theme.progress))
        .child(el().absolute((WIDTH-4.0)*ratio,24.0).size(4.0,6.0).fill(theme.text))
        .on_drag(move |window:&mut Window,drag,tx| {
            if drag.phase==Phase::Down {tx.focus(LENGTH,false);}
            if let Some(d)=&mut window.arranged.crossfade {
                let part=f64::from((drag.x/WIDTH).clamp(0.0,1.0));
                d.set((part*max as f64).round() as u64);
            }
        })
        .on_step(|window:&mut Window,by,tx|{
            if let Some(d)=&mut window.arranged.crossfade {d.step(by,tx.mods().shift);}
        })
        .on_step_limit(move |window:&mut Window,last,_|{
            if let Some(d)=&mut window.arranged.crossfade {d.set(if last{max}else{2});}
        })
        .on_key(press)
}

fn footer(p: &Preview, theme: &Theme) -> El {
    let ready = p.ready().is_some();
    let max = if p.frames {
        format!("{} frames", p.plan.limit())
    } else {
        duration(p.plan.limit(), p.revision.rate)
    };
    let remove = p.plan.length().map(|_| {
        button("remove-crossfade", "Remove crossfade", theme)
            .press_on_return()
            .child(text("Remove").font(theme::label()).color(theme.text))
            .on_press(|window: &mut Window, tx: &mut Tx| commit(window, tx, true))
    });
    row()
        .w_full()
        .items_center()
        .gap(4.0)
        .child(
            text(format!("Up to {max}"))
                .role("status")
                .font(theme::small())
                .color(theme.quiet)
                .shrink()
                .truncate(),
        )
        .child(el().grow(1.0))
        .children(remove)
        .child(
            button("cancel-crossfade", "Cancel", theme)
                .press_on_return()
                .child(text("Cancel").font(theme::label()).color(theme.text))
                .on_press(close),
        )
        .child(
            button("apply-crossfade", "Apply crossfade", theme)
                .press_on_return()
                .disabled(!ready)
                .fill(theme.on)
                .child(text("Apply").font(theme::label()).color(if ready {
                    theme.text
                } else {
                    theme.quiet
                }))
                .on_press(|window: &mut Window, tx: &mut Tx| commit(window, tx, false)),
        )
}

pub(crate) fn view(window: &Window, theme: &Theme) -> Option<El> {
    let p = window.arranged.crossfade.as_ref()?;
    Some(
        transport::list("join-preview", KEY, (Side::Bottom, Align::Start), theme)
            .role("dialog")
            .label("Crossfade")
            .w(WIDTH + 22.0)
            .gap(5.0)
            .modal_tx(true, close)
            .child(title(p, theme))
            .child(picture(window, p, theme))
            .child(slider(p, theme))
            .child(footer(p, theme)),
    )
}
