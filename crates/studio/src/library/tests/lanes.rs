//! A pass on screen can be promoted to playback while it is
//! being read, or abandoned before the reader replies.

use super::{Checked, Fixture, Instant, Library, Reading};
use std::time::Duration;

#[test]
fn seeing_an_unused_source_does_not_change_the_running_graph() {
    let f = Fixture::new(48_000, 12_000, 17);
    let mut lib = Library::<()>::new(Checked::default());
    let mut song = f.project();
    song.clips.pop();
    lib.want(&song, Some(&f.song), 48_000);
    assert_eq!(lib.on_their_way(), 0);
    let source = &f.file;
    lib.show_passes(&song, Some(&f.song), 48_000, &[source.id]);
    assert_eq!(lib.on_their_way(), 1);
    assert!(!lib.is_reading());
    let start = Instant::now();
    loop {
        let news = lib.news();
        assert!(!news.is_complete && !news.lacks_more);
        if news.previewed {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::yield_now();
    }
    assert!(matches!(lib.reading_file(source), Some(Reading::Ready(_))));
    lib.show_passes(&song, Some(&f.song), 48_000, &[]);
    assert!(lib.reading_file(source).is_none());
}

#[test]
fn a_read_in_flight_belongs_to_the_song_once_the_pass_is_picked() {
    let f = Fixture::new(44_100, 48_000, 2);
    let mut lib = Library::<()>::new(Checked::default());
    let song = f.project();
    lib.show_passes(&song, Some(&f.song), 48_000, &[f.file.id]);
    assert_eq!(lib.on_their_way(), 1);
    assert!(!lib.is_reading());
    lib.want(&song, Some(&f.song), 48_000);
    lib.show_passes(&song, Some(&f.song), 48_000, &[]);
    assert_eq!(lib.on_their_way(), 1);
    assert!(lib.is_reading());
    let start = Instant::now();
    while !lib.news().is_complete {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::yield_now();
    }
    assert!(matches!(lib.reading_file(&f.file), Some(Reading::Ready(_))));
}

#[test]
fn dismissing_a_preview_cancels_its_ticket_and_cannot_hide_a_real_failure() {
    let f = Fixture::new(48_000, 10_000, 19);
    let mut lib = Library::<()>::new(Checked::default());
    let song = f.project();
    lib.show_passes(&song, Some(&f.song), 48_000, &[f.file.id]);
    lib.show_passes(&song, Some(&f.song), 48_000, &[]);
    assert_eq!(lib.on_their_way(), 0);
    assert!(lib.reading_file(&f.file).is_none());
    std::fs::write(&f.path, b"gone").unwrap();
    lib.want(&song, Some(&f.song), 48_000);
    let start = Instant::now();
    while !lib.news().lacks_more {
        assert!(start.elapsed() < Duration::from_secs(10));
        std::thread::yield_now();
    }
    assert!(matches!(
        lib.reading_file(&f.file),
        Some(Reading::Missing(_))
    ));
}
