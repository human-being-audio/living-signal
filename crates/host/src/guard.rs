/// One frame of sound: left, then right.
pub type Frame = [f32; 2];

/// What the guard had to change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caught {
    /// Samples louder than the sound card can play.
    pub over: u32,
    /// Samples that were not numbers.
    pub nonsense: u32,
}

/// The last thing before the sound card. It protects ears and speakers, and
/// leaves every normal sample exactly as it was.
pub fn guard(frames: &mut [Frame]) -> Caught {
    let mut caught = Caught::default();
    for sample in frames.iter_mut().flatten() {
        if !sample.is_finite() {
            *sample = 0.0;
            caught.nonsense += 1;
        } else if sample.abs() > 1.0 {
            *sample = sample.clamp(-1.0, 1.0);
            caught.over += 1;
        }
    }
    caught
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_sound_passes_untouched() {
        let sound = [[0.0, 1.0], [-1.0, 0.999], [-1e-30, 0.0]];
        let mut heard = sound;
        assert_eq!(guard(&mut heard), Caught::default());
        assert_eq!(
            heard.map(|frame| frame.map(f32::to_bits)),
            sound.map(|frame| frame.map(f32::to_bits))
        );
    }

    #[test]
    fn nonsense_becomes_silence_and_loud_becomes_full_scale() {
        let mut heard = [
            [f32::NAN, f32::INFINITY],
            [f32::NEG_INFINITY, 5.0],
            [-1.001, 0.5],
        ];
        assert_eq!(
            guard(&mut heard),
            Caught {
                over: 2,
                nonsense: 3
            }
        );
        assert_eq!(heard, [[0.0, 0.0], [0.0, 1.0], [-1.0, 0.5]]);
    }
}
