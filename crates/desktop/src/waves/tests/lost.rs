//! How much of a clip was lost is counted in time, not in what is drawn of it. At 120 BPM a
//! beat has 24,000 frames, and 480 frames are 10 ms.

use std::{
    fs,
    time::{Duration, Instant},
};

use project::{Crossfade, Exact, Gap, Id, Onto, Reading, Track};
use studio::Command;

use super::{super::gaps::lost, *};

fn wait(studio: &mut Studio) {
    let began = Instant::now();
    while studio.reads() > 0 || studio.is_unsaved() {
        assert!(began.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(2));
        studio.look();
    }
}

/// A song with a sound of one beat that has lost something, opened from its file.
fn torn(tempos: Vec<TempoPoint>, gaps: &[Gap]) -> (Studio, Id) {
    let project = Project {
        tempos,
        tracks: vec![Track::default()].into(),
        ..Project::default()
    };
    let mut studio = Studio::new(project, Box::new(Rehearsal::default()));
    let folder = std::env::temp_dir().join(format!("waves-lost-{}", Id::new()));
    fs::create_dir(&folder).expect("a folder");
    let (path, song) = (folder.join("Vocal.wav"), folder.join("Jam.song"));
    let sound = vec![[0.5; 2]; 24_000];
    fs::write(&path, sound::write(48_000, &sound)).expect("a sound");
    let at = Quarters::ZERO;
    let onto = Onto::At { track: 0, at };
    studio.act(Command::AddSound { path, onto });
    while studio.reads() > 0 {
        std::thread::sleep(Duration::from_millis(2));
        studio.look();
    }
    studio.act(Command::SaveAs(song.clone()));
    wait(&mut studio);
    let mut project = studio.project().clone();
    assert_eq!(project.sounds.len(), 1);
    project.sounds[0].lost = gaps.into();
    fs::write(&song, project.to_text()).expect("a song");
    let mut studio = Studio::new(Project::default(), Box::new(Rehearsal::default()));
    studio.act(Command::Open(song));
    wait(&mut studio);
    fs::remove_dir_all(folder).expect("its own folder");
    let sounds = &studio.project().sounds;
    assert_eq!(sounds[0].lost, gaps);
    let id = sounds[0].id;
    (studio, id)
}

fn cut(id: Id, from: u64, at: Quarters) -> project::Cut {
    project::Cut {
        at,
        reading: Reading::new(id, from),
        ..project::Cut::default()
    }
}

fn beats(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a part of a beat")
}

/// The second half fades in over 1,200 frames of the first one, which goes on under it.
fn halves(id: Id, under: u64) -> Clip {
    let half = beats(1, 2);
    let mut second = cut(id, 12_000, half);
    second.reading.fade_in = Exact::new(1_200, 48_000).expect("a time");
    second.crossfade = Some(Box::new(Crossfade {
        reading: Reading::new(id, under),
        before: half,
        unknown: project::Settings::new(),
    }));
    let mut clip = clip(Quarters::whole(1));
    clip.sounds = vec![cut(id, under, Quarters::ZERO), second];
    clip
}

#[test]
fn what_both_sides_of_a_crossfade_have_lost_counts_once() {
    let (studio, id) = torn(vec![], &[Gap::new(12_300, Some(480))]);
    let whole = placed(Quarters::whole(1), 0);
    let words = |clip: &Clip, placed| lost(&studio, clip, placed);
    // Both are at the same place of the recording.
    let same = halves(id, 0);
    assert_eq!(words(&same, &whole).as_deref(), Some("10 ms lost"));
    // One is 240 frames ahead, so the other half of it comes after that.
    let ahead = halves(id, 240);
    assert_eq!(words(&ahead, &whole).as_deref(), Some("15 ms lost"));
    // It goes round three times, and says it for one of them.
    let longer = placed(Quarters::whole(3), 0);
    assert_eq!(words(&same, &longer).as_deref(), Some("10 ms lost"));
    // Only the first half is placed there.
    let short = placed(beats(1, 2), 0);
    assert_eq!(words(&same, &short), None);
}

/// With changes of the tempo a wave is drawn in many small pieces, and never in more than
/// 500 of them.
#[test]
fn every_cut_counts_however_many_there_are() {
    let tempos = vec![TempoPoint {
        at: Quarters::whole(500),
        speed: Quarters::whole(90),
        ramp: false,
    }];
    let (studio, id) = torn(tempos, &[Gap::new(0, Some(480))]);
    let mut clip = clip(Quarters::whole(1));
    // Each is heard for 600 frames.
    clip.sounds = (0..40).map(|at| cut(id, 0, beats(at, 40))).collect();
    let whole = placed(Quarters::whole(1), 0);
    let words = lost(&studio, &clip, &whole);
    assert_eq!(words.as_deref(), Some("400 ms lost"));
}
