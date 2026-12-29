//! A song that has everything in it, and what it sounded like when that was written down.
//! This is here to notice a change that nobody meant.
//!
//! The song, a take of it that was never captured, and the frozen sound are in
//! `crates/project/tests/songs`. If one of these tests fails, look for what has changed. A
//! new sound may only take the place of the old one if somebody wanted it, and says why.

mod by_hand;
mod controls;
mod files;
mod heard;
mod lines;
mod mixer;
mod saved;
mod slices;
mod stretch;
mod synth;

use headless::Which;
use heard::Band;
use project::Project;

fn song() -> Project {
    let text = include_str!("../../../project/tests/songs/4-all.json");
    Project::from_text(text).expect("it opens")
}

/// The song with a take of it, as the recovery record has it.
fn take() -> Project {
    let record = include_str!("../../../project/tests/songs/4-take.kept");
    let record: serde_json::Value = serde_json::from_str(record).expect("a record");
    Project::from_text(&record["take"].to_string()).expect("it opens")
}

/// Everything that is frozen for one sample rate, of the song and of the take. Each part
/// begins with a line that says what it is and which tracks it has.
fn everything(song: &Project, take: &Project, rate: u32) -> String {
    let band = Band::new(song, rate);
    let export = band.export();
    assert!(!export.rings_on, "it ends by itself");
    for engine in [Which::Live, Which::Reference] {
        let mix = band.mix(engine, export.run_up, export.mix.len());
        let off = heard::first_difference(&mix, &export.mix);
        assert_eq!(off, None, "where {engine:?} plays something else");
    }
    let performed = band.performed(Which::Live);
    let reference = band.performed(Which::Reference);
    let off = heard::first_difference(&performed, &reference);
    assert_eq!(off, None, "where the engines play something else");

    let taken = Band::new(take, rate).export();
    let into_the_mix = song.tracks.iter().filter(|track| track.into.is_none());
    let names: Vec<_> = into_the_mix.map(|track| track.name.as_str()).collect();
    [
        format!(
            "export from {} frames before the first beat: mix {}\n",
            export.run_up,
            names.join(" ")
        ),
        heard::exported(&export, rate),
        "performance: mix\n".to_owned(),
        heard::lines(&[&performed], rate),
        format!(
            "take from {} frames before the first beat: mix\n",
            taken.run_up
        ),
        heard::lines(&[&taken.mix], rate),
    ]
    .concat()
}

/// It is the same if it was saved by this program and opened again.
#[track_caller]
fn assert_sounds_as_it_did(rate: u32, frozen: &str) {
    let (song, take) = (song(), take());
    assert_same(&everything(&song, &take, rate), rate, frozen);
    let [song, take] = [song, take].map(|old| saved::again(&old));
    assert_same(&everything(&song, &take, rate), rate, frozen);
}

/// Says where the first difference is, and on which tracks.
#[track_caller]
fn assert_same(heard: &str, rate: u32, frozen: &str) {
    let mut part = "";
    for (was, is) in frozen.lines().zip(heard.lines()) {
        if was.contains(": ") {
            part = was;
        }
        if was == is {
            continue;
        }
        let names = part.split(' ').skip_while(|name| *name != "mix");
        let numbers = was.split(' ').skip(2).zip(is.split(' ').skip(2));
        let changed = names.zip(numbers).filter(|(_, (was, is))| was != is);
        let changed: Vec<_> = changed.map(|(name, _)| name).collect();
        assert_eq!(is, was, "{changed:?} at {rate} Hz in: {part}");
    }
    assert_eq!(heard.lines().count(), frozen.lines().count(), "its length");
}

#[test]
fn everything_sounds_as_it_did_at_44_100() {
    let frozen = include_str!("../../../project/tests/songs/4-all.44100.txt");
    assert_sounds_as_it_did(44_100, frozen);
}

#[test]
fn everything_sounds_as_it_did_at_48_000() {
    let frozen = include_str!("../../../project/tests/songs/4-all.48000.txt");
    assert_sounds_as_it_did(48_000, frozen);
}

#[test]
fn everything_sounds_as_it_did_at_96_000() {
    let frozen = include_str!("../../../project/tests/songs/4-all.96000.txt");
    assert_sounds_as_it_did(96_000, frozen);
}
