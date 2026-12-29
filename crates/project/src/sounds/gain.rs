//! Preserve a cut's clock when the musician changes its level.

use model::ClipGain;

use crate::Mix;

/// Linear sample multiplier. Compute this during preparation, once per
/// reading. Fades and crossfades use a separate envelope.
#[must_use]
pub fn sound_level(gain: ClipGain) -> f32 {
    if gain == ClipGain::UNITY {
        return 1.0;
    }
    Mix {
        volume: gain.decibels(),
        ..Mix::default()
    }
    .gains()[0]
}
