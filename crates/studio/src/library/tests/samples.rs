//! Intercept reader replies so that time and thread order do not
//! decide whether a reply can still be installed.

use std::time::Duration;

use super::{Fixture, Library, done};
use crate::library::Answer;
use project::{Checked, Device, Exact, Project, Reading, Track};

fn piano(f: &Fixture) -> Project {
    let mut r = Reading::new(f.file.id, 11);
    r.to = Some(Exact::whole(387));
    let mut p = Project::default();
    p.sounds.push(f.file.clone());
    p.tracks.push(Track {
        devices: vec![Device::sampler(r)],
        ..Track::default()
    });
    p
}

fn loaded(f: &Fixture) -> Library<()> {
    let mut lib = Library::new(Checked::default());
    lib.want(&piano(f), Some(&f.song), 48_000);
    done(&mut lib);
    assert!(lib.finder(&piano(f))(f.file.id.get()).is_some());
    lib
}

fn reply(lib: &Library<()>) -> Answer<()> {
    lib.readers
        .as_ref()
        .expect("readers")
        .1
        .recv_timeout(Duration::from_secs(20))
        .expect("answer")
}

#[test]
fn a_reversed_selection_undone_before_the_worker_reports_needs_the_right_ticket() {
    let f = Fixture::new(96_000, 1000, 21);
    let mut lib = loaded(&f);
    let mut p = piano(&f);
    lib.want(&p, Some(&f.song), 48_000);
    let Answer::Sample(ticket, first) = reply(&lib) else {
        panic!("no preparation")
    };
    assert!(first.is_some());
    assert_eq!(lib.on_their_way(), 1);
    assert!(lib.is_reading());
    p.tracks[0].devices[0].reading.as_mut().unwrap().backwards = true;
    lib.want(&p, Some(&f.song), 48_000);
    let Answer::Sample(other, second) = reply(&lib) else {
        panic!("second preparation")
    };
    assert!(second.is_some());
    p.tracks[0].devices[0].reading.as_mut().unwrap().backwards = false;
    lib.want(&p, Some(&f.song), 48_000);
    assert!(ticket.upgrade().is_none());
    assert!(other.upgrade().is_none());
    assert!(!lib.samples.receive(&ticket, first));
    assert!(!lib.samples.receive(&other, second));
    assert_eq!(lib.on_their_way(), 1);
    done(&mut lib);
    let wanted = headless::sampler::requests(&p, &lib.finder(&p)).unwrap();
    let request = wanted.values().next().unwrap();
    assert!(lib.sample(request).is_some());
    // A pitch change does not start a second read.
    p.tracks[0].devices[0]
        .settings
        .insert("tune".into(), (-200).into());
    lib.want(&p, Some(&f.song), 48_000);
    assert_eq!(lib.on_their_way(), 0);
    assert!(lib.sample(request).is_some());
    lib.want(&Project::default(), None, 48_000);
    assert!(lib.sample(request).is_none());
}

#[test]
fn one_failure_settles_and_a_retry_is_explicit() {
    let f = Fixture::new(48_000, 2048, 32);
    let mut lib = loaded(&f);
    let p = piano(&f);
    lib.want(&p, Some(&f.song), 48_000);
    let Answer::Sample(ticket, _) = reply(&lib) else {
        panic!("no preparation")
    };
    assert!(lib.samples.receive(&ticket, None));
    lib.want(&p, Some(&f.song), 48_000);
    assert_eq!(lib.on_their_way(), 0);
    lib.look_again();
    lib.want(&p, Some(&f.song), 48_000);
    assert_eq!(lib.on_their_way(), 1);
    done(&mut lib);
    let wanted = headless::sampler::requests(&p, &lib.finder(&p)).unwrap();
    assert!(lib.sample(wanted.values().next().unwrap()).is_some());
}
