//! Two recovery records, with every song and take in them. Whatever is played from one of
//! them is the same after it is written again.

use headless::Which;
use project::Project;
use serde_json::Value;

use crate::heard::{Band, first_difference};

/// As the program writes it today, and opens it again.
pub(crate) fn again(song: &Project) -> Project {
    let text = song.to_text();
    let saved = Project::from_text(&text).expect("it opens");
    assert_eq!(saved.to_text(), text);
    saved
}

fn check(record: &str, songs: &[&str]) {
    let record: Value = serde_json::from_str(record).expect("a record");
    for name in songs {
        let old = Project::from_text(&record[name].to_string()).expect("it opens");
        let saved = again(&old);
        for rate in [44_100, 48_000, 96_000] {
            let was = Band::new(&old, rate).export();
            let is = Band::new(&saved, rate);
            for engine in [Which::Live, Which::Reference] {
                let mix = is.mix(engine, was.run_up, was.mix.len());
                let off = first_difference(&mix, &was.mix);
                assert_eq!(off, None, "{name} at {rate} from {engine:?}");
            }
            let is = is.export();
            assert_eq!(is.stems.len(), was.stems.len());
            for (is, was) in is.stems.iter().zip(&was.stems) {
                assert_eq!(first_difference(is, was), None, "{name} at {rate}");
            }
        }
    }
}

#[test]
fn a_record_with_one_take_sounds_the_same_after_it_is_saved() {
    check(
        include_str!("../../../project/tests/songs/4-take.kept"),
        &["project", "take"],
    );
}

#[test]
fn a_record_with_older_takes_sounds_the_same_after_it_is_saved() {
    check(
        include_str!("../../../project/tests/songs/4-takes.kept"),
        &["project", "before", "take"],
    );
}

#[test]
fn the_takes_before_it_sound_the_same_after_they_are_saved() {
    for take in [
        include_str!("../../../project/tests/songs/4-takes-2.take"),
        include_str!("../../../project/tests/songs/4-takes-3.take"),
    ] {
        check(take, &["before", "take"]);
    }
}
