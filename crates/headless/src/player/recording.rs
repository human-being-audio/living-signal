//! Sound that comes in from outside while the song plays.

use timing::{Occurrence, OutOfRange};

use super::Player;

impl Player {
    /// The frame of the song that is heard with a frame of sound, counted from the first
    /// that the stage played. It stays the same for as long as the song plays, whatever
    /// happens to its devices.
    ///
    /// # Errors
    /// It does not fit.
    pub fn heard_with(&self, sound: i64) -> Result<Occurrence, OutOfRange> {
        let first = self.first()?.get();
        first
            .checked_add(sound)
            .map(Occurrence::new)
            .ok_or(OutOfRange)
    }

    /// From now on, what is played along with a track is recorded. A take has it, by the
    /// number that tells the sound from all others.
    ///
    /// # Errors
    /// Where the song is does not fit.
    pub fn record(&mut self, track: usize, sound: u64) -> Result<(), OutOfRange> {
        let from = self.heard()?.max(self.from());
        let id = self.song.track_id(track);
        // A newly added track can still be waiting for its first graph.
        let nudge = self
            .now
            .entries
            .nudge(id)
            .or_else(|| self.coming.as_ref()?.part.entries.nudge(id))
            .unwrap_or_default();
        for performance in self.performances() {
            performance.record_nudged(track, sound, from, nudge);
        }
        Ok(())
    }

    /// Nothing more is recorded for a track.
    ///
    /// # Errors
    /// Where the song is does not fit.
    pub fn end_recording(&mut self, track: usize) -> Result<(), OutOfRange> {
        let to = self.heard()?.max(self.from());
        for performance in self.performances() {
            performance.end_recording(track, to);
        }
        Ok(())
    }

    /// That of the devices that are heard, and that of those on their way in.
    fn performances(&mut self) -> impl Iterator<Item = &mut model::Performance> {
        let coming = self.coming.as_mut();
        let coming = coming.map(|coming| &mut coming.part.performance);
        [&mut self.now.performance].into_iter().chain(coming)
    }
}
