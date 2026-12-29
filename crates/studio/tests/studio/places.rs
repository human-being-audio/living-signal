//! Where a song starts, and what it repeats.

use project::{Edit, Region};
use studio::{Command, Gesture, Mark, Studio, place};

use crate::{common::q, studio, wait};

#[test]
fn a_song_plays_from_wherever_it_is_told_to() {
    let (mut studio, room) = studio();
    assert_eq!(studio.position(), q(0, 1));
    studio.act(Command::StartAt(q(32, 1)));
    assert!(!studio.is_playing());
    assert_eq!(studio.position(), q(32, 1));
    studio.act(Command::Play);
    wait(&mut studio, &room, 480);
    assert_eq!(studio.position(), q(32, 1), "it isn't heard yet");
    // A bar, and what the devices hold back.
    wait(&mut studio, &room, 96_000 + 7_200);
    assert_eq!(place(studio.position(), studio.meters()), "10.1.1");
    // Moving the start leaves a song that is playing alone.
    studio.act(Command::StartAt(q(4, 1)));
    wait(&mut studio, &room, 480);
    assert_eq!(place(studio.position(), studio.meters()), "10.1.1");
    let scene = Command::Perform(Gesture::LaunchScene(0));
    studio.act(scene);
    wait(&mut studio, &room, 2 * 96_000);
    // Playing from somewhere else keeps what was played until then.
    studio.act(Command::PlayFrom(q(8, 1)));
    wait(&mut studio, &room, 9_600);
    assert_eq!(place(studio.position(), studio.meters()), "3.1.1");
    assert!(studio.can_capture());
    studio.act(Command::Capture);
    let drums = &studio.project().tracks[0].placements;
    assert!(
        drums.iter().any(|placed| placed.at == q(40, 1)),
        "{drums:?}"
    );
    studio.act(Command::Stop);
    assert_eq!(studio.position(), q(8, 1));
    studio.act(Command::StartAt(q(-3, 1)));
    assert_eq!(studio.position(), q(0, 1));
}

#[test]
fn a_scene_starts_a_stopped_song_where_it_is_told_to() {
    let (mut studio, room) = studio();
    studio.act(Command::StartAt(q(32, 1)));
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    wait(&mut studio, &room, 9_600);
    let on = studio.now().unwrap().tracks[0];
    assert_eq!((on.since, on.row, on.next), (Some(q(32, 1)), Some(0), None));
}

/// Beats 4 to 8 repeat. A beat is 24,000 frames, and is heard 6,207 late.
#[test]
fn a_loop_is_performed_and_its_last_whole_pass_is_captured() {
    let (mut studio, room) = studio();
    let region = |at, on| {
        let (at, length) = (q(at, 1), q(4, 1));
        Command::Edit(Edit::Loop(Region { at, length, on }))
    };
    studio.act(region(4, true));
    assert_eq!(studio.undo_name(), Some("Loop"));
    studio.act(Command::Play);
    let beats = |studio: &mut Studio, beats: usize| wait(studio, &room, beats * 24_000);
    beats(&mut studio, 10);
    assert_eq!(
        place(studio.position(), studio.meters()),
        "2.2.3",
        "it came back"
    );
    // The next bar that is played is the first of the loop again.
    let first = Mark::Queued {
        at: q(4, 1),
        held: false,
    };
    assert_eq!(studio.now().unwrap().lands[0], Some(q(4, 1)));
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    wait(&mut studio, &room, 480);
    assert_eq!(studio.mark(0, 0), first);
    beats(&mut studio, 4);
    assert_eq!(studio.mark(0, 0), Mark::Playing);
    let progress = studio.progress(0).unwrap();
    assert!((0.4..0.5).contains(&progress), "{progress}");

    // One more pass begins before anyone asks to keep the last.
    beats(&mut studio, 4);
    let before = studio.project().clone();
    studio.act(Command::Capture);
    wait(&mut studio, &room, 960);
    let drums = &studio.project().tracks[0].placements;
    let placed: Vec<_> = drums.iter().map(|on| (on.clip, on.at, on.length)).collect();
    let expected = [(0, 0, 4), (2, 4, 4), (0, 8, 248)];
    assert_eq!(
        placed,
        expected.map(|(clip, at, length)| (clip, q(at, 1), q(length, 1)))
    );
    studio.act(Command::Undo);
    assert_eq!(studio.project(), &before);
    assert_eq!(studio.problem(), None);
}

/// A beat is 24,000 frames, and is heard 6,207 late.
#[test]
fn a_loop_is_pulled_and_switched_while_the_song_plays() {
    let (mut studio, room) = studio();
    let region = |at, length, on| {
        let (at, length) = (q(at, 1), q(length, 1));
        Command::Edit(Edit::Loop(Region { at, length, on }))
    };
    let after = |studio: &mut Studio, beats: usize| {
        wait(studio, &room, beats * 24_000);
        studio.position().whole_steps(q(1, 1)).unwrap()
    };
    studio.act(Command::Play);
    assert_eq!(after(&mut studio, 3), 2);
    studio.act(region(1, 4, true));
    // Beat 5 is beat 1 again.
    assert_eq!(after(&mut studio, 3), 1);
    // Pulling its end further out while it plays.
    studio.act(region(1, 6, true));
    assert_eq!(after(&mut studio, 5), 6);
    assert_eq!(after(&mut studio, 1), 1);
    // Switched off, it goes on past the end.
    studio.act(region(1, 6, false));
    assert_eq!(after(&mut studio, 8), 9);
    // A loop that is behind already is for the next time.
    studio.act(region(0, 4, true));
    assert_eq!(after(&mut studio, 3), 12);
    assert_eq!(studio.problem(), None);
    for _ in 0..5 {
        studio.act(Command::Undo);
    }
    assert_eq!(studio.undo_name(), None);
}

#[test]
fn the_clip_cursor_wraps_the_same_large_fractions_as_the_player() {
    use project::{Project, Row, Slot};
    use studio::{Buffer, Rehearsal, Venue};
    use timing::Quarters;

    const D: i128 = (1 << 65) + 1;
    let song = crate::common::jam();
    let mut clip = song.clips[0].clone();
    clip.notes.truncate(1);
    clip.length = Quarters::from_ratio(D + 1, D).unwrap();
    let mut track = song.tracks[0].clone();
    track.placements[0].offset = Quarters::from_ratio(D - 1, 2 * D).unwrap();
    let song = Project {
        clips: vec![clip].into(),
        tracks: vec![track].into(),
        scenes: vec![Row {
            slots: vec![Slot::Clip(0)],
            ..Row::default()
        }]
        .into(),
        ..Project::default()
    };
    let loaded = Project::from_text(&song.to_text()).unwrap();
    for buffer in Buffer::ALL {
        let mut room = Rehearsal::default();
        room.set_buffer(buffer);
        let mut studio = Studio::new(loaded.clone(), Box::new(room.clone()));
        studio.act(Command::Play);
        // Both waits are a whole number of blocks at every size. Allow
        // one block for the position report at 24,000 frames per beat.
        wait(&mut studio, &room, 6_144);
        assert_eq!(studio.problem(), None);
        let before = studio.inside(0).expect("the first turn");
        assert!((0.70..0.80).contains(&before), "{before}");
        wait(&mut studio, &room, 12_288);
        let after = studio.inside(0).expect("the next turn");
        assert!((0.20..0.30).contains(&after), "{after}");
        // Launch on beat four. A fresh launch has no placement offset.
        studio.act(Command::Perform(Gesture::LaunchScene(0)));
        wait(&mut studio, &room, 83_968);
        assert_eq!(studio.mark(0, 0), Mark::Playing);
        let launched = studio.progress(0).expect("the slot");
        assert!((0.21..0.28).contains(&launched), "{launched}");
        assert_eq!(studio.inside(0), Some(launched));
    }
}
