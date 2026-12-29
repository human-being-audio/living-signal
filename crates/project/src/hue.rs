//! What color a track has.

use crate::Project;

/// The hues that are offered, in the order in which tracks get them: green, pink, yellow,
/// sky, purple, amber, cyan, lime, blue, teal and violet. Next to each other they can be
/// told apart by everybody, also by those who see fewer colors. There is no red, because
/// that means recording or over.
///
/// They are degrees around the circle of OKLCH. A song has the degrees and not one of
/// these, so any other hue is as good, and this list can change.
pub const HUES: [u16; 11] = [150, 345, 92, 238, 320, 60, 208, 122, 264, 178, 292];

/// All the way around.
pub(crate) const CIRCLE: u16 = 360;

impl Project {
    /// The hue of a track. One that nobody has given any has the one for its place.
    #[must_use]
    pub fn hue(&self, track: usize) -> u16 {
        let own = self.tracks.get(track).and_then(|track| track.hue);
        own.map_or(HUES[track % HUES.len()], |hue| hue % CIRCLE)
    }

    /// The one that the fewest tracks have, for a new one.
    pub(crate) fn free_hue(&self) -> u16 {
        let count = |hue: &&u16| {
            let tracks = 0..self.tracks.len();
            tracks.filter(|&track| self.hue(track) == **hue).count()
        };
        HUES.iter().min_by_key(count).copied().unwrap_or(HUES[0])
    }

    /// Have every track keep the hue that it shows, because places are about to change.
    pub(crate) fn settle_hues(&mut self) {
        for track in 0..self.tracks.len() {
            if self.tracks[track].hue.is_none() {
                let hue = self.hue(track);
                self.tracks[track].hue = Some(hue);
            }
        }
    }
}
