//! Undo of a Capture gives the take back. Nobody has discarded it.
//!
//! What should be heard comes from the noise that the room was given, never from a tape.

use super::{
    BEAT, Command, Edit, Folder, Project, Rehearsal, Studio, VOCALS, Vault, beats, capture, listen,
    silent, sing,
    takes::{
        STARTS, begin, capture_by, each_can_be_captured, ids, is_exact, kept, killed, run, sharing,
        three,
    },
    until, wait,
};
use project::Id;

fn is_empty(studio: &Studio) -> bool {
    studio.project().tracks[VOCALS].placements.is_empty()
}

/// An edit that has nothing to do with any take, and that Undo can't be redone after.
fn something_else(studio: &mut Studio) {
    studio.act(Command::Edit(Edit::AddScene));
    assert_ne!(studio.undo_name(), Some("Capture"));
    assert_eq!(studio.redo_name(), None);
}

/// Close the song, and start again with what that leaves.
fn reopened(mut studio: Studio, folder: &Folder) -> (Studio, Rehearsal) {
    studio.close();
    drop(studio);
    let vault = Vault::open(&folder.at("vault")).expect("a recovery folder");
    let lost = vault.lost().pop().expect("a record");
    let room = Rehearsal::default();
    let mut studio = Studio::new(Project::default(), Box::new(room.clone()));
    studio.resume(lost, vault);
    assert_eq!(studio.problem(), None);
    (studio, room)
}

fn newest(studio: &Studio) -> Option<Id> {
    let list = studio.takes().list;
    list.iter().find(|take| take.is_newest).map(|take| take.id)
}

/// The newest take by both commands, and an older one.
fn ways(all: &[Id]) -> [(Command, usize); 3] {
    [
        (Command::Capture, 0),
        (Command::CaptureTake(all[0]), 0),
        (Command::CaptureTake(all[2]), 2),
    ]
}

#[test]
fn undo_puts_the_take_back_and_redo_takes_it_out_again() {
    for way in 0..3 {
        let folder = Folder::new(&format!("undone-{way}"));
        let (mut studio, _room) = three(&folder);
        let all = ids(&studio);
        let (command, which) = ways(&all)[way].clone();
        let mut others = all.clone();
        others.remove(which);
        capture_by(&mut studio, command.clone());
        for _ in 0..2 {
            assert_eq!(ids(&studio), others);
            assert_eq!(newest(&studio), (which != 0).then_some(all[0]));
            studio.act(Command::Undo);
            assert!(is_empty(&studio));
            assert_eq!(ids(&studio), all);
            assert_eq!(newest(&studio), Some(all[0]));
            assert!(studio.can_capture());
            studio.act(Command::Redo);
            is_exact(&studio, &folder, STARTS[2 - which]);
        }
        studio.act(Command::Undo);
        something_else(&mut studio);
        assert_eq!(ids(&studio), all);
        capture_by(&mut studio, command);
        is_exact(&studio, &folder, STARTS[2 - which]);
        assert_eq!(ids(&studio), others);
    }
}

#[test]
fn closing_after_undo_keeps_every_take() {
    for way in 0..3 {
        for is_edited in [false, true] {
            let folder = Folder::new(&format!("undone-closed-{way}-{is_edited}"));
            let (mut studio, _room) = three(&folder);
            let all = ids(&studio);
            capture_by(&mut studio, ways(&all)[way].0.clone());
            studio.act(Command::Undo);
            if is_edited {
                something_else(&mut studio);
            }
            let (mut studio, _room) = reopened(studio, &folder);
            assert_eq!(ids(&studio), all);
            assert_eq!(newest(&studio), Some(all[0]));
            assert_eq!(folder.files("vault", "tape").len(), 3);
            // The file that was made for the clip has gone. The tape has everything.
            assert_eq!(folder.files("vault", "wav").len(), 0);
            each_can_be_captured(&mut studio, &folder, &STARTS);
        }
    }
}

#[test]
fn a_song_that_is_closed_with_the_clip_in_it_has_no_more_need_of_the_tape() {
    for is_redone in [false, true] {
        let folder = Folder::new(&format!("undone-kept-{is_redone}"));
        let (mut studio, _room) = three(&folder);
        let all = ids(&studio);
        capture_by(&mut studio, Command::CaptureTake(all[1]));
        if is_redone {
            studio.act(Command::Undo);
            studio.act(Command::Redo);
        }
        // Until then Undo can want it.
        assert!(studio.settle());
        assert_eq!(folder.files("vault", "tape").len(), 3);
        let (studio, _room) = reopened(studio, &folder);
        is_exact(&studio, &folder, STARTS[1]);
        assert_eq!(ids(&studio), [all[0], all[2]]);
        assert_eq!(folder.files("vault", "tape").len(), 2);
        assert_eq!(folder.files("vault", "take").len(), 1);
    }
}

#[test]
fn nothing_is_lost_when_the_program_is_killed_around_the_undo() {
    for way in 0..3 {
        for is_undone in [false, true] {
            let folder = Folder::new(&format!("undone-killed-{way}-{is_undone}"));
            let (mut studio, _room) = three(&folder);
            let all = ids(&studio);
            let (command, which) = ways(&all)[way].clone();
            capture_by(&mut studio, command);
            // It is written down before and after, so the second record is not the first.
            assert!(studio.settle());
            if is_undone {
                studio.act(Command::Undo);
                assert!(studio.settle());
            }
            let (mut next, _room) = killed(studio, &folder, "next");
            if is_undone {
                assert_eq!(ids(&next), all);
                assert_eq!(newest(&next), Some(all[0]));
                each_can_be_captured(&mut next, &folder, &STARTS);
            } else {
                // There is no Undo any more, and the clip is in the song.
                let mut others = all.clone();
                others.remove(which);
                assert_eq!(ids(&next), others);
                is_exact(&next, &folder, STARTS[2 - which]);
            }
        }
    }
}

/// The clip was never saved, so Undo of all that was recovered takes it out as well.
#[test]
fn undo_after_a_crash_can_not_lose_what_was_captured_before() {
    for is_saved in [false, true] {
        let folder = Folder::new(&format!("undone-recovered-{is_saved}"));
        let (mut studio, _room) = three(&folder);
        let all = ids(&studio);
        studio.act(Command::SaveAs(folder.at("Sung.song")));
        until(&mut studio, |studio| !studio.is_unsaved());
        capture_by(&mut studio, Command::Capture);
        if is_saved {
            studio.act(Command::Save);
            until(&mut studio, |studio| !studio.is_unsaved());
        }
        assert!(studio.settle());
        let (mut studio, _room) = killed(studio, &folder, "next");
        assert_eq!(ids(&studio), all[1..]);
        assert_eq!(newest(&studio), None);
        studio.act(Command::Undo);
        // The saved song has the clip, so this takes nothing out.
        assert_eq!(is_empty(&studio), !is_saved);
        assert_eq!(ids(&studio), all[usize::from(is_saved)..]);
        assert_eq!(newest(&studio), (!is_saved).then_some(all[0]));
        studio.act(Command::Redo);
        assert_eq!(ids(&studio), all[1..]);
        is_exact(&studio, &folder, STARTS[2]);
        studio.act(Command::Undo);
        something_else(&mut studio);
        studio.close();
        if is_saved {
            is_exact(&studio, &folder, STARTS[2]);
        } else {
            each_can_be_captured(&mut studio, &folder, &STARTS);
        }
    }
}

/// One that was read from its file can be captured, undone and written down again.
#[test]
fn a_take_from_yesterday_comes_back_with_undo_too() {
    let folder = Folder::new("undone-yesterday");
    let (studio, _room) = three(&folder);
    let all = ids(&studio);
    let (mut studio, _room) = reopened(studio, &folder);
    for id in &all {
        capture_by(&mut studio, Command::CaptureTake(*id));
        assert!(studio.settle());
        studio.act(Command::Undo);
        assert!(studio.settle());
    }
    let (mut studio, _room) = reopened(studio, &folder);
    assert_eq!(ids(&studio), all);
    each_can_be_captured(&mut studio, &folder, &STARTS);
}

#[test]
fn a_shared_tape_stays_for_the_take_that_undo_has_brought_back() {
    let folder = Folder::new("undone-shared");
    let (mut studio, [first, second]) = sharing(&folder);
    capture_by(&mut studio, Command::CaptureTake(first));
    studio.act(Command::Undo);
    studio.act(Command::DiscardTake(second));
    let (mut studio, _room) = reopened(studio, &folder);
    assert_eq!(ids(&studio), [first]);
    assert_eq!(folder.files("vault", "tape").len(), 1);
    each_can_be_captured(&mut studio, &folder, &STARTS[..1]);
}

/// Both make the same file, so it is still in the song when one of them is undone.
#[test]
fn undo_brings_back_a_take_whose_sound_another_has_put_into_the_song() {
    let folder = Folder::new("undone-twins");
    let (mut studio, [first, second]) = sharing(&folder);
    capture_by(&mut studio, Command::CaptureTake(first));
    studio.act(Command::Edit(Edit::RemoveSounds(
        studio.project().tracks[VOCALS].placements[0].clip as usize,
    )));
    studio.act(Command::Undo);
    studio.act(Command::Undo);
    capture_by(&mut studio, Command::CaptureTake(second));
    assert_eq!(ids(&studio), [first]);
    studio.act(Command::Undo);
    assert_eq!(ids(&studio), [first, second]);
}

/// Somebody has taken the sound out of the clip by hand. That discards no take.
#[test]
fn a_recording_that_is_in_no_clip_any_more_is_a_take_again() {
    let folder = Folder::new("undone-by-hand");
    let (mut studio, _room) = three(&folder);
    let all = ids(&studio);
    capture_by(&mut studio, Command::CaptureTake(all[1]));
    let clip = studio.project().tracks[VOCALS].placements[0].clip as usize;
    studio.act(Command::Edit(Edit::RemoveSounds(clip)));
    assert_eq!(ids(&studio), all);
    // Undo leads back to the clip that has it.
    studio.act(Command::Undo);
    assert_eq!(ids(&studio), [all[0], all[2]]);
    studio.act(Command::Redo);
    assert_eq!(ids(&studio), all);
    let (mut studio, _room) = reopened(studio, &folder);
    assert_eq!(ids(&studio), all);
    assert_eq!(folder.files("vault", "tape").len(), 3);
    // What is left of the clip is in the way until somebody deletes it.
    let placed = studio.project().tracks[VOCALS].placements[0];
    studio.act(Command::Edit(Edit::Place {
        remove: vec![(VOCALS, placed)],
        add: vec![],
    }));
    each_can_be_captured(&mut studio, &folder, &STARTS);
}

/// The run hands back all that was played in it, whatever was captured on the way.
#[test]
fn undo_of_a_live_capture_leaves_it_to_the_take_of_that_run() {
    for is_playing in [true, false] {
        let folder = Folder::new(&format!("undone-live-{is_playing}"));
        let (mut studio, room) = kept(&folder);
        begin(&mut studio, &room, &folder, STARTS[0], 5);
        capture(&mut studio, &room);
        is_exact(&studio, &folder, STARTS[0]);
        assert_eq!(ids(&studio), []);
        if is_playing {
            studio.act(Command::Undo);
            assert!(is_empty(&studio));
        }
        wait(&mut studio, &room, BEAT);
        studio.act(Command::Stop);
        wait(&mut studio, &room, BEAT);
        if !is_playing {
            studio.act(Command::Undo);
        }
        assert!(is_empty(&studio));
        let all = ids(&studio);
        assert_eq!(all.len(), 1);
        assert_eq!(newest(&studio), Some(all[0]));
        let (mut studio, _room) = reopened(studio, &folder);
        assert_eq!(ids(&studio), all);
        each_can_be_captured(&mut studio, &folder, &STARTS[..1]);
    }
}

#[test]
fn capture_means_the_last_run_whatever_undo_brings_back() {
    let folder = Folder::new("undone-newest");
    let (mut studio, room) = kept(&folder);
    run(&mut studio, &room, &folder, STARTS[0]);
    let [first] = ids(&studio)[..] else {
        panic!("one run");
    };
    capture_by(&mut studio, Command::Capture);
    // It lies after the end of the one before.
    run(&mut studio, &room, &folder, 12);
    let second = ids(&studio)[0];
    studio.act(Command::Undo);
    assert_eq!(ids(&studio), [second, first]);
    assert_eq!(newest(&studio), Some(second));
    capture_by(&mut studio, Command::Capture);
    // The clip before it was heard in that run, so it comes along.
    let placed = &studio.project().tracks[VOCALS].placements;
    let at: Vec<_> = placed.iter().map(|placed| placed.at).collect();
    assert_eq!(at, [beats(4), beats(12)]);
    borrowed::hear_both(&studio, &folder);
    // It doesn't move on to the older one.
    assert_eq!(ids(&studio), [first]);
    assert_eq!(newest(&studio), None);
    assert!(!studio.can_capture());
}

/// With a recording in it, it is the only copy.
#[test]
fn nobody_leaves_a_recording_behind_that_was_not_written_down() {
    let folder = Folder::new("undone-nowhere");
    let room = Rehearsal::default();
    let mut studio = silent(room.clone());
    sing(&mut studio, &folder);
    listen(&mut studio, VOCALS);
    studio.act(Command::SaveAs(folder.at("Sung.song")));
    until(&mut studio, |studio| !studio.is_unsaved());
    studio.act(Command::PlayFrom(beats(4)));
    wait(&mut studio, &room, 5 * BEAT);
    studio.act(Command::Stop);
    wait(&mut studio, &room, BEAT);
    capture(&mut studio, &room);
    studio.act(Command::Undo);
    let all = ids(&studio);
    assert_eq!(all.len(), 1);
    studio.act(Command::New);
    let why = "Capture or discard your takes first";
    assert_eq!(studio.problem(), Some(why));
    assert_eq!(ids(&studio), all);
    studio.act(Command::DiscardTakes);
    studio.act(Command::New);
    assert_eq!(studio.problem(), None);
    assert_eq!(studio.path(), None);
}

/// Whoever undoes a Capture was asked about that take, so it isn't in the way of another
/// song. It stays with this one.
#[test]
fn a_take_that_undo_has_brought_back_stays_with_its_song() {
    let folder = Folder::new("undone-leaving");
    let (mut studio, _room) = three(&folder);
    let all = ids(&studio);
    let path = folder.at("Sung.song");
    studio.act(Command::SaveAs(path.clone()));
    until(&mut studio, |studio| !studio.is_unsaved());
    capture_by(&mut studio, Command::Capture);
    studio.act(Command::Undo);
    studio.act(Command::New);
    assert_eq!(studio.problem(), None);
    assert_eq!((studio.path(), ids(&studio)), (None, vec![]));
    studio.act(Command::Edit(Edit::AddTrack));
    studio.close();
    drop(studio);
    let vault = Vault::open(&folder.at("vault")).unwrap();
    let mut lost = vault.lost();
    lost.retain(|lost| lost.read().unwrap().path.as_ref() == Some(&path));
    let mut next = Studio::new(Project::default(), Box::new(Rehearsal::default()));
    next.resume(lost.pop().expect("it was left behind"), vault);
    assert_eq!(ids(&next), all);
    each_can_be_captured(&mut next, &folder, &STARTS);
}

#[test]
fn importing_identical_bytes_cannot_hide_the_take_when_its_recording_is_removed() {
    let folder = Folder::new("undone-twin-file");
    let (mut studio, _room) = three(&folder);
    let all = ids(&studio);
    capture_by(&mut studio, Command::CaptureTake(all[1]));
    let original = super::vocals(&studio).3;
    let path = folder.at("Twin.wav");
    let files = folder.files("vault", "wav");
    assert_eq!(files.len(), 1);
    std::fs::copy(&files[0], &path).unwrap();
    studio.act(Command::Undo);
    assert_eq!(ids(&studio), all);

    // Import the same frames as a separate sound with no recording history.
    studio.act(Command::AddSound {
        path,
        onto: project::Onto::New { at: beats(0) },
    });
    until(&mut studio, |s| s.reads() == 0);
    assert_eq!(studio.problem(), None);
    let other = studio
        .project()
        .heard_sounds()
        .find(|sound| sound.hash == original.hash)
        .unwrap()
        .clone();
    assert!(other.recorded.is_none());
    assert_eq!(ids(&studio), all);

    capture_by(&mut studio, Command::CaptureTake(all[1]));
    let got = super::vocals(&studio).3;
    assert_eq!(other.hash, got.hash);
    assert_ne!(other.id, got.id);
    assert!(got.recorded.is_some());
    assert_eq!(ids(&studio), [all[0], all[2]]);
    let clip = studio.project().tracks[VOCALS].placements[0].clip as usize;
    studio.act(Command::Edit(Edit::RemoveSounds(clip)));
    let sounds: Vec<_> = studio
        .project()
        .heard_sounds()
        .filter(|s| s.hash == original.hash)
        .map(|s| s.id)
        .collect();
    assert_eq!(sounds, [other.id]);
    assert_eq!(ids(&studio), all);

    studio.act(Command::Undo);
    assert_eq!(ids(&studio), [all[0], all[2]]);
    studio.act(Command::Redo);
    assert_eq!(ids(&studio), all);
    let (mut studio, _room) = reopened(studio, &folder);
    assert_eq!(ids(&studio), all);
    assert_eq!(folder.files("vault", "tape").len(), 3);
    let empty = studio.project().tracks[VOCALS].placements[0];
    studio.act(Command::Edit(Edit::Place {
        remove: vec![(VOCALS, empty)],
        add: vec![],
    }));
    each_can_be_captured(&mut studio, &folder, &STARTS);
}

#[test]
fn importing_the_file_of_a_loop_pass_does_not_import_its_capture() {
    let folder = Folder::new("undone-pass-twin");
    let (mut studio, _room, _) = super::passes::looped(&folder);
    let take = ids(&studio)[0];
    let kept = |studio: &Studio| {
        let passes = super::passes::passes(studio);
        passes
            .iter()
            .find(|p| p.number == 1)
            .is_some_and(|p| p.is_in_song)
    };
    capture_by(&mut studio, Command::CapturePass { take, pass: 1 });
    assert!(kept(&studio));
    let original = super::vocals(&studio).3;
    let path = folder.at("Twin.wav");
    let files = folder.files("vault", "wav");
    assert_eq!(files.len(), 1);
    std::fs::copy(&files[0], &path).unwrap();
    studio.act(Command::AddSound {
        path,
        onto: project::Onto::New { at: beats(0) },
    });
    until(&mut studio, |s| s.reads() == 0);
    assert_eq!(studio.problem(), None);
    let track = studio.project().tracks.last().unwrap();
    let extra = track.placements[0].clip as usize;
    let id = studio.project().clips[extra].sounds[0].reading.sound;
    let import = studio.project().sound(id).unwrap();
    assert_eq!(import.hash, original.hash);
    assert_ne!(import.id, original.id);
    assert_eq!(import.recorded, None);
    assert_eq!(import.lost, []);
    let clip = studio.project().tracks[VOCALS].placements[0].clip as usize;
    studio.act(Command::Edit(Edit::RemoveSounds(clip)));
    assert!(!kept(&studio));
    studio.act(Command::Undo);
    assert!(kept(&studio));
    let (mut studio, _room) = reopened(studio, &folder);
    assert!(kept(&studio));
    studio.act(Command::Edit(Edit::RemoveSounds(clip)));
    assert!(!kept(&studio));
    assert_eq!(ids(&studio), [take]);
}

#[test]
fn borrowing_a_recording_for_the_keys_does_not_take_away_its_performance() {
    let folder = Folder::new("undone-keys");
    let (mut studio, _room) = three(&folder);
    let all = ids(&studio);
    capture_by(&mut studio, Command::CaptureTake(all[1]));
    let clip = studio.project().tracks[VOCALS].placements[0].clip as usize;
    let file = studio.project().clips[clip].sounds[0].reading.sound;
    let sample = project::Device::sampler(project::Reading::new(file, 0));
    studio.act(Command::Edit(Edit::Chain {
        track: VOCALS,
        change: project::Chain::Add {
            at: 0,
            device: sample,
            control: None,
        },
    }));
    assert_eq!(studio.project().samples().count(), 1);
    assert_eq!(ids(&studio), [all[0], all[2]]);
    studio.act(Command::Edit(Edit::RemoveSounds(clip)));
    assert!(studio.project().heard_sounds().any(|s| s.id == file));
    assert!(
        studio
            .project()
            .clips
            .iter()
            .flat_map(|c| &c.sounds)
            .flat_map(project::Cut::files)
            .all(|id| id != file)
    );
    assert_eq!(ids(&studio), all);
    studio.act(Command::Undo);
    assert_eq!(ids(&studio), [all[0], all[2]]);
    studio.act(Command::Redo);
    let (studio, _room) = reopened(studio, &folder);
    assert_eq!(ids(&studio), all);
    assert_eq!(studio.project().samples().next().unwrap().sound, file);
    assert_eq!(folder.files("vault", "tape").len(), 3);
}

#[test]
fn a_missing_or_damaged_wave_cannot_retire_its_last_tape() {
    use std::fs;
    for damage in [false, true] {
        let folder = Folder::new("unreadable");
        let (mut studio, room) = kept(&folder);
        run(&mut studio, &room, &folder, 0);
        let original = ids(&studio);
        capture_by(&mut studio, Command::Capture);
        assert!(studio.settle());
        assert_eq!(ids(&studio), []);
        let tape = folder.files("vault", "tape").pop().unwrap();
        let path = folder.files("vault", "wav").pop().unwrap();
        let mut bytes = fs::read(&path).unwrap();
        drop(studio);
        if damage {
            bytes[100] ^= 1;
            fs::write(&path, &bytes).unwrap();
        } else {
            fs::remove_file(&path).unwrap();
        }
        let vault = Vault::open(&folder.at("vault")).unwrap();
        let lost = vault.lost().pop().unwrap();
        let mut studio = Studio::new(Project::default(), Box::new(Rehearsal::default()));
        studio.resume(lost, vault);
        until(&mut studio, |s| s.reads() == 0);
        let available = ids(&studio);
        studio.close();
        drop(studio);
        assert!(
            tape.is_file(),
            "retired the sole tape with a usable recording"
        );
        assert_eq!(available, original);
    }
}

#[test]
fn a_file_lost_after_playback_was_checked_cannot_cost_the_tape() {
    use std::fs;
    for leave in [false, true] {
        let folder = Folder::new("late-damage");
        let (mut studio, room) = kept(&folder);
        run(&mut studio, &room, &folder, 4);
        let original = ids(&studio);
        capture_by(&mut studio, Command::Capture);
        until(&mut studio, |s| s.reads() == 0);
        assert!(studio.settle());
        let tape = folder.files("vault", "tape").pop().unwrap();
        if leave {
            studio.act(Command::SaveAs(folder.at("Saved.song")));
            until(&mut studio, |s| !s.is_unsaved());
        }
        let hash = super::vocals(&studio).3.hash;
        let path = folder
            .files(if leave { "Sounds" } else { "vault" }, "wav")
            .into_iter()
            .find(|p| sound::hash(&fs::read(p).expect("a WAV")) == hash)
            .unwrap();
        // The same length and modification time can hide changed bytes
        // from the ordinary library cache.
        let modified = fs::metadata(&path).unwrap().modified().unwrap();
        let mut bytes = fs::read(&path).unwrap();
        bytes[100] ^= 1;
        fs::write(&path, &bytes).unwrap();
        fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        if leave {
            studio.act(Command::New);
            assert_eq!(studio.path(), None);
            assert_eq!(studio.problem(), None);
        }
        studio.close();
        drop(studio);
        assert!(tape.is_file(), "lost on switching songs: {leave}");
        let vault = Vault::open(&folder.at("vault")).unwrap();
        let lost = vault.lost().pop().expect("the recording was kept");
        let mut studio = Studio::new(Project::default(), Box::new(Rehearsal::default()));
        studio.resume(lost, vault);
        assert_eq!(ids(&studio), original);
    }
}

#[path = "borrowed.rs"]
mod borrowed;
