//! See one piece at a time. Only the controls the musician changes
//! are applied across different cuts.

use super::{
    EDIT, El, Preview, Target, Theme, Window, apply, close,
    controls::{Field, duration},
    frames,
};
use crate::{
    shape, theme,
    transport::{self, button},
    waves,
};
use rune::{Align, HasPopup, LineCap, Shape, Side, Tx, canvas, el, row, text};

pub(super) const WIDTH: f32 = 352.0;

pub(crate) fn opener(clip: &project::Clip, theme: &Theme) -> Option<El> {
    if clip.sounds.is_empty() {
        return None;
    }
    if clip.sounds.iter().any(|cut| cut.crossfade.is_some()) {
        return Some(
            button(
                EDIT,
                &format!("Remove crossfades from {}", clip.name),
                theme,
            )
            .press_on_return()
            .help("Remove crossfades in all uses of this clip")
            .child(
                text("Remove crossfades")
                    .font(theme::label())
                    .color(theme.text),
            )
            .on_press(|window: &mut Window| {
                if let Some(open) = &window.open {
                    let edit = window.studio.project().remove_clip_crossfades(open.clip);
                    Target::Clip.commit(window, edit);
                }
            }),
        );
    }
    Some(
        button(EDIT, &format!("Edit sound of {}", clip.name), theme)
            .has_popup(HasPopup::Dialog)
            .help("Change speed and pitch, reverse or fade the sound")
            .child(text("Edit sound").font(theme::label()).color(theme.text))
            .on_press(|window: &mut Window, tx: &mut Tx| Target::Clip.show(window, tx)),
    )
}

fn toggle(
    key: &str,
    name: &str,
    value: Option<bool>,
    theme: &Theme,
    change: fn(&mut Preview),
) -> El {
    let words = match value {
        Some(true) => format!("✓ {name}"),
        Some(false) => name.to_owned(),
        None => format!("– {name}"),
    };
    let on = value == Some(true);
    let switch = button(key, name, theme)
        .checked(on)
        .press_on_return()
        .fill(if on { theme.on } else { theme.well })
        .child(text(words).font(theme::label()).color(theme.text))
        .on_press(move |window: &mut Window| {
            if let Some(p) = &mut window.sound_edits {
                p.update(change);
                p.request(&mut window.studio);
            }
        });
    if value.is_some() {
        switch
    } else {
        switch.description_static("Mixed")
    }
}

fn header(name: &str, p: &Preview, theme: &Theme) -> El {
    let n = p.sources.pieces().len();
    let mut head = row()
        .items_center()
        .w_full()
        .h(24.0)
        .gap(5.0)
        .child(
            text(name)
                .font(theme::title())
                .color(theme.text)
                .shrink()
                .truncate(),
        )
        .child(el().grow(1.0));
    if n > 1 {
        let page = |next: bool| {
            let (key, label, icon) = if next {
                ("next-sound", "Later sound", shape::later(theme.text))
            } else {
                (
                    "previous-sound",
                    "Earlier sound",
                    shape::earlier(theme.text),
                )
            };
            button(key, label, theme)
                .press_on_return()
                .w(24.0)
                .disabled(if next { p.index + 1 >= n } else { p.index == 0 })
                .child(icon)
                .on_press(move |window: &mut Window| {
                    if let Some(p) = &mut window.sound_edits {
                        p.update(|p| {
                            p.index = if next {
                                (p.index + 1).min(n - 1)
                            } else {
                                p.index.saturating_sub(1)
                            }
                        });
                        p.request(&mut window.studio);
                    }
                })
        };
        let count = format!("{} of {n}", p.index + 1);
        head = head
            .child(page(false))
            .child(text(count).font(theme::label()).color(theme.text))
            .child(page(true))
            .child(toggle("all-cuts", "All cuts", Some(p.all), theme, |p| {
                p.all = !p.all;
            }));
    }
    head
}

#[expect(clippy::cast_precision_loss, reason = "a line across a small preview")]
fn waveform(window: &Window, p: &Preview, cut: &project::Cut, height: f32, theme: &Theme) -> El {
    let paint = window.paint_of(p.piece().clip, theme);
    let view = p.values.shown;
    let area = el().size(WIDTH, height).fill(theme.well).clip_rounded(2.0);
    if let Some(problem) = p.problem() {
        return area.items_center().justify_center().child(
            text(problem)
                .w(WIDTH - 16.0)
                .wrap()
                .key("sound-problem")
                .help(problem)
                .role("status")
                .font(theme::label())
                .color(theme.text),
        );
    }
    let wave = waves::preview_file(
        window,
        cut.reading.sound,
        view,
        p.piece().follow.as_deref().map(|f| (f, p.piece().base)),
        (WIDTH, height),
        (theme.well, paint.signal),
    );
    let scale = WIDTH / (view.end - view.first).max(1) as f32;
    let left = view.fade_in as f32 * scale;
    let right = WIDTH - view.fade_out as f32 * scale;
    let bottom = height - 3.0;
    let path = format!("M0 {bottom} L{left} 4 H{right} L{WIDTH} {bottom}");
    let edge = Shape::new().stroke_svg(&path, 1.2, LineCap::Round, theme.text);
    let picture = area.child(
        el().absolute(0.0, height / 2.0)
            .size(WIDTH, 1.0)
            .fill(theme.line),
    );
    let picture = if let Some(wave) = wave {
        picture.child(wave)
    } else {
        picture.items_center().justify_center().child(
            text("Waveform unavailable")
                .color(theme.text)
                .font(theme::label()),
        )
    };
    picture
        .child(
            canvas(edge)
                .absolute(0.0, 0.0)
                .size(WIDTH, height)
                .a11y_hidden(),
        )
        .child(Field::In.handle(p, left, theme))
        .child(Field::Out.handle(p, right, theme))
}

fn switches(p: &Preview, theme: &Theme) -> El {
    row()
        .w_full()
        .items_center()
        .gap(4.0)
        .child(toggle("reverse", "Reverse", p.values.reverse, theme, |p| {
            p.settings.reverse = Some(p.values.reverse != Some(true));
        }))
        .child(
            button("no-fades", "Remove fades", theme)
                .press_on_return()
                .disabled(
                    p.values.fade_in == Some(0)
                        && p.values.fade_out == Some(0)
                        && p.values.problem.is_none(),
                )
                .child(text("Remove fades").font(theme::label()).color(theme.text))
                .on_press(|window: &mut Window| {
                    if let Some(p) = &mut window.sound_edits {
                        p.update(|p| {
                            p.settings.fade_in = Some(0);
                            p.settings.fade_out = Some(0);
                            p.invalid = [None, None];
                        });
                    }
                }),
        )
        .child(el().grow(1.0))
        .child(toggle("in-time", "ms", Some(!p.frames), theme, |p| {
            p.frames = false;
        }))
        .child(toggle("in-frames", "Frames", Some(p.frames), theme, |p| {
            p.frames = true;
        }))
}

fn on_keys(window: &mut Window, tx: &mut Tx) {
    let Some(p) = &window.sound_edits else { return };
    if !p.current(window) || p.values.changed || p.problem().is_some() {
        return;
    }
    match p.sources.on_keys(window.studio.project(), p.index) {
        Ok(selection) => crate::sampler::from_cut(window, selection, tx),
        Err(why) => window.studio.report(why.into()),
    }
}

fn footer(uses: usize, p: &Preview, theme: &Theme) -> El {
    let w = p.values.shown;
    let length = duration(frames(w.end - w.first), p.revision.rate);
    let info = if uses > 1 {
        format!("{length} · Linked in {uses} places")
    } else {
        length
    };
    let ready = p.ready();
    row()
        .w_full()
        .items_center()
        .gap(4.0)
        .child(
            text(info)
                .role("status")
                .font(theme::small())
                .color(theme.quiet)
                .shrink()
                .truncate(),
        )
        .child(el().grow(1.0))
        .child(
            button("keys-from-sound", "On keys", theme)
                .press_on_return()
                .disabled(p.values.changed || p.problem().is_some())
                .help(if p.values.changed {
                    "Apply sound edits before choosing the sample"
                } else {
                    "Play this piece on the keys of a new track"
                })
                .child(text("On keys").font(theme::label()).color(theme.text))
                .on_press(on_keys),
        )
        .child(
            button("cancel-sound", "Cancel", theme)
                .press_on_return()
                .child(text("Cancel").font(theme::label()).color(theme.text))
                .on_press(close),
        )
        .child(
            button("apply-sound", "Apply sound edits", theme)
                .press_on_return()
                .disabled(!ready)
                .fill(theme.on)
                .child(text("Apply").font(theme::label()).color(if ready {
                    theme.text
                } else {
                    theme.quiet
                }))
                .on_press(apply),
        )
}

pub(crate) fn view(window: &Window, room: f32, theme: &Theme) -> Option<El> {
    if window.sampler.is_some() {
        return None;
    }
    let p = window.sound_edits.as_ref()?;
    let project = window.studio.project();
    let piece = p.piece();
    let clip = project.clips.get(piece.clip)?;
    let cut = clip.sounds.get(piece.cut)?;
    let sound = project.sound(cut.reading.sound)?;
    let uses = window.parts.uses(u32::try_from(piece.clip).ok()?);
    // Leave both anchors and the last row reachable at 840 by 320.
    let compact = room < 352.0;
    let height = (room - if compact { 296.0 } else { 328.0 }).clamp(24.0, 56.0);
    let width = if compact { (WIDTH - 4.0) / 2.0 } else { WIDTH };
    let fades = if compact { row() } else { rune::col() }
        .w_full()
        .gap(4.0)
        .child(Field::In.control(p, width, theme))
        .child(Field::Out.control(p, width, theme));
    let side = match p.target {
        Target::Clip => Side::Top,
        Target::Arrangement => Side::Bottom,
    };
    Some(
        transport::list(
            "sound-preview",
            p.target.anchor(),
            (side, Align::Start),
            theme,
        )
        .role("dialog")
        .label("Sound edits")
        .w(WIDTH + 22.0)
        .gap(4.0)
        .modal_tx(true, close)
        .child(header(&sound.name, p, theme))
        .child(waveform(window, p, cut, height, theme))
        .child(switches(p, theme))
        .child(fades)
        .child(super::speed::control(p, theme))
        .child(super::gain::control(p, theme))
        .child(footer(uses, p, theme)),
    )
}
