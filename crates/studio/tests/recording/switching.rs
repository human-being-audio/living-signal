//! Switch from a stereo pair to its right channel inside the same bar.
//! The second tape has pre-roll from the first. It must never replace it.

use super::{BEAT, Command, Folder, VOCALS, Vault, beats, capture, listen, read, until, wait};

#[test]
fn both_recordings_in_one_bar_survive_capture_undo_save_and_reopen() {
    use studio::{Buffer, Venue};

    // 281 full blocks, a little less than three quarters.
    const N: usize = 281 * 256;
    for recovery in [false, true] {
        let folder = Folder::new(if recovery {
            "recovered-switch"
        } else {
            "switching"
        });
        let mut room = super::Rehearsal::default();
        room.set_buffer(Buffer::Frames256);
        let (mut studio, mut room) = super::singing_at(&folder, room);
        studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
        listen(&mut studio, VOCALS);
        studio.act(Command::Play);
        until(&mut studio, |_| folder.files("vault", "tape").len() == 1);
        room.feed(&vec![[0.125, 0.25]; N]);
        studio.look();
        assert_eq!(studio.audio_health().frames, 256);
        let heard = room.heard();
        assert_eq!(heard.len(), N);
        assert_eq!(super::wrong(&heard, 0, 0..N), super::RIGHT);
        let choice = studio.choices()[1].clone();
        assert_eq!(choice.name(), "Room 2");
        studio.act(Command::Listen {
            track: VOCALS,
            choice: Some(choice),
        });
        until(&mut studio, |_| folder.files("vault", "tape").len() == 2);
        room.feed(&vec![[0.375, 0.5]; N]);
        studio.look();
        studio.act(Command::Stop);
        wait(&mut studio, &room, BEAT);
        if recovery {
            assert!(studio.settle());
            drop(studio);
            let vault = Vault::open(&folder.at("vault")).unwrap();
            let lost = vault.lost().pop().expect("the uncaptured take");
            room = super::Rehearsal::default();
            room.set_buffer(Buffer::Frames256);
            studio = super::Studio::new(super::Project::default(), Box::new(room.clone()));
            studio.resume(lost, vault);
            assert_eq!(studio.problem(), None);
            assert_eq!(room.open_inputs(), 0);
            assert!(studio.can_capture());
        }
        capture(&mut studio, &room);

        let path = folder.at("Two inputs.song");
        studio.act(Command::SaveAs(path.clone()));
        until(&mut studio, |s| !s.is_unsaved());
        assert_eq!(studio.problem(), None);
        studio.settle();
        let opened = project::open(&path).unwrap().project;
        let placements = &opened.tracks[VOCALS].placements;
        assert_eq!(placements.len(), 1);
        let placed = placements[0];
        assert_eq!((placed.at, placed.length), (beats(0), beats(8)));
        let cuts = &opened.clips[placed.clip as usize].sounds;
        assert_eq!(cuts.len(), 2);
        let files = folder.at("Sounds");
        for (cut, at, channels, marker) in [
            (&cuts[0], beats(0), 2, [0.125, 0.25]),
            (
                &cuts[1],
                timing::Quarters::new(71_936, 24_000).unwrap(),
                1,
                [0.5, 0.5],
            ),
        ] {
            assert_eq!(cut.at, at);
            let sound = opened.sound(cut.reading.sound).unwrap();
            assert_eq!(sound.channels, channels);
            let file = read(&files.join(&sound.file));
            let start = usize::try_from(cut.reading.from.as_whole().unwrap()).unwrap();
            if at == beats(0) {
                assert_eq!(
                    file.len() - start,
                    N,
                    "do not pad a closed tape to the end of the next recording"
                );
            }
            for (n, &frame) in file[start..start + N].iter().enumerate() {
                assert_eq!(
                    frame.map(f32::to_bits),
                    marker.map(f32::to_bits),
                    "beat {at:?}, frame {n}"
                );
            }
        }
        studio.act(Command::Undo);
        assert_eq!(studio.project().tracks[VOCALS].placements.len(), 0);
        studio.act(Command::Redo);
        until(&mut studio, |s| s.reads() == 0);
        assert_eq!(studio.problem(), None);
        let placed = studio.project().tracks[VOCALS].placements[0];
        assert_eq!(studio.project().clips[placed.clip as usize].sounds, *cuts);
    }
}

#[test]
fn the_first_recorded_part_of_a_short_loop_is_in_the_clip_not_just_in_the_file() {
    use project::{Edit, Region};
    use studio::{Buffer, Venue};

    let folder = Folder::new("late-input");
    let mut room = super::Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let (mut studio, room) = super::singing_at(&folder, room);
    studio.keep_in(Vault::open(&folder.at("vault")).unwrap());
    studio.act(Command::Edit(Edit::Loop(Region {
        at: beats(0),
        length: beats(1),
        on: true,
    })));
    studio.act(Command::Play);
    // 52,480 frames. The first two passes had no recording.
    room.wait(205 * 256);
    studio.look();
    assert_eq!(studio.audio_health().frames, 256);
    assert!(!studio.can_capture());
    listen(&mut studio, VOCALS);
    until(&mut studio, |_| folder.files("vault", "tape").len() == 1);
    let marker = [0.125, 0.25];
    room.feed(&vec![marker; 47 * 256]);
    studio.look();
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    capture(&mut studio, &room);
    let path = folder.at("Late.song");
    studio.act(Command::SaveAs(path.clone()));
    until(&mut studio, |studio| !studio.is_unsaved());
    assert_eq!(studio.problem(), None);
    studio.settle();
    let song = project::open(&path).unwrap().project;
    let placed = song.tracks[VOCALS].placements[0];
    // Captured from the start of pass three to the stop at 64,512.
    assert_eq!(placed.at, beats(0));
    assert_eq!(
        placed.length,
        timing::Quarters::new(16_512, 24_000).unwrap()
    );
    let cut = &song.clips[placed.clip as usize].sounds[0];
    let sound = song.sound(cut.reading.sound).unwrap();
    let file = read(&folder.at("Sounds").join(&sound.file));
    let at = usize::try_from(cut.reading.from.as_whole().unwrap()).unwrap();
    for (i, &sample) in file[at..at + 16_512].iter().enumerate() {
        let expected = if i < 4_480 { [0.0; 2] } else { marker };
        assert_eq!(
            sample.map(f32::to_bits),
            expected.map(f32::to_bits),
            "frame {i}"
        );
    }
}

#[test]
fn undo_of_removing_the_only_listening_track_records_again() {
    for buffer in studio::Buffer::ALL {
        restore_input(buffer, false, false);
    }
}

#[test]
fn undo_of_removing_a_shared_input_keeps_the_removed_interval_silent() {
    restore_input(studio::Buffer::Frames256, true, false);
}

#[test]
fn undo_of_removing_a_track_keeps_both_sources_after_a_live_capture() {
    restore_input(studio::Buffer::Frames256, false, true);
}

fn restore_input(buffer: studio::Buffer, shared: bool, live: bool) {
    use studio::Venue;

    // 3.2 quarters. The gap straddles a bar line.
    const N: usize = 76_800;
    let folder = Folder::new(if shared {
        "shared-again"
    } else if live {
        "live-again"
    } else {
        "listen-again"
    });
    let mut room = super::Rehearsal::default();
    room.set_buffer(buffer);
    let (mut studio, room) = super::singing_at(&folder, room);
    studio.keep_in(Vault::open(&folder.at("vault")).expect("a private vault"));
    listen(&mut studio, VOCALS);
    if shared {
        listen(&mut studio, super::SONG);
    }
    studio.act(Command::Play);
    until(&mut studio, |_| {
        folder.files("vault", "tape").len() == 1 + usize::from(shared)
    });
    room.feed(&vec![[0.125, 0.25]; N]);
    studio.look();
    assert_eq!(studio.audio_health().frames, buffer.frames());
    studio.act(Command::Edit(super::Edit::RemoveTrack(VOCALS)));
    studio.look();
    room.feed(&vec![[0.375, 0.5]; N]);
    studio.look();
    assert_eq!(room.open_inputs(), usize::from(shared));
    studio.act(Command::Undo);
    studio.look();
    // A rehearsal can run through the entire lead-in before the disk
    // writer runs once. Start it before sending another 3.2 seconds.
    until(&mut studio, |_| {
        folder.files("vault", "tape").len() == 2 + usize::from(shared)
    });
    room.feed(&vec![[0.625, 0.75]; N]);
    studio.look();
    assert!(studio.is_recorded(VOCALS));
    assert_eq!(room.open_inputs(), 1);
    room.feed(&vec![[0.875, 0.25]; N]);
    if live {
        capture(&mut studio, &room);
        assert!(studio.settle(), "{:?}", studio.problem());
        room.feed(&vec![[0.25, 0.125]; N]);
    }
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    assert!(studio.settle(), "{:?}", studio.problem());
    studio.close();
    drop(studio);

    let vault = Vault::open(&folder.at("vault")).expect("the previous vault");
    let lost = vault.lost().pop().expect("the recovery");
    let mut next = super::Studio::new(super::Project::default(), Box::new(room.clone()));
    next.resume(lost, vault);
    assert_eq!(next.problem(), None);
    capture(&mut next, &room);
    let path = folder.at("Recovered.song");
    next.act(Command::SaveAs(path.clone()));
    until(&mut next, |s| !s.is_unsaved() || s.problem().is_some());
    assert_eq!(next.problem(), None);
    let file = project::open(&path).expect("a saved song").project;
    let mut marks = [0; 3];
    let pieces = &file.tracks[VOCALS].placements;
    assert_eq!(pieces.len(), 2);
    for placed in pieces {
        let sounds = &file.clips[placed.clip as usize].sounds;
        assert_eq!(sounds.len(), 1);
        for cut in sounds {
            let sound = file.sound(cut.reading.sound).expect("captured sound");
            let heard = read(&folder.at("Sounds").join(&sound.file));
            let from = usize::try_from(cut.reading.from.as_whole().expect("a whole frame"))
                .expect("a frame in the file");
            let audio = if placed.at == beats(0) {
                assert_eq!(
                    cut.length,
                    Some(timing::Quarters::new(16, 5).expect("a gap starting at 3.2 quarters"))
                );
                &heard[from..from + N]
            } else {
                assert_eq!(placed.at, beats(4));
                assert_eq!(
                    cut.at,
                    timing::Quarters::new(12, 5).expect("2.4 quarters into the bar")
                );
                &heard[from..]
            };
            for (count, mark) in marks.iter_mut().zip([0.125_f32, 0.375, 0.875]) {
                *count += audio
                    .iter()
                    .filter(|f| f[0].to_bits() == mark.to_bits())
                    .count();
            }
        }
    }
    assert_eq!(marks, [N, 0, N], "{buffer:?}");
}
