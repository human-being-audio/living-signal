//! Notes inside an Arrangement clip, in placement order.

use super::ROW;
use crate::notes::beats;
use project::{Clip, Placement};
use rune::{Color, El, LineCap, Shape, canvas, canvas_with, el};
use timing::Quarters;

/// More than this in one clip are too small to tell apart.
const MOST_NOTES: usize = 200;

/// The same miniature, before a placement. It shows the saved edits,
/// not uncommitted drags. The hairline is the note cursor in clip time.
pub(crate) fn clip_overview(
    clip: &Clip,
    cursor: Quarters,
    meter: timing::Meter,
    paint: crate::theme::Paint,
    theme: &crate::theme::Theme,
) -> El {
    const W: f32 = 192.0;
    const H: f32 = 48.0;
    let beat = W / beats(clip.length).max(0.001);
    let mut grid = Shape::new();
    let gap = beat * beats(meter.beat());
    if gap >= 5.0 {
        for i in 0..=40_u8 {
            let x = (f32::from(i) * gap).round();
            if x >= W {
                break;
            }
            let bar = i % meter.beats() == 0;
            grid = grid.rect(
                [x, 4.0, 1.0, H - 8.0],
                if bar { theme.over_control } else { theme.line },
            );
        }
    }
    let line = (beats(cursor) * beat).clamp(0.0, W - 1.0);
    let notes = note_shape(clip, Quarters::ZERO, beat, W, paint.signal);
    el().w_full()
        .h(H)
        .fill(theme.well)
        .clip_rounded(5.0)
        .child(canvas(grid).absolute(8.0, 0.0).size(W, H))
        .child(canvas(notes).absolute(8.0, -4.0).size(W, H))
        .child(
            el().absolute(8.0 + line, 4.0)
                .size(1.0, H - 8.0)
                .fill(theme.text),
        )
        .a11y_hidden()
}

/// Every note of the clip as a line, over and over until the clip ends.
pub(super) fn small_notes(
    clip: project::PartRef<Clip>,
    placed: &Placement,
    beat: f32,
    width: f32,
    color: Color,
) -> El {
    let offset = placed.offset;
    canvas_with(move |_, _| note_shape(&clip, offset, beat, width, color))
        .absolute(0.0, 0.0)
        .size(width, ROW - 3.0)
        .a11y_hidden()
}

fn note_shape(clip: &Clip, offset: Quarters, beat: f32, width: f32, color: Color) -> Shape {
    let mut lines = Shape::new();
    let whole = beats(clip.length) * beat;
    if whole < 4.0 || clip.notes.is_empty() {
        return lines;
    }
    let keys = clip.notes.iter().map(|note| note.key);
    let (low, high) = (keys.clone().min().unwrap_or(0), keys.max().unwrap_or(0));
    let thick = if high == low { 6.0 } else { 2.0 };
    let (top, room) = (17.0, ROW - 25.0);
    let mut left = MOST_NOTES;
    let mut draw = |origin: f32, (start, end, y): (f32, f32, f32)| {
        let from = (origin + start).max(0.0);
        let to = (origin + end - 0.5).min(width);
        if from < to {
            // Keep each note inline. A dense song can show thousands per frame.
            lines =
                std::mem::take(&mut lines).segment([from, y], [to, y], thick, LineCap::Butt, color);
            left -= 1;
        }
        left == 0
    };
    // A placement may start part way through a clip. Keep the notes that can
    // show on later passes, even if they were cut off on the first.
    let mut origin = -beats(offset) * beat;
    let mut repeat = Vec::new();
    for note in &clip.notes {
        let at = beats(note.at);
        let (start, end) = (at * beat, (at + beats(note.length)) * beat);
        if end - 0.5 <= start {
            continue;
        }
        // A drum has one key, and is in the middle.
        let up = if high == low {
            0.5
        } else {
            f32::from(note.key - low) / f32::from(high - low)
        };
        let line = (start, end, top + (1.0 - up) * room);
        if draw(origin, line) {
            return lines;
        }
        if origin + whole < width && repeat.len() < MOST_NOTES {
            repeat.push(line);
        }
    }
    // Every full pass that can be drawn uses at least one of the 200 lines.
    for _ in 0..MOST_NOTES {
        origin += whole;
        if repeat.is_empty() || origin >= width || repeat.iter().any(|&line| draw(origin, line)) {
            break;
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use project::Note;

    use super::*;

    fn clip(count: u32) -> Clip {
        let note = |at| Note {
            at: Quarters::whole(at),
            length: Quarters::whole(1),
            ..Note::default()
        };
        Clip {
            length: Quarters::whole(count),
            notes: (0..count).map(note).collect(),
            ..Clip::default()
        }
    }

    #[test]
    fn a_cropped_pair_is_two_inline_segments_with_flat_ends() {
        let mut pair = clip(2);
        pair.notes[0].key = 36;
        pair.notes[1].key = 48;
        let offset = Quarters::new(1, 2).unwrap();
        let shape = note_shape(&pair, offset, 8.0, 9.0, Color::WHITE);
        let expected = Shape::new()
            .segment([0.0, 40.0], [3.5, 40.0], 2.0, LineCap::Butt, Color::WHITE)
            .segment([4.0, 17.0], [9.0, 17.0], 2.0, LineCap::Butt, Color::WHITE);
        assert_eq!(shape, expected);
    }

    #[test]
    fn only_two_hundred_notes_are_drawn_even_in_one_pass() {
        let full = note_shape(&clip(240), Quarters::ZERO, 4.0, 960.0, Color::WHITE);
        let repeated = note_shape(&clip(120), Quarters::ZERO, 4.0, 960.0, Color::WHITE);
        let expected = (0..200_u16).fold(Shape::new(), |shape, i| {
            let left = f32::from(i) * 4.0;
            shape.segment(
                [left, 28.5],
                [left + 3.5, 28.5],
                6.0,
                LineCap::Butt,
                Color::WHITE,
            )
        });
        assert_eq!(full, expected);
        assert_eq!(repeated, expected);
    }

    #[test]
    fn pitches_span_the_row_while_one_key_stays_centred() {
        let mut pair = clip(2);
        pair.notes[0].key = 36;
        pair.notes[1].key = 48;
        let lines = note_shape(&pair, Quarters::ZERO, 4.0, 8.0, Color::WHITE);
        let expected = Shape::new()
            .segment([0.0, 40.0], [3.5, 40.0], 2.0, LineCap::Butt, Color::WHITE)
            .segment([4.0, 17.0], [7.5, 17.0], 2.0, LineCap::Butt, Color::WHITE);
        assert_eq!(lines, expected);
    }

    #[test]
    fn clipping_the_start_leaves_room_for_later_notes() {
        let end = note_shape(&clip(240), Quarters::whole(239), 4.0, 8.0, Color::WHITE);
        let expected = Shape::new()
            .segment([0.0, 28.5], [3.5, 28.5], 6.0, LineCap::Butt, Color::WHITE)
            .segment([4.0, 28.5], [7.5, 28.5], 6.0, LineCap::Butt, Color::WHITE);
        assert_eq!(end, expected);
        let mut short = clip(2);
        short.notes.truncate(1);
        let next = note_shape(&short, Quarters::whole(1), 4.0, 8.0, Color::WHITE);
        let expected =
            Shape::new().segment([4.0, 28.5], [7.5, 28.5], 6.0, LineCap::Butt, Color::WHITE);
        assert_eq!(next, expected);
        short.notes[0].length = Quarters::new(1, 8).unwrap();
        assert!(note_shape(&short, Quarters::ZERO, 4.0, 65_536.0, Color::WHITE).is_empty());
    }
}
