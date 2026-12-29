//! What should be heard in a few places, worked out from the song file and the formula of
//! its files. The frozen numbers are not the only witness.
//!
//! The song goes at 120 beats in a minute until beat 24, so a beat has half as many frames
//! as a second. The two tracks here have no devices and go straight into the mix.

use std::ops::Range;

use headless::{Export, Frame};
use model::{NoteEvent, Performance};
use project::Project;
use timing::Occurrence;

use crate::{files::frame, heard::Band, song, take};

/// The stems, by their place in an export.
const TAKES: usize = 0;
const CUTS: usize = 1;
const SPARE: usize = 5;
/// By its place in the song. It goes into a group, so it is no stem.
const BASS: usize = 3;

/// 120 dB below the loudest. The program rounds a gain, a ramp and their product to 32
/// bits, and what is here is worked out in 64. One frame of shift in a ramp is several
/// hundred times as much.
const NEXT_TO_NOTHING: f64 = 1e-6;

/// The tracks of a song, each by itself.
struct Stems {
    rate: u32,
    file: Export,
}

impl Stems {
    fn new(song: &Project, rate: u32) -> Self {
        let file = Band::new(song, rate).export();
        Self { rate, file }
    }

    /// One of them, from a beat on.
    fn from(&self, track: usize, beat: u32) -> &[Frame] {
        let first = self.file.run_up + beat * self.rate / 2;
        &self.file.stems[track][first as usize..]
    }
}

/// Exactly what the file has, on every one of these frames.
#[track_caller]
fn assert_same(heard: &[Frame], from: Range<u32>, expected: impl Fn(u32) -> Frame) {
    for at in from {
        let (is, should_be) = (heard[at as usize], expected(at));
        assert_eq!(is, should_be, "frame {at}");
    }
}

#[track_caller]
fn assert_near(heard: &[Frame], from: Range<u32>, expected: impl Fn(u32) -> [f64; 2]) {
    for at in from {
        let (is, should_be) = (heard[at as usize].map(f64::from), expected(at));
        let off = (is[0] - should_be[0])
            .abs()
            .max((is[1] - should_be[1]).abs());
        assert!(
            off < NEXT_TO_NOTHING,
            "frame {at} is {is:?} and should be {should_be:?}"
        );
    }
}

/// How far a fade of so many frames is up after some of them. Both ends count.
fn up(after: u32, frames: u32) -> f64 {
    (f64::from(after) / f64::from(frames - 1)).min(1.0)
}

/// 10 to the power of −6/20 and of 3.5/20.
const SIX_DECIBELS_DOWN: f64 = 0.501_187_233_627_272_2;
const THREE_AND_A_HALF_UP: f64 = 1.496_235_656_094_433_4;

/// "Two cuts" on beat 8. The first begins a third of a beat later, a fifth of a beat into
/// the sound, and ends after half a beat. The other begins on the next beat, 20 dB down,
/// and is as long.
#[test]
fn a_cut_begins_and_ends_where_it_says() {
    let stems = Stems::new(&song(), 48_000);
    let heard = stems.from(CUTS, 8);
    assert_same(heard, 0..8_000, |_| [0.0; 2]);
    // It is cut into, so it comes in over 64 frames, and goes in the same way.
    assert_same(heard, 8_064..20_000, |at| {
        frame("Sand", 1_234 + 4_800 + at - 8_000)
    });
    assert_same(heard, 20_064..24_000, |_| [0.0; 2]);
    assert_same(heard, 24_000..36_000, |at| {
        frame("Sand", 777 + at - 24_000).map(|side| side * 0.1)
    });
}

/// "Backwards" on beat 10 has 20,000 frames from 19 + 7 on, the last one first.
#[test]
fn a_sound_runs_backwards_from_its_last_frame() {
    let stems = Stems::new(&song(), 48_000);
    let heard = stems.from(CUTS, 10);
    assert_same(heard, 0..20_000, |at| frame("Sand", 26 + 19_999 - at));
    assert_same(heard, 20_000..48_000, |_| [0.0; 2]);
}

/// "Slow and backwards" on beat 17 is at half speed. Its file has twice as many frames in
/// a second as the song, so each frame of the song is one of the file. It says at 48 kHz
/// that it has 30,001 frames from the third on, which is from 6 to 60,008 in the file.
#[test]
fn half_speed_reads_every_frame_of_a_file_with_twice_the_rate() {
    let stems = Stems::new(&song(), 48_000);
    let heard = stems.from(CUTS, 17);
    assert_same(heard, 0..48_000, |at| frame("Glass", 60_007 - at));
}

/// "Long" on beat 22 begins on frame 5. It is split on beat 24, which must not be heard,
/// and the song gets slower from there on, which has nothing to do with the sound.
#[test]
fn a_split_sound_goes_on_as_if_it_were_whole() {
    let stems = Stems::new(&song(), 96_000);
    let heard = stems.from(CUTS, 22);
    assert_same(heard, 0..200_000, |at| frame("Glass", 5 + at));
}

/// A fade is as long as it says, to the nearest frame of what is played. It doesn't matter
/// where it is in the file, which way that is read, and how fast.
///
/// - "Fades one way" on beat 0 has 1,001 and 2,001 frames of 48,000 in a second. At 44,100
///   these are 919.67 and 1,838.42, so 920 and 1,838. Its first frame there is 1,002.76, so
///   1,003, and it ends at 37,755.51, so 37,756. That makes 36,753.
/// - "Backwards one way" on beat 2 has 1,002 and 2,008 frames of 44,100. They become 1,090.61
///   and 2,185.58 at 48,000, and 2,181.22 and 4,371.16 at 96,000. It goes from 1,091.70 to
///   44,631.29 at 48,000, which makes 43,539.
#[test]
fn a_fade_is_as_long_as_it_says() {
    for (rate, sounds) in [
        (44_100, [(0, 36_753, 920, 1_838), (2, 40_002, 1_002, 2_008)]),
        (
            48_000,
            [(0, 40_003, 1_001, 2_001), (2, 43_539, 1_091, 2_186)],
        ),
        (
            96_000,
            [(0, 80_006, 2_002, 4_002), (2, 87_080, 2_181, 4_371)],
        ),
    ] {
        let stems = Stems::new(&song(), rate);
        for (beat, all, fade_in, fade_out) in sounds {
            fades(stems.from(CUTS, beat), 0, all, [fade_in, fade_out]);
        }
    }
}

/// The same at another speed.
///
/// - "Fades the other way" on beat 4 has 55,129 frames of its file at 3/2, which are 36,753
///   at 44,100 with the last one begun. It is 21 frames of 48,000 further in, so 19 here, and
///   36,734 are left. Its fades have 1,004 and 2,001 of 48,000, so 922.42 and 1,838.42.
/// - "Backwards the other way" on beat 6 has 27,573 frames at 3/4, so 40,016 at 48,000. It is
///   333 frames of 44,100 further in, which are 362, and 39,654 are left. Its fades have 1,021
///   and 2,002 of 44,100, so 1,111.29 and 2,179.05. At 96,000 they have 2,222.59 and 4,358.10.
///
/// The filter that changes the speed hears silence around the sound. At 3/4 it reaches over
/// 96 frames of the file, which are 279 at 96,000 frames. So the first and last 300 are left
/// out. The rest of a ramp is enough: with one frame more or less it is off by up to 0.0005.
#[test]
fn a_fade_at_another_speed_is_as_long_as_it_says() {
    for (rate, beat, all, fade_in, fade_out) in [
        (44_100, 4, 36_734, 922, 1_838),
        (48_000, 6, 39_654, 1_111, 2_179),
        (96_000, 6, 79_306, 2_223, 4_358),
    ] {
        let stems = Stems::new(&song(), rate);
        fades(stems.from(CUTS, beat), 300, all, [fade_in, fade_out]);
    }
}

/// The file is the same all the way, so nothing but the fades is heard.
#[track_caller]
fn fades(heard: &[Frame], edge: u32, all: u32, [fade_in, fade_out]: [u32; 2]) {
    assert_near(heard, edge..all - edge, |at| {
        let level = up(at, fade_in) * up(all - 1 - at, fade_out);
        [0.5 * level, -0.25 * level]
    });
    assert_same(heard, all..all + 100, |_| [0.0; 2]);
}

/// "Dust" on beat 0 begins on frame 13 + 5 of its file, 6 dB down, and is up after 1,001
/// frames. "Reel" follows on beat 2, and is heard alone once the crossfade is over. At its
/// own 44,100 frames it begins at 10.11, so on 10, and ends at 43,194.11. The crossfade has
/// 9,601 frames of 48,000, so 8,820.92, and the fade out 3,001, so 2,757.17.
#[test]
fn both_sides_of_a_join_have_their_own_gain() {
    let stems = Stems::new(&song(), 48_000);
    let heard = stems.from(TAKES, 0);
    assert_near(heard, 0..48_000, |at| {
        frame("Sand", 18 + at).map(|side| f64::from(side) * SIX_DECIBELS_DOWN * up(at, 1_001))
    });
    let stems = Stems::new(&song(), 44_100);
    let heard = stems.from(TAKES, 2);
    let all = 43_194 - 10;
    assert_near(heard, 8_821..all, |at| {
        let level = THREE_AND_A_HALF_UP * up(all - 1 - at, 2_757);
        frame("Tape", 10 + at).map(|side| f64::from(side) * level)
    });
}

/// "Same" and "Same again" meet on beat 18. The crossfade is 12,345 frames at 96,000, which
/// is 6,172.5 here, so 6,173. Both have the file's own rate.
#[test]
fn a_crossfade_plays_both_sides_at_once() {
    let stems = Stems::new(&song(), 48_000);
    let heard = stems.from(TAKES, 18);
    assert_near(heard, 0..6_173, |at| {
        let [old, new] = [49_000, 40_000].map(|first| frame("Sand", first + at).map(f64::from));
        let new_share = up(at, 6_173);
        [0, 1].map(|side| old[side] * (1.0 - new_share) + new[side] * new_share)
    });
    assert_same(heard, 6_173..48_000, |at| frame("Sand", 40_000 + at));
}

/// The bass holds key 40 from beat 2 for 7/3 beats, over a split on beat 3 that continues.
/// So it is let go at 13/3 beats, on frame 104,000, and not struck again on 72,000. The
/// bass sounds the same either way, so the frozen sound can't tell.
#[test]
fn a_split_note_is_held() {
    let song = song().song(48_000).expect("it can be played");
    let until = Occurrence::new(110_000);
    let played = Performance::new(&song).play(&song, BASS, until);
    let notes = played.expect("it fits").notes.into_iter();
    let held: Vec<_> = notes
        .filter_map(|(at, note)| match note {
            NoteEvent::On { key: 40, .. } => Some((at.get(), true)),
            NoteEvent::Off { key: 40, .. } => Some((at.get(), false)),
            _ => None,
        })
        .collect();
    assert_eq!(held, [(48_000, true), (104_000, false)]);
}

/// What was recorded in the take has the numbers of the song's own frames, and is heard from
/// the first beat of the bar in which somebody chose the input to the end of the bar in
/// which it ended. The clip that follows on beat 8 ends it with 64 frames.
#[test]
fn a_recording_that_was_never_captured_is_where_it_was_played() {
    let stems = Stems::new(&take(), 48_000);
    let heard = stems.from(TAKES, 0);
    assert_same(heard, 0..8 * 24_000 - 64, |at| frame("Recording", at));
}

/// The kick and the sound on "Spare" are muted.
#[test]
fn a_muted_track_is_silent() {
    let stems = Stems::new(&song(), 44_100);
    let heard = stems.from(SPARE, 0);
    let mut sides = heard.iter().flatten();
    assert!(sides.all(|side| side.abs() <= 0.0));
}
