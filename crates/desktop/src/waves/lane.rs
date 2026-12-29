//! The sounds of an open clip, above its notes.

use super::{LANE, is_missing, label, lost, view};
use crate::{
    Window,
    notes::{KEYS, Open, beats, head, ruled},
    shape,
    theme::{Look, Theme},
};
use project::{Clip, Placement};
use rune::{El, Shape, canvas, el, row};

/// The sounds of the clip that is open, in time with its notes. `None` if it has none.
pub(crate) fn lane(
    window: &Window,
    open: &Open,
    clip: &Clip,
    room: f32,
    theme: &Theme,
) -> Option<El> {
    if clip.sounds.is_empty() {
        return None;
    }
    let enlarged =
        theme.look != Look::Original && clip.notes.is_empty() && !window.writing_first_clip();
    let height = if enlarged {
        (room - 240.).clamp(LANE, 132.)
    } else {
        LANE
    };
    // It isn't anywhere yet, so it goes as fast as the song does at first.
    let whole = Placement {
        length: clip.length,
        ..Placement::default()
    };
    let (width, meter) = (beats(clip.length) * open.beat, window.clip_meter());
    let field = if enlarged {
        scale(width, height, theme)
    } else {
        Shape::new()
    };
    let lines = canvas(ruled(field, (width, height), meter, open.beat, theme));
    let lines = lines.absolute(0.0, 0.0).size(width, height).a11y_hidden();
    let paint = window.paint_of(open.clip, theme);
    let wave = view(
        window,
        clip,
        &whole,
        open.beat,
        (2.0, height - 4.0),
        (theme.ground, paint.signal),
    );
    let lost = lost(&window.studio, clip, &whole);
    let project = window.studio.project();
    let is_missing = is_missing(&window.studio, clip);
    let missing = is_missing.then(|| shape::broken((width, height - 1.0), 1.0, theme.quiet));
    let paper = el()
        .key("sound-of-clip")
        .focusable(true)
        .on_secondary_press(sound_actions)
        .role("img")
        .label(label(project, clip, is_missing, lost.as_deref()))
        .size(width, height)
        .child(lines)
        .children(wave)
        .children(missing)
        .child(head(open, height, theme));
    let lane = row()
        .sticky_top(crate::notes::ruler::HEIGHT)
        .h(height)
        .fill(theme.ground)
        .border_sides([0.0, 0.0, 1.0, 0.0], theme.line)
        .child(
            el().size(KEYS, height)
                .sticky_left(0.0)
                .fill(theme.ground)
                .children(
                    enlarged
                        .then(|| crate::glyph::sound(paint.drawn).absolute(14., height / 2. - 8.)),
                ),
        )
        .child(paper);
    Some(lane)
}

fn scale(w: f32, h: f32, t: &Theme) -> Shape {
    let mut lines = Shape::new().rect([0., 0., w, h], t.well);
    let middle = h / 2.;
    let line = t.quiet.alpha(0.20);
    if t.look == Look::Relay {
        for i in 1..8_u8 {
            let y = (h * f32::from(i) / 8.).round();
            lines = lines.rect([0., y, w, 1.], t.line);
        }
    } else if t.look == Look::Orbit {
        lines = lines.rect([0., h / 4., w, middle], t.control.alpha(0.26));
    } else {
        lines = lines
            .rect([0., 2., w, 1.], line)
            .rect([0., h - 3., w, 1.], line);
    }
    lines.rect([0., middle.floor(), w, 1.], line)
}

fn sound_actions(w: &mut Window, at: rune::PointerPress, tx: &mut rune::Tx) {
    use crate::sound_edits::Target;
    let Some(open) = &w.open else {
        return;
    };
    let clip = &w.studio.project().clips[open.clip];
    let mut p = crate::context::Popup::new(&clip.name, "sound-of-clip");
    if clip.sounds.iter().all(|c| c.crossfade.is_none()) {
        p.add("Edit sound…", |w, tx| Target::Clip.show(w, tx));
        p.add("Reverse", |w, _| Target::Clip.reverse(w));
    }
    p.add("Beat anchors…", |w, tx| {
        crate::anchors::open(w, Target::Clip, tx);
    });
    p.open(w, at, tx);
}
