//! The anchor editor works in the original file's coordinates.
//! Keeping the raw view separate makes changing an anchor a cheap overlay.

use super::{Band, Color, El, Piece, Seen, Source, Window};

pub(crate) fn recording(
    window: &Window,
    file: &project::Sound,
    original: &sound::Sound,
    interval: [i64; 2],
    (width, height): (f32, f32),
    colors: (Color, Color),
) -> Option<El> {
    Piece {
        x: [0.0, width],
        frames: interval,
        source: Source::new(original, None).with(Some(file)),
        band: Band::Full,
    }
    .view((&window.waves, Seen::ALL), (0.0, height), colors)
}
