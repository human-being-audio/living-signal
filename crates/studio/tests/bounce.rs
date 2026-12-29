//! Print a clip, play its file and keep the strip live. These tests
//! have a simulated output and no access to an audio device.
#![cfg(not(target_family = "wasm"))]

mod common;
#[path = "common/files.rs"]
mod files;

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use common::{jam, q};
use files::{Folder, wait};
use headless::Frame;
use project::{
    Clip, Cut, Device, Id, Mix, Note, Placement, Project, Reading, Send, Settings, Sound, Track,
    Vault,
};
use studio::{Command, Reading as Heard, Rehearsal, Studio};

fn desk(song: Project) -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    let mut studio = Studio::new(song, Box::new(room.clone()));
    wait(&mut studio, |s| s.reads() == 0);
    (studio, room)
}

fn choose(s: &Studio, which: &[usize]) -> Command {
    let chosen = which
        .iter()
        .map(|&i| (i, s.project().tracks[i].placements[0]));
    Command::Bounce(chosen.collect())
}

fn finish(s: &mut Studio) {
    wait(s, |s| s.bounce_progress().is_none() && s.reads() == 0);
}

fn bounce(s: &mut Studio, which: &[usize]) {
    s.act(choose(s, which));
    finish(s);
    assert_eq!(s.problem(), None);
    assert_eq!(s.undo_name(), Some("Bounce in place"));
}

fn export(s: &mut Studio, to: &Path) -> PathBuf {
    s.act(Command::Export(to.to_owned()));
    wait(s, |s| s.exporting().is_none());
    assert_eq!(s.problem(), None);
    s.exported().expect("a mix").to_owned()
}

fn samples(path: &Path) -> Vec<Frame> {
    let file = fs::read(path).expect("a wave");
    // Check the bytes against the WAV layout, independently of the reader.
    assert_eq!(&file[..4], b"RIFF");
    assert_eq!(&file[20..24], &[3, 0, 2, 0]);
    assert_eq!(&file[24..28], &48_000_u32.to_le_bytes());
    assert_eq!(&file[50..54], b"data");
    let float = |side: &[u8]| f32::from_le_bytes(side.try_into().expect("four bytes"));
    let (frames, spare) = file[58..].as_chunks::<8>();
    assert_eq!(spare, [] as [u8; 0]);
    let frames = frames.iter();
    frames.map(|f| [float(&f[..4]), float(&f[4..])]).collect()
}

fn same(left: &[Frame], right: &[Frame]) {
    assert_eq!(left.len(), right.len());
    let first = left
        .iter()
        .zip(right)
        .position(|(a, b)| a.map(f32::to_bits) != b.map(f32::to_bits));
    assert_eq!(first, None);
}

fn printed(s: &Studio, index: usize) -> &[Frame] {
    let p = s.project().tracks[index].placements[0];
    let clip = &s.project().clips[p.clip as usize];
    assert_eq!(clip.sounds.len(), 1);
    let Some(Heard::Ready(view)) = s.reading(&clip.sounds[0]) else {
        unreachable!("the edit must have its sound immediately");
    };
    view.whole().expect("short sound")
}

fn routed() -> Project {
    let child = Track {
        name: "Hit".into(),
        nudge_microseconds: -5_000,
        placements: vec![Placement {
            at: q(2, 1),
            length: q(2, 1),
            ..Placement::default()
        }],
        devices: vec![
            Device::new("kick", Settings::new()),
            Device::new("drive", Settings::new()),
        ],
        mix: Mix {
            volume: -6.0,
            pan: 0.25,
            ..Mix::default()
        },
        into: Some(0),
        sends: vec![Send {
            id: Id::new(),
            to: 2,
            volume: -9.0,
            before_volume: true,
        }],
        ..Track::default()
    };
    let bus = |name: &str| Track {
        name: name.into(),
        ..Track::default()
    };
    let clip = Clip {
        length: q(2, 1),
        numbers: 1,
        notes: vec![Note {
            number: 1,
            at: q(1, 1),
            length: q(1, 4),
            key: 36,
            ..Note::default()
        }],
        ..Clip::default()
    };
    Project {
        name: "Print".into(),
        tracks: vec![bus("Group"), child, bus("Return")].into(),
        clips: vec![clip].into(),
        ..Project::default()
    }
}

fn attack(frames: &[Frame]) -> usize {
    frames.iter().position(|f| f[0] != 0.0).expect("an attack")
}

#[test]
fn a_grouped_hit_goes_through_offset_effect_send_and_fader_once() {
    let dir = Folder::new("group");
    let (mut s, _) = desk(routed());
    let initial = s.project().clone();
    let original = export(&mut s, &dir.0);
    bounce(&mut s, &[1]);
    let change = s.take_bounced().unwrap();
    assert_eq!(change.before[0].1.id, initial.tracks[1].placements[0].id);
    let new = s.project().tracks[1].placements[0];
    assert_eq!(change.after[0].1.id, new.id);
    assert_eq!(s.undo_step(), Some(change.step));
    assert_eq!(new.at, q(2, 1));
    let pcm = printed(&s, 1);
    assert_eq!(attack(pcm), 24_000);
    // The hit stops on the first frame after a second, inclusive.
    assert_eq!(pcm.len(), 72_002);
    assert_eq!(pcm[24_000], [0.7, 0.7]);
    let after = export(&mut s, &dir.0);
    for file in ["Mix.wav", "1 Group.wav", "3 Return.wav"] {
        let before = samples(&original.join(file));
        assert_eq!(attack(&before), 72_000); // 240 frames of export run-up.
        let mut expected = before;
        assert_eq!(expected.len(), 120_002);
        // With the release now inside a clip the Arrangement ends at
        // frame 120,002. The early file therefore has 240 silent frames
        // after its last sample, as well as its 240-frame run-up.
        expected.extend([[0.0, 0.0]; 240]);
        same(&expected, &samples(&after.join(file)));
    }
    s.act(Command::Undo);
    assert_eq!(s.project(), &initial);
    s.act(Command::Redo);
    assert_eq!(s.project().tracks[1].placements[0].id, new.id);
    s.act(Command::Nudge {
        track: 1,
        microseconds: 5_000,
    });
    let late = export(&mut s, &dir.0);
    assert_eq!(attack(&samples(&late.join("Mix.wav"))), 72_240);
}

#[test]
fn printing_two_tracks_keeps_distinct_lengths_and_one_undo() {
    let mut song = jam();
    song.tracks[0].placements[0].length = q(1, 4);
    song.tracks[1].placements[0].length = q(2, 1);
    let (mut s, _) = desk(song);
    let before = s.project().clone();
    bounce(&mut s, &[1, 0]);
    assert_eq!(s.project().sounds.len(), 2);
    assert_eq!(s.take_bounced().unwrap().after.len(), 2);
    assert!(printed(&s, 0).len() > 6_000, "the last hit must ring out");
    assert!(printed(&s, 1).len() >= 48_000);
    assert_ne!(printed(&s, 0).len(), printed(&s, 1).len());
    s.act(Command::Undo);
    assert_eq!(s.project(), &before);
}

fn recordings(dir: &Path) -> Vec<PathBuf> {
    let paths = fs::read_dir(dir)
        .expect("private folder")
        .flatten()
        .map(|entry| entry.path());
    paths
        .filter(|p| p.extension().is_some_and(|ext| ext == "wav"))
        .collect()
}

#[test]
fn a_bounce_survives_recovery_then_save_as_and_reopening_without_the_vault() {
    let dir = Folder::new("kept");
    let vault = Folder::new("unsaved");
    let (mut first, _) = desk(routed());
    first.keep_in(Vault::open(&vault.0).unwrap());
    bounce(&mut first, &[1]);
    let pcm = printed(&first, 1).to_vec();
    assert_eq!(recordings(&vault.0).len(), 1);
    same(&samples(&recordings(&vault.0)[0]), &pcm);
    first.settle();
    first.close();
    drop(first);

    let here = Vault::open(&vault.0).unwrap();
    let lost = here.lost().into_iter().next().unwrap().read().unwrap();
    let (mut second, _) = desk(Project::default());
    second.recover(lost).expect("fresh studio");
    wait(&mut second, |s| s.reads() == 0);
    assert_eq!(second.problem(), None);
    same(printed(&second, 1), &pcm);
    let path = dir.0.join("Kept.song");
    second.act(Command::SaveAs(path.clone()));
    wait(&mut second, |s| s.reads() == 0);
    assert_eq!(second.problem(), None);
    second.close();
    drop((second, here, vault));

    let (mut third, _) = desk(Project::default());
    third.act(Command::Open(path));
    wait(&mut third, |s| s.reads() == 0);
    assert_eq!(third.problem(), None);
    same(printed(&third, 1), &pcm);
}

// The worker posts its result before it reports 100. Do not call
// Studio::look yet. It could reject a stale request while its worker
// still owns an open file, or accept a completed one before Stop.
fn printed_but_not_collected(s: &Studio, dir: &Path) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while s.bouncing() != Some(100) {
        assert!(
            Instant::now() < deadline,
            "worker did not finish the bounce"
        );
        std::thread::yield_now();
    }
    assert_eq!(recordings(dir).len(), 1);
}

#[test]
fn stopping_a_completed_bounce_discards_the_waiting_recording() {
    let dir = Folder::new("late-stop");
    let (mut s, _) = desk(routed());
    s.keep_in(Vault::open(&dir.0).unwrap());
    let before = s.project().clone();
    s.act(choose(&s, &[1]));
    printed_but_not_collected(&s, &dir.0);
    s.act(Command::StopBounce);
    finish(&mut s);
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_name(), None);
    assert_eq!(s.problem(), None);
    assert!(s.take_bounced().is_none());
    assert_eq!(recordings(&dir.0), [] as [PathBuf; 0]);
}

#[test]
fn a_stopped_request_and_an_edit_even_if_undone_cannot_change_the_song() {
    let dir = Folder::new("cancel");
    let (mut s, room) = desk(routed());
    s.keep_in(Vault::open(&dir.0).unwrap());
    let held = room.hold_files();
    let before = s.project().clone();
    s.act(choose(&s, &[1]));
    assert_eq!(s.bounce_progress().as_deref(), Some("Bouncing 0%"));
    s.act(Command::StopBounce);
    assert_eq!(s.bounce_progress(), None);
    s.act(choose(&s, &[1]));
    s.act(Command::Tempo(q(100, 1)));
    s.act(Command::Undo);
    drop(held);
    printed_but_not_collected(&s, &dir.0);
    finish(&mut s);
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_name(), None);
    assert!(s.problem().unwrap().contains("changed"));
    assert_eq!(recordings(&dir.0), [] as [PathBuf; 0]);
    assert!(s.take_bounced().is_none());
    bounce(&mut s, &[1]);
    assert_eq!(recordings(&dir.0).len(), 1);
}

#[test]
fn opening_another_song_leaves_a_pending_bounce_behind() {
    let (mut s, room) = desk(routed());
    let held = room.hold_files();
    s.act(choose(&s, &[1]));
    let previous = s.opened();
    s.act(Command::New);
    assert_ne!(s.opened(), previous);
    drop(held);
    finish(&mut s);
    assert_eq!(s.undo_name(), None);
    assert!(s.take_bounced().is_none());
    assert!(s.project().sounds.is_empty());
    assert_eq!(s.problem(), None);
}

#[test]
fn the_tail_cannot_overwrite_a_neighbour_and_no_recordings_are_kept() {
    let dir = Folder::new("too-close");
    let mut project = routed();
    project.tracks[1].placements.push(Placement {
        at: q(4, 1),
        length: q(2, 1),
        ..Placement::default()
    });
    let (mut s, _) = desk(project);
    let initial = s.project().clone();
    s.keep_in(Vault::open(&dir.0).unwrap());
    s.act(choose(&s, &[1]));
    finish(&mut s);
    assert!(s.problem().unwrap().contains("Leave room"));
    assert_eq!(s.project(), &initial);
    assert_eq!(recordings(&dir.0), [] as [PathBuf; 0]);
    assert_eq!(s.undo_name(), None);
}

#[test]
fn a_broken_second_source_rolls_back_the_first_but_an_unselected_one_is_ignored() {
    let dir = Folder::new("missing");
    let mut song = routed();
    let file = Sound::new(
        Path::new("Absent.wav"),
        "24".repeat(32),
        (48_000, 48_000, 2),
    );
    let cut = Cut {
        reading: Reading::new(file.id, 0),
        number: 1,
        ..Cut::default()
    };
    song.sounds.push(file);
    song.clips.push(Clip {
        sounds: vec![cut],
        length: q(2, 1),
        numbers: 1,
        ..Clip::default()
    });
    song.tracks.push(Track {
        placements: vec![Placement {
            clip: 1,
            length: q(1, 1),
            ..Placement::default()
        }],
        ..Track::default()
    });
    let (mut s, _) = desk(song);
    s.keep_in(Vault::open(&dir.0).unwrap());
    let initial = s.project().clone();
    s.act(choose(&s, &[1, 3]));
    finish(&mut s);
    assert!(
        s.problems()
            .any(|p| p.contains("Nothing was bounced") && p.contains("Absent"))
    );
    assert_eq!(s.project(), &initial);
    assert_eq!(recordings(&dir.0), [] as [PathBuf; 0]);
    s.act(choose(&s, &[1]));
    finish(&mut s);
    assert_eq!(s.undo_name(), Some("Bounce in place"));
    assert_eq!(recordings(&dir.0).len(), 1);
    assert_eq!(s.project().tracks[3], initial.tracks[3]);
}

#[test]
fn a_missing_instrument_cannot_replace_the_notes_with_silence() {
    let mut song = routed();
    song.tracks[1].devices[0] =
        Device::plugin(project::Format::Clap, "test-absent", "Absent", true);
    let (mut s, _) = desk(song);
    let before = s.project().clone();
    s.act(choose(&s, &[1]));
    finish(&mut s);
    assert!(
        s.problems()
            .any(|message| message.contains("Nothing was bounced"))
    );
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_name(), None);
}

fn run(s: &mut Studio, room: &Rehearsal, buffers: usize) {
    for _ in 0..buffers {
        room.wait(960);
        s.look();
    }
}

#[test]
fn a_live_print_and_its_undo_keep_the_performance_in_time() {
    let (mut s, room) = desk(routed());
    let held = room.hold_files();
    s.act(Command::Play);
    run(&mut s, &room, 4);
    assert!(s.is_playing());
    s.act(choose(&s, &[1]));
    run(&mut s, &room, 6);
    assert_eq!(s.bouncing(), Some(0));
    drop(held);
    finish(&mut s);
    assert!(s.is_playing());
    assert_eq!(s.problem(), None);
    assert_eq!(s.undo_name(), Some("Bounce in place"));
    run(&mut s, &room, 115);
    let after = room.heard();
    assert_eq!(after.len(), 120_000);
    // Playback has both 240 frames of run-up and the 32-frame
    // technical wait of Drive. Only the export takes the latter off.
    assert_eq!(attack(&after), 72_032);
    s.act(Command::Undo);
    assert!(s.is_playing());
    s.act(Command::Stop);
    run(&mut s, &room, 20);
    drop(room.heard());
    s.act(Command::Play);
    run(&mut s, &room, 126);
    let original = room.heard();
    // The old graph has only been at rest 400 ms. A restart fades
    // it for exactly 256 frames before the new run can begin.
    assert_eq!(attack(&original), 72_288);
    same(&after, &original[256..120_256]);
    assert_eq!(s.problem(), None);
}

fn add(s: &mut Studio, file: &Path) {
    s.act(Command::AddSound {
        path: file.to_owned(),
        onto: project::Onto::New { at: q(0, 1) },
    });
    wait(s, |s| s.reads() == 0);
    assert_eq!(s.problem(), None);
}

#[test]
fn a_long_anchored_recording_from_disk_keeps_every_frame_after_bounce() {
    let folder = Folder::new("long-anchored");
    let source = folder.0.join("Long.wav");
    let mut frames = vec![[0.0, 0.0]; 24 * 48_000];
    for i in (0..frames.len()).step_by(27_000) {
        frames[i] = [0.5, -0.125];
    }
    fs::write(&source, sound::write(48_000, &frames)).unwrap();
    let (mut s, _) = desk(Project::default());
    add(&mut s, &source);
    let mut map = s.project().beat_anchors(0, 0).unwrap();
    map.insert(q(1, 1), 27_000).unwrap();
    s.act(Command::Edit(map.edit().unwrap()));
    wait(&mut s, |s| s.reads() == 0);
    assert_eq!(s.problem(), None);
    let original = export(&mut s, &folder.0);
    bounce(&mut s, &[0]);
    let new = s.project().tracks[0].placements[0];
    let cut = &s.project().clips[new.clip as usize].sounds[0];
    assert_eq!(cut.reading.map, None);
    let Some(Heard::Ready(printed)) = s.reading(cut) else {
        panic!("missing file")
    };
    assert!(printed.whole().is_none());
    assert_eq!(s.project().maps.len(), 1);
    let after = export(&mut s, &folder.0);
    let before = samples(&original.join("Mix.wav"));
    // On the anchor the new segment reads a little slower than
    // unity. Its unit-band filter has centre coefficient 0.93.
    assert_eq!(before[24_000], [0.465, -0.11625]);
    same(&before, &samples(&after.join("Mix.wav")));
    s.act(Command::Undo);
    assert_eq!(s.project().tracks[0].placements[0].clip, 0);
    assert!(s.project().clips[0].sounds[0].reading.map.is_some());
}

#[test]
fn equal_prints_on_two_tracks_and_a_second_bounce_use_one_file() {
    let folder = Folder::new("one-copy");
    let mut song = routed();
    let mut copy = song.tracks[1].clone();
    copy.id = Id::new();
    copy.name = "Other".into();
    copy.placements[0].id = Id::new();
    copy.devices.truncate(1);
    copy.devices[0].id = Id::new();
    copy.sends.clear();
    song.tracks.push(copy);
    let (mut s, _) = desk(song);
    s.keep_in(Vault::open(&folder.0).unwrap());
    bounce(&mut s, &[1, 3]);
    let files = recordings(&folder.0);
    assert_eq!(files.len(), 1);
    assert_eq!(s.project().sounds.len(), 1);
    let pcm = printed(&s, 1).to_vec();
    same(&pcm, printed(&s, 3));
    bounce(&mut s, &[1, 3]);
    assert_eq!(s.project().sounds.len(), 1);
    assert_eq!(recordings(&folder.0), files);
    same(&pcm, printed(&s, 1));
    assert_eq!(s.project().clips.last().unwrap().name, "Bounce Other");
}

#[test]
fn a_setting_cannot_turn_an_effect_into_an_instrument_or_the_reverse() {
    for (kind, says) in [("drive", true), ("kick", false)] {
        let mut song = routed();
        let settings = Settings::from_iter([("instrument".into(), says.into())]);
        song.tracks[1].devices[0] = Device::new(kind, settings);
        let (mut s, _room) = desk(song);
        s.act(choose(&s, &[1]));
        finish(&mut s);
        if kind == "drive" {
            assert_eq!(s.undo_name(), None);
            assert!(s.problem().unwrap().contains("Add an instrument"));
        } else {
            assert_eq!(s.undo_name(), Some("Bounce in place"));
            assert!(printed(&s, 1).iter().any(|frame| frame[0].abs() > 0.01));
        }
    }
}
