//! The input and output in this room are both simulated.

use project::{Edit, Project, Region, Track, Vault};
use rune::{Key, Mods};
use studio::{Command, Rehearsal, Studio};
use timing::Quarters;

use crate::{Desk, sounds::Folder, until};

const SMALL: (f32, f32) = (1064.0, 320.0);
const ROOM: (f32, f32) = (1320.0, 700.0);

fn q(n: u32) -> Quarters {
    Quarters::whole(n)
}

fn recorded(name: &str, size: (f32, f32)) -> (Folder, Desk) {
    let folder = Folder::new(name);
    let mut project = Project::default();
    for microphone in ["Voice", "Room"] {
        project.tracks.push(Track {
            name: microphone.into(),
            ..Track::default()
        });
    }
    let room = Rehearsal::default();
    let mut studio = Studio::new(project, Box::new(room.clone()));
    studio.keep_in(Vault::open(&folder.0).expect("vault"));
    for track in [0, 1] {
        let choice = studio.choices().get(track).cloned();
        studio.act(Command::Listen { track, choice });
        studio.look();
    }
    studio.act(Command::Edit(Edit::Loop(Region {
        at: q(0),
        length: q(4),
        on: true,
    })));
    studio.act(Command::PlayFrom(q(0)));
    for turn in 0..70 {
        if turn == 26 {
            room.lose(4800);
        } else {
            let input = if turn < 20 {
                [0.125, 0.25]
            } else {
                [-0.25, -0.125]
            };
            room.feed(&vec![input; 4800]);
        }
        studio.look();
    }
    studio.act(Command::Stop);
    room.wait(48_000);
    studio.look();
    let mut desk = Desk::around(studio, room, size);
    until(&mut desk, |d| d.screen.state.studio.can_capture());
    (folder, desk)
}

fn passes(name: &str, size: (f32, f32)) -> (Folder, Desk) {
    let (folder, mut desk) = recorded(name, size);
    desk.click("Capture");
    complete(&mut desk);
    desk.click("Show Arrangement");
    (folder, desk)
}

fn complete(desk: &mut Desk) {
    until(desk, |d| {
        let s = &d.screen.state.studio;
        !s.is_capturing() && s.reads() == 0 && !s.finishing_recording()
    });
    let song = desk.screen.state.studio.project();
    assert_eq!(
        song.comps.len(),
        2,
        "{:?}",
        desk.screen.state.studio.problem()
    );
    for comp in &song.comps {
        assert_eq!(comp.members[0].lanes.len(), 4);
        assert_eq!(comp.picks[0].pass, 2);
    }
}

#[test]
fn capture_waits_for_both_microphones_when_the_writer_is_held() {
    let (_folder, mut desk) = recorded("comp-held", ROOM);
    let room = desk.room.clone();
    let held = room.hold_files();
    desk.click("Capture");
    desk.wait(0);
    let s = &desk.screen.state.studio;
    assert!(s.is_capturing());
    assert!(s.project().comps.is_empty());
    assert!(s.project().tracks.iter().all(|t| t.placements.is_empty()));
    drop(held);
    complete(&mut desk);
    assert_eq!(desk.screen.state.studio.waiting_takes().count(), 0);
}

fn open(desk: &mut Desk) {
    let clip = desk.screen.state.studio.project().tracks[0].placements[0].clip as usize;
    desk.screen.state.show_notes(clip, false);
    desk.screen.frame(0.0);
    desk.key(Key::Command('k'), Mods::CMD);
    assert_eq!(desk.get("Take lanes").role, "dialog");
}

fn rect(desk: &Desk, key: &str) -> [f32; 4] {
    desk.screen
        .elements()
        .into_iter()
        .find(|v| v.key.as_deref() == Some(key))
        .expect(key)
        .rect
}

fn positions(song: &Project, track: usize) -> Vec<(Quarters, u64)> {
    let clip = &song.clips[song.tracks[track].placements[0].clip as usize];
    let (comp, _) = song.take_lanes(clip.id).expect("lanes");
    comp.picks.iter().map(|pick| (pick.at, pick.pass)).collect()
}

#[test]
fn a_swipe_is_one_choice_on_both_microphones() {
    let (_folder, mut desk) = passes("comp-swipe", ROOM);
    open(&mut desk);
    desk.click("Link with Room");
    let labels = desk.all();
    assert!(labels.iter().any(|(label, _)| label.contains("Pass 2,")
        && label.contains("100 ms lost")
        && label.contains("Voice")
        && label.contains("Room")));
    let before = desk.screen.state.studio.project().clone();
    assert_eq!(before.comps.len(), 1);
    let [x, y, width, height] = rect(&desk, "pass-wave-0");
    let y = y + height / 2.0;
    desk.screen.pointer_down(x + width * 0.75, y);
    desk.screen.pointer_move(x + width * 0.25, y);
    desk.screen.frame(0.0);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.screen.pointer_up(x + width * 0.25, y);
    desk.screen.frame(0.0);
    let announcements = desk.screen.take_announcements();
    assert!(
        announcements
            .iter()
            .any(|(s, _)| s.starts_with("Picked pass 1, 1.2 to 1.4.")
                && s.contains("Voice")
                && s.contains("Room")),
        "{announcements:?}"
    );
    for track in [0, 1] {
        let positions = positions(desk.screen.state.studio.project(), track);
        assert_eq!(positions, [(q(0), 2), (q(1), 0), (q(3), 2)]);
    }
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.get("Take lanes");
    desk.key(
        Key::Command('z'),
        Mods {
            shift: true,
            ..Mods::CMD
        },
    );
    assert_eq!(positions(desk.screen.state.studio.project(), 1).len(), 3);
    desk.click("Unlink this microphone");
    assert_eq!(desk.screen.state.studio.project().comps.len(), 2);
}

#[test]
fn every_control_fits_a_short_window() {
    let (_folder, mut desk) = passes("comp-small", SMALL);
    open(&mut desk);
    for (key, value) in desk.all() {
        if value.role == "button" || value.role == "dialog" {
            let [x, y, width, height] = value.bounds;
            assert!(
                x >= 0.0 && y >= 0.0 && x + width <= SMALL.0 && y + height <= SMALL.1,
                "{key} is outside the window at {:?}",
                value.bounds
            );
        }
    }
    desk.get("Close take lanes");
    desk.get("Move join earlier");
    desk.click("Next pass");
    assert!(
        desk.all()
            .iter()
            .any(|(key, v)| key.starts_with("Selected. Pass 4") && v.focused)
    );
}

#[test]
fn cancelling_or_clicking_keeps_the_whole_choice_and_the_song() {
    let (_folder, mut desk) = passes("comp-cancel", ROOM);
    open(&mut desk);
    let [x, y, width, height] = rect(&desk, "pass-wave-0");
    let (from, to, mid) = (x + width * 0.25, x + width * 0.75, y + height / 2.0);
    let before = desk.screen.state.studio.project().clone();
    let step = desk.screen.state.studio.undo_step();
    for escape in [false, true] {
        desk.screen.pointer_down(from, mid);
        desk.screen.pointer_move(to, mid);
        desk.screen.frame(0.0);
        if escape {
            desk.key(Key::Escape, Mods::NONE);
        } else {
            desk.screen.cancel_pointer();
            desk.screen.frame(0.0);
        }
        desk.screen.pointer_up(to, mid);
        desk.screen.frame(0.0);
        desk.get("Take lanes");
        assert!(
            desk.all()
                .iter()
                .any(|(label, _)| label.starts_with("Selected. Pass 3"))
        );
        assert_eq!(desk.screen.state.studio.project(), &before);
        assert_eq!(desk.screen.state.studio.undo_step(), step);
    }
    desk.screen.pointer_down(from, mid);
    desk.screen.pointer_up(from, mid);
    desk.screen.frame(0.0);
    assert!(
        desk.all()
            .iter()
            .any(|(label, _)| label.starts_with("Selected. Pass 1"))
    );
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.letter("p");
    assert_eq!(
        positions(desk.screen.state.studio.project(), 0),
        [(q(0), 0)]
    );
}

#[test]
fn choosing_and_comparing_from_the_keyboard_never_changes_the_other_microphone() {
    let (_folder, mut desk) = passes("comp-keys", ROOM);
    open(&mut desk);
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::End, Mods::NONE);
    let choices = desk.all();
    assert!(
        choices
            .iter()
            .any(|(label, v)| label.starts_with("Pick pass 4") && v.disabled)
    );
    desk.letter("p");
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.key(Key::Home, Mods::NONE);
    desk.key(Key::Command('4'), Mods::CMD);
    desk.get("Free 1/16");
    for _ in 0..4 {
        desk.key(Key::Right, Mods::NONE);
        desk.key(Key::Left, Mods::SHIFT);
    }
    let announcements = desk.screen.take_announcements();
    assert!(
        announcements
            .iter()
            .any(|(s, _)| s == "Selected pass 1, 1.2 to 1.4. Voice"),
        "{announcements:?}"
    );
    for (letter, which) in [("h", Some(0)), ("j", None)] {
        desk.letter(letter);
        until(&mut desk, |d| {
            let studio = &d.screen.state.studio;
            assert_eq!(studio.audition_problem(), None);
            studio.phrase_progress().is_some()
        });
        let studio = &desk.screen.state.studio;
        let heard = studio.auditioning_phrase().unwrap();
        assert_eq!((heard.pass, heard.start, heard.end), (which, q(1), q(3)));
        assert_eq!(studio.phrase_progress(), Some((0, 48_000)));
        assert!(!studio.is_playing());
        assert_eq!(studio.project(), &before);
    }
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.screen.state.studio.auditioning_phrase().is_none());
    desk.get("Take lanes");
    desk.letter("p");
    let song = desk.screen.state.studio.project();
    assert_eq!(positions(song, 0), [(q(0), 2), (q(1), 0), (q(3), 2)]);
    assert_eq!(positions(song, 1), [(q(0), 2)]);
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.find("Take lanes").is_none());
    assert!(
        desk.all()
            .iter()
            .any(|(label, v)| label.starts_with("Take lanes for ") && v.focused)
    );
}

#[test]
fn move_fade_and_slip_the_incoming_phrase_from_the_clips_menu() {
    let (_folder, mut desk) = passes("comp-join", ROOM);
    let voice = desk
        .clips()
        .into_iter()
        .find(|key| key.starts_with("Voice, "))
        .unwrap();
    desk.click(&voice);
    desk.click("Clip actions");
    desk.click("Take lanes");
    desk.key(Key::Home, Mods::NONE);
    for _ in 0..8 {
        desk.key(Key::Right, Mods::NONE);
    }
    desk.letter("p");
    desk.letter("[");
    assert!(desk.get("Move join earlier").disabled);
    desk.letter("]");
    desk.click("Move join earlier");
    let at = Quarters::new(7, 4).unwrap();
    assert_eq!(
        positions(desk.screen.state.studio.project(), 0),
        [(q(0), 2), (at, 0)]
    );
    desk.click("Lengthen crossfade to 2 frames");
    desk.click("Slip to one frame earlier");
    let song = desk.screen.state.studio.project();
    let clip = &song.clips[song.tracks[0].placements[0].clip as usize];
    let lane = song.take_lanes(clip.id).unwrap().1.pass(0).unwrap();
    let cut = &clip.sounds[1];
    assert_eq!(cut.reading.from.as_whole(), Some(lane.from + 41_999));
    assert!(cut.crossfade.is_some());
    assert_eq!(cut.reading.fade_in, project::Exact::new(2, 48_000).unwrap());
    desk.click("Close take lanes");
    assert!(desk.get("Clip actions").focused);
}

fn different_files(folder: &Folder, count: u16) -> (std::path::PathBuf, Vec<project::Id>) {
    use project::{
        Clip, Comp, Cut, Exact, Id, Pick, Placement, Reading, Sound, TakeLane, TakeLanes,
    };
    let path = folder.0.join("Microphones.song");
    std::fs::create_dir(folder.0.join("Sounds")).expect("media");
    let mut song = Project::default();
    let mut clip = Clip {
        name: "Voice".into(),
        length: q(4),
        ..Clip::default()
    };
    let run = Id::new();
    let mut member = TakeLanes {
        clip: clip.id,
        ..TakeLanes::default()
    };
    let mut ids = Vec::new();
    for n in 0..count {
        let level = f32::from(n + 1) / 16.0;
        let wave = sound::write(48_000, &vec![[level, -level]; 96_000]);
        let mut file = Sound::new(
            "Voice.wav".as_ref(),
            sound::hash(&wave),
            (48_000, 96_000, 2),
        );
        file.recorded = Some((run, i64::from(n) * 96_000));
        std::fs::write(file.beside(&path).expect("media"), wave).expect("WAV");
        ids.push(file.id);
        member.lanes.push(TakeLane {
            pass: u64::from(n),
            sound: file.id,
            at: q(0),
            end: q(4),
            from: 0,
            to: 96_000,
            ..TakeLane::default()
        });
        song.sounds.push(file);
    }
    let mut reading = Reading::new(ids[0], 0);
    reading.to = Some(Exact::whole(96_000));
    clip.sounds.push(Cut {
        reading,
        ..Cut::default()
    });
    song.clips.push(clip.numbered());
    song.comps.push(Comp {
        length: q(4),
        picks: vec![Pick::new(q(0), 0)],
        members: vec![member],
        ..Comp::default()
    });
    song.tracks.push(Track {
        name: "Voice".into(),
        placements: vec![Placement {
            length: q(4),
            ..Placement::default()
        }],
        ..Track::default()
    });
    std::fs::write(&path, song.to_text()).expect("song");
    (path, ids)
}

#[test]
fn a_pass_in_its_own_file_has_a_wave_only_while_needed() {
    use studio::Reading;
    let folder = Folder::new("comp-files");
    let (path, ids) = different_files(&folder, 12);
    let mut desk = Desk::with(Project::default(), ROOM);
    desk.screen.state.act(Command::Open(path));
    desk.read();
    let before = desk.screen.state.studio.project().clone();
    assert!(matches!(
        desk.screen.state.studio.reading_id(ids[0]),
        Some(Reading::Ready(_))
    ));
    assert!(desk.screen.state.studio.reading_id(ids[1]).is_none());
    open(&mut desk);
    desk.read();
    assert!(matches!(
        desk.screen.state.studio.reading_id(ids[1]),
        Some(Reading::Ready(_))
    ));
    assert!(desk.screen.state.studio.reading_id(ids[11]).is_none());
    desk.key(Key::End, Mods::NONE);
    desk.read();
    assert!(matches!(
        desk.screen.state.studio.reading_id(ids[11]),
        Some(Reading::Ready(_))
    ));
    assert!(desk.screen.state.studio.reading_id(ids[1]).is_none());
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.letter("p");
    desk.click("Close take lanes");
    desk.read();
    assert_eq!(
        positions(desk.screen.state.studio.project(), 0),
        [(q(0), 11)]
    );
    assert!(matches!(
        desk.screen.state.studio.reading_id(ids[11]),
        Some(Reading::Ready(_))
    ));
    assert!(desk.screen.state.studio.reading_id(ids[10]).is_none());
}

#[test]
fn correcting_an_anchor_in_the_window_keeps_the_pass_and_both_microphones() {
    let (_folder, mut desk) = passes("comp-anchored", ROOM);
    open(&mut desk);
    desk.click("Link with Room");
    desk.key(Key::Escape, Mods::NONE);
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Command('b'), Mods::CMD);
    desk.get("Beat anchors");
    assert!(
        desk.all()
            .iter()
            .any(|(name, _)| name.starts_with("2 linked microphones"))
    );
    assert!(desk.find("Make independent").is_none());
    assert!(desk.find("Link selected").is_none());
    desk.letter("]");
    desk.letter("]");
    let frame = "Anchor frame";
    assert!(
        desk.get(frame).value.ends_with("frame 192000"),
        "{}",
        desk.get(frame).value
    );
    desk.key(Key::Left, Mods::NONE);
    desk.key(Key::Enter, Mods::NONE);
    desk.get("Keep each phrase inside its recorded pass");
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.get("Beat anchors");
    desk.key(Key::Right, Mods::NONE);
    desk.key(Key::Right, Mods::NONE);
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.find("Beat anchors").is_none());
    let after = desk.screen.state.studio.project();
    let map = &after.maps[0];
    assert_eq!(map.points[2].frame, 192_001);
    for track in &after.tracks {
        let clip = &after.clips[track.placements[0].clip as usize];
        assert_eq!(clip.sounds[0].reading.map, Some(map.id));
    }
    desk.key(Key::Command('z'), Mods::CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn save_as_then_lose_the_originals_and_pick_a_pass_that_never_played() {
    let destination = Folder::new("comp-copy");
    let copy = destination.0.join("Pick later.song");
    let (path, ids) = {
        let original = Folder::new("comp-originals");
        let (path, ids) = different_files(&original, 12);
        let mut desk = Desk::with(Project::default(), ROOM);
        desk.screen.state.act(Command::Open(path.clone()));
        desk.read();
        assert!(desk.screen.state.studio.reading_id(ids[11]).is_none());
        desk.screen.state.act(Command::SaveAs(copy.clone()));
        until(&mut desk, |d| {
            d.screen.state.studio.path() == Some(&copy) && !d.screen.state.studio.is_unsaved()
        });
        (path, ids)
    };
    assert!(!path.exists());
    let mut desk = Desk::with(Project::default(), ROOM);
    desk.screen.state.act(Command::Open(copy.clone()));
    desk.read();
    let song = desk.screen.state.studio.project();
    assert_eq!(song.sounds.len(), 12);
    for sound in &song.sounds {
        let wav = std::fs::read(sound.beside(&copy).unwrap()).unwrap();
        assert_eq!(sound::hash(&wav), sound.hash);
    }
    assert!(desk.screen.state.studio.reading_id(ids[11]).is_none());
    open(&mut desk);
    desk.key(Key::End, Mods::NONE);
    desk.read();
    desk.letter("p");
    desk.click("Close take lanes");
    desk.read();
    let s = &desk.screen.state.studio;
    assert_eq!(positions(s.project(), 0), [(q(0), 11)]);
    assert!(matches!(
        s.reading_id(ids[11]),
        Some(studio::Reading::Ready(_))
    ));
    assert_eq!(s.problem(), None);
}
