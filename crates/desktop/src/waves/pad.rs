//! A small view of the actual cut, including its direction and clock.
//! The Arrangement may be scrolled away, so use the entire pad here.

use super::{Clip, Color, El, Placement, Seen, Window, beats, el, pieces};

pub(crate) fn pad(
    window: &Window,
    clip: &Clip,
    size: (f32, f32),
    colors: (Color, Color),
) -> Option<El> {
    let (width, height) = size;
    let beat = width / beats(clip.length);
    if !beat.is_finite() || beat <= 0.0 {
        return None;
    }
    let placed = Placement {
        length: clip.length,
        ..Placement::default()
    };
    let mut sounds = window.studio.sounds_in(clip);
    sounds.sort_by_key(|(cut, _)| cut.at);
    let parts = pieces(&window.studio, &sounds, clip, &placed, beat).ok()?;
    let mut waves = parts
        .iter()
        .filter_map(|piece| piece.view((&window.waves, Seen::ALL), (0.0, height), colors))
        .peekable();
    waves.peek()?;
    Some(
        el().size(width, height)
            .clip_rounded(2.0)
            .a11y_hidden()
            .children(waves),
    )
}
