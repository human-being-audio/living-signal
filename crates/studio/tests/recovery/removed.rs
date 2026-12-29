//! A take needs its original tracks and controls.
use super::studio;
use super::{Command, Edit, Folder, Gesture, Midi, Rehearsal, Studio, eventually, jam};
use studio::{Buffer, Venue};

#[derive(Clone, Copy)]
enum Removal {
    Stopped(usize),
    Playing,
    Add,
    Undo,
}

#[test]
fn removed_tracks_keep_their_performance_through_recovery() {
    for size in Buffer::ALL {
        for track in [0, 1] {
            removed_track(size, Removal::Stopped(track));
        }
    }
    for when in [Removal::Playing, Removal::Add, Removal::Undo] {
        removed_track(Buffer::Frames256, when);
    }
}

fn removed_track(size: Buffer, when: Removal) {
    let folder = Folder::new("pending-delete");
    let mut room = Rehearsal::default();
    room.set_buffer(size);
    let mut studio = Studio::new(jam(), Box::new(room.clone()));
    studio.keep_in(folder.vault());
    let keys = studio.controller();
    studio.act(Command::PlayOn(Some(0)));
    studio.act(Command::Play);
    for (track, key) in [(0, 81), (1, 79)] {
        if matches!(when, Removal::Add | Removal::Undo) && track == 1 {
            studio.act(Command::Edit(Edit::RemoveTrack(0)));
            studio.act(Command::Edit(Edit::AddTrack));
            room.wait(25_600);
            studio.look();
        }
        studio.act(Command::PlayOn(Some(track)));
        room.wait(8192);
        studio.look();
        for bytes in [[0x90, key, 100], [0x80, key, 36]] {
            keys.say(Midi::read(&bytes).expect("a note"));
            room.wait(8192);
            studio.look();
        }
    }
    if matches!(when, Removal::Playing) {
        studio.act(Command::Edit(Edit::RemoveTrack(0)));
        room.wait(25_600);
        studio.look();
    }
    studio.act(Command::Stop);
    room.wait(25_600);
    studio.look();
    assert_eq!(studio.audio_health().frames, size.frames());
    assert!(studio.can_capture());
    assert!(studio.settle(), "{:?}", studio.problem());
    let present = |song: &project::Project| {
        [81, 79].map(|key| {
            song.clips
                .iter()
                .any(|c| c.notes.iter().any(|n| n.key == key))
        })
    };
    eventually(&folder, |text| {
        let record: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
        project::Project::from_text(&record["take"].to_string())
            .is_ok_and(|take| present(&take) == [true, true])
    });
    if let Removal::Stopped(track) = when {
        studio.act(Command::Edit(Edit::RemoveTrack(track)));
    }
    let remaining = if matches!(when, Removal::Add | Removal::Undo) {
        2
    } else {
        1
    };
    assert_eq!(studio.project().tracks.len(), remaining);
    studio.act(Command::Capture);
    assert!(studio.problem().is_some_and(|p| p.contains("Undo")));
    assert!(studio.can_capture());
    if matches!(when, Removal::Undo) {
        let replacement = studio.project().tracks[1].id;
        studio.act(Command::Undo);
        assert_eq!(studio.project().tracks.len(), 3);
        assert_eq!(studio.project().tracks[2].id, replacement);
        studio.act(Command::Redo);
        assert_eq!(studio.project().tracks.len(), 2);
        studio.act(Command::Undo);
        studio.act(Command::Capture);
        assert_eq!(studio.problem(), None);
        assert_eq!(present(studio.project()), [true, true]);
        assert!(!studio.can_capture());
        return;
    }
    studio.act(Command::SaveAs(folder.0.join("latest.song")));
    assert!(studio.settle(), "{:?}", studio.problem());
    studio.close();
    drop(studio);
    let lost = folder.lost().expect("a recovery record");
    assert_eq!(lost.project.tracks.len(), remaining);
    let kept = present(lost.take.as_ref().expect("a pending take"));
    let mut next = Studio::new(jam(), Box::new(Rehearsal::default()));
    next.recover(lost).expect("fresh studio");
    next.act(Command::Capture);
    assert_eq!(present(next.project()), [false, false]);
    assert_eq!(kept, [true, true]);
    assert!(next.problem().is_some_and(|p| p.contains("Undo")));
    assert!(next.can_capture());
    next.act(Command::Undo);
    next.act(Command::Capture);
    assert_eq!(present(next.project()), [true, true]);
    assert_eq!(next.problem(), None);
    next.act(Command::Save);
    let file = project::open(&folder.0.join("latest.song")).expect("saved song");
    assert_eq!(present(&file.project), [true, true]);
}

#[test]
fn removing_a_device_cannot_capture_only_the_other_track() {
    for (size, live) in Buffer::ALL
        .into_iter()
        .map(|s| (s, false))
        .chain([(Buffer::Frames256, true)])
    {
        let folder = Folder::new("pending-drive");
        let mut room = Rehearsal::default();
        room.set_buffer(size);
        let mut studio = Studio::new(jam(), Box::new(room.clone()));
        studio.keep_in(folder.vault());
        studio.act(Command::Perform(Gesture::LaunchSlot { track: 0, row: 0 }));
        room.wait(48_000);
        studio.look();
        studio.act(Command::Perform(Gesture::Switch(0)));
        room.wait(48_000);
        let stop = |studio: &mut Studio| {
            studio.act(Command::Stop);
            room.wait(25_600);
            studio.look();
        };
        if !live {
            stop(&mut studio);
        }
        let lane = studio.project().controls[0].id;
        studio.act(Command::Edit(Edit::Chain {
            track: 1,
            change: project::Chain::Remove(1),
        }));
        assert_eq!(studio.project().controls.len(), 0);
        if live {
            stop(&mut studio);
        }
        studio.act(Command::Capture);
        assert!(studio.problem().is_some_and(|p| p.contains("Undo")));
        assert_eq!(studio.project().tracks[0].placements[0].clip, 0);
        assert!(studio.settle(), "{:?}", studio.problem());
        studio.close();
        drop(studio);
        let mut next = Studio::new(jam(), Box::new(room));
        next.recover(folder.lost().expect("a recovery record"))
            .expect("fresh studio");
        assert_eq!(next.undo_name(), Some("Later edit"));
        next.act(Command::Undo);
        next.act(Command::Capture);
        assert_eq!(next.problem(), None);
        assert_eq!(next.project().tracks[0].placements[0].clip, 2);
        let control = &next.project().controls[0];
        assert_eq!(control.id, lane);
        assert!(
            control
                .steps
                .iter()
                .any(|s| s.value.to_bits() == 1.0_f64.to_bits())
        );
    }
}

#[test]
fn an_unplayed_track_does_not_have_to_come_back_for_capture() {
    let folder = Folder::new("unplayed");
    let (mut studio, room) = studio(&folder);
    studio.act(Command::Perform(Gesture::LaunchSlot { track: 0, row: 0 }));
    room.wait(48_000);
    studio.look();
    studio.act(Command::Edit(Edit::RemoveTrack(1)));
    room.wait(25_600);
    studio.look();
    studio.act(Command::Stop);
    room.wait(25_600);
    studio.look();
    studio.act(Command::Capture);
    assert_eq!(studio.problem(), None);
    assert_eq!(studio.project().tracks.len(), 1);
    assert_eq!(studio.project().tracks[0].placements[0].clip, 2);
    assert!(!studio.can_capture());
}

#[test]
fn live_capture_keeps_the_removed_lane_in_the_checkpoint() {
    let folder = Folder::new("live-drive");
    let (mut studio, room) = studio(&folder);
    studio.act(Command::Perform(Gesture::LaunchSlot { track: 0, row: 0 }));
    room.wait(24_000);
    studio.look();
    studio.act(Command::Perform(Gesture::Switch(0)));
    room.wait(12_000);
    studio.look();
    studio.act(Command::Edit(Edit::Chain {
        track: 1,
        change: project::Chain::Remove(1),
    }));
    room.wait(8_192);
    studio.look();
    studio.act(Command::Capture);
    room.wait(8_192);
    studio.look();
    assert_eq!(studio.problem(), None);
    assert!(studio.settle(), "{:?}", studio.problem());
    assert_eq!(studio.project().tracks[0].placements[0].clip, 2);
    eventually(&folder, |text| {
        let record: serde_json::Value = serde_json::from_str(text).unwrap_or_default();
        project::Project::from_text(&record["take"].to_string()).is_ok_and(|take| {
            take.controls.iter().any(|control| {
                control
                    .steps
                    .iter()
                    .any(|s| s.value.to_bits() == 1.0_f64.to_bits())
            })
        })
    });
}

#[derive(Clone, Copy, Debug)]
enum AfterUndo {
    Stopped,
    Playing,
    CaptureAgain,
    Launch,
}

#[test]
fn undoing_a_live_capture_keeps_both_tracks_and_their_latest_sources() {
    for after in [
        AfterUndo::Stopped,
        AfterUndo::Playing,
        AfterUndo::CaptureAgain,
        AfterUndo::Launch,
    ] {
        undo_live_capture(after, Buffer::Frames256);
    }
}

fn has_key(song: &project::Project, track: usize, key: u8) -> bool {
    song.tracks[track].placements.iter().any(|p| {
        song.clips[p.clip as usize]
            .notes
            .iter()
            .any(|n| n.key == key)
    })
}

fn undo_live_capture(after: AfterUndo, size: Buffer) {
    let folder = Folder::new("undo-live");
    let mut room = Rehearsal::default();
    room.set_buffer(size);
    let mut song = jam();
    song.tracks[1].placements[0].offset = super::q(3, 1);
    let bass = song.tracks[1].id;
    let lane = song.controls[0].id;
    let mut studio = Studio::new(song, Box::new(room.clone()));
    studio.keep_in(folder.vault());
    let wait = |studio: &mut Studio| {
        room.wait(16_384);
        studio.look();
    };
    let play = |studio: &mut Studio, track, key| {
        studio.act(Command::PlayOn(Some(track)));
        wait(studio);
        for bytes in [[0x90, key, 100], [0x80, key, 36]] {
            studio.controller().say(Midi::read(&bytes).expect("a note"));
            wait(studio);
        }
    };
    studio.act(Command::PlayOn(Some(1)));
    studio.act(Command::Play);
    play(&mut studio, 1, 81);
    studio.act(Command::Perform(Gesture::Switch(0)));
    wait(&mut studio);
    studio.act(Command::Edit(Edit::RemoveTrack(1)));
    play(&mut studio, 0, 79);
    studio.act(Command::Capture);
    wait(&mut studio);
    assert!(has_key(studio.project(), 0, 79));
    assert!(studio.settle(), "{:?}", studio.problem());
    let old = studio.project().clips[4].id;
    let stopped = matches!(after, AfterUndo::Stopped);
    if stopped {
        studio.act(Command::Stop);
        wait(&mut studio);
    }
    studio.act(Command::Undo);
    wait(&mut studio);
    assert_eq!(studio.project().clips.len(), 4);
    if !stopped {
        play(&mut studio, 0, 78);
        if matches!(after, AfterUndo::Launch) {
            launch_new_clip(&mut studio, &room);
        } else if matches!(after, AfterUndo::CaptureAgain) {
            studio.act(Command::Capture);
            wait(&mut studio);
            assert!(has_key(studio.project(), 0, 78));
        }
        studio.act(Command::Stop);
        wait(&mut studio);
    }
    let replacement = studio.project().clips.get(4).map(|c| c.id);
    assert_ne!(replacement, Some(old));
    assert_eq!(studio.audio_health().frames, size.frames());
    assert!(studio.settle(), "{after:?}: {:?}", studio.problem());
    studio.close();
    drop(studio);

    let mut next = Studio::new(jam(), Box::new(room.clone()));
    let vault = folder.vault();
    let lost = vault.lost().pop().expect("the recovery");
    next.resume(lost, vault);
    assert_eq!(next.problem(), None);
    assert_eq!(next.undo_name(), Some("Later edit"));
    assert_eq!(next.project().clips.get(4).map(|c| c.id), replacement);
    next.act(Command::Undo);
    if matches!(after, AfterUndo::Launch) {
        assert_eq!(
            next.project().tracks[1].placements[0].offset,
            super::q(1, 1)
        );
    }
    next.act(Command::Capture);
    assert_eq!(next.problem(), None);
    let song = next.project();
    assert_eq!(song.tracks[1].id, bass);
    assert!(has_key(song, 1, 81));
    assert!(has_key(song, 0, 79));
    assert_eq!(has_key(song, 0, 78), !stopped);
    assert_eq!(has_key(song, 0, 77), matches!(after, AfterUndo::Launch));
    assert_eq!(song.controls[0].id, lane);
    assert!(
        song.controls[0]
            .steps
            .iter()
            .any(|s| s.value.to_bits() == 1.0_f64.to_bits())
    );
}

fn launch_new_clip(studio: &mut Studio, room: &Rehearsal) {
    // A shorter clip on the missing track. The old offset was three quarters.
    studio.act(Command::Edit(Edit::Length {
        clip: 1,
        length: super::q(2, 1),
    }));
    // Reuse the number of the undone Capture with a new source, then edit it.
    studio.act(Command::Edit(Edit::NewClip { track: 0, row: 1 }));
    studio.act(Command::Edit(Edit::Notes {
        clip: 4,
        remove: vec![],
        add: vec![project::Note {
            key: 77,
            length: super::q(1, 1),
            ..project::Note::default()
        }],
    }));
    studio.act(Command::Perform(Gesture::LaunchSlot { track: 0, row: 1 }));
    room.wait(245_760);
    studio.look();
    assert_eq!(studio.mark(0, 1), studio::Mark::Playing);
}
