//! Saving and loading one sound through ordinary studio commands.

use std::path::Path;

use project::{Id, Layer, RackPreset, racks::EFFECT};
use studio::{RackFile, RackResult};

use super::*;

fn with_rack() -> (Project, Id) {
    let mut p = bass();
    let layer = Layer::new("Colour");
    let header = Device::rack(EFFECT, vec![layer.clone()]);
    let id = header.id;
    p.tracks[1]
        .devices
        .extend([header, half().inside(&layer), half()]);
    (p, id)
}

fn save(rack: Id, at: &Path) -> Command {
    Command::RackFile(RackFile::Save {
        rack,
        path: at.to_owned(),
    })
}

fn load(on: Option<Id>, at: &Path) -> Command {
    Command::RackFile(RackFile::Load {
        on,
        path: at.to_owned(),
    })
}

fn done(studio: &mut Studio) -> Option<RackResult> {
    let until = Instant::now() + Duration::from_secs(20);
    while studio.rack_file().is_some() {
        assert!(Instant::now() < until, "rack file worker");
        studio.look();
        std::thread::yield_now();
    }
    studio.take_rack_result()
}

fn preset(at: &Path) -> Id {
    let (p, rack) = with_rack();
    let (file, _) = p.rack_preset(rack, &HashMap::new()).expect("sound");
    file.save(at).expect("written");
    rack
}

#[test]
fn the_sound_gets_the_latest_knob_but_the_song_still_hears_the_editor() {
    let folder = Folder::new("rack-editor");
    let song = folder.0.join("Before.song");
    let path = folder.0.join("Bass.rack");
    let (p, header) = with_rack();
    let (mut s, _room, rack) = studio(p);
    let numbers = rack.wanted();
    assert_eq!(numbers.len(), 2);
    let (inside, outside) = (numbers[0], numbers[1]);
    for number in numbers {
        rack.start(number, 0);
        rack.inside().remembers.insert(number, Memory::of(b"old"));
    }
    s.look();
    s.act(Command::SaveAs(song.clone()));
    assert!(!s.is_unsaved());
    let next = Memory::of(b"turned");
    rack.inside().remembers.insert(inside, next.clone());
    rack.inside().silent.push(outside);
    let before = s.project().clone();
    s.act(save(header, &path));
    assert_eq!(
        done(&mut s),
        Some(RackResult::Saved {
            rack: header,
            path: path.clone(),
            left: vec![],
            stored: vec![],
        })
    );
    assert_eq!(s.project(), &before);
    assert_eq!(s.path(), Some(song.as_path()));
    assert_eq!(s.undo_name(), None);
    assert!(!s.is_unsaved());
    assert_eq!(s.problem(), None);
    let preset = RackPreset::open(&path).unwrap();
    assert_eq!(preset.devices()[1].settings["state"], "dHVybmVk");
    let old = open(&song).unwrap().project.plug_in(&mut 1);
    assert_eq!(old[0].1, Memory::of(b"old"));
    rack.say(Heard::Remembers(inside, next));
    s.look();
    assert!(s.is_unsaved());
    s.act(save(header, &path));
    assert!(done(&mut s).is_some());
    assert!(s.is_unsaved());
}

#[test]
fn a_starting_silent_or_vanished_plugin_cannot_replace_a_good_rack() {
    let folder = Folder::new("rack-no-answer");
    let path = folder.0.join("Colour.rack");
    preset(&path);
    let before = fs::read(&path).unwrap();
    let (p, header) = with_rack();
    let (mut s, _room, rack) = studio(p);
    let inside = rack.wanted()[0];
    s.act(save(header, &path));
    assert_eq!(done(&mut s), None);
    assert!(s.problems().any(|why| why.contains("started")));
    rack.start(inside, 0);
    s.look();
    // Running when the request was made, then not in either list.
    for silent in [false, true] {
        if silent {
            rack.inside().silent.push(inside);
            rack.inside().remembers.insert(inside, Memory::of(b"stale"));
        }
        s.act(save(header, &path));
        assert_eq!(done(&mut s), None);
        assert!(
            s.problems()
                .any(|why| why.contains("Half") && why.contains("settings"))
        );
        assert_eq!(fs::read(&path).unwrap(), before);
        assert!(!folder.0.join("Colour.rack.bak").exists());
    }
    rack.inside().silent.clear();
    rack.inside().remembers.insert(inside, Memory::of(b""));
    s.act(save(header, &path));
    assert!(done(&mut s).is_some());
    assert!(s.problems().all(|why| !why.contains("did not return")));
    assert_eq!(fs::read(folder.0.join("Colour.rack.bak")).unwrap(), before);
}

#[test]
fn a_missing_plugin_keeps_its_bytes_and_two_new_workers_get_them_on_the_first_request() {
    let folder = Folder::new("rack-missing");
    let path = folder.0.join("Colour.rack");
    let (mut p, header) = with_rack();
    p.tracks[1].devices[2]
        .settings
        .insert("state".into(), "c2VlZA==".into());
    let mut missing = Studio::new(p, Box::<Rehearsal>::default());
    missing.act(save(header, &path));
    assert_eq!(
        done(&mut missing),
        Some(RackResult::Saved {
            rack: header,
            path: path.clone(),
            left: vec![],
            stored: vec!["Half".into()]
        })
    );
    assert!(!missing.is_unsaved());
    let (mut other, _room, rack) = studio(bass());
    let target = other.project().tracks[1].id;
    let mut racks = vec![];
    for count in 1..=2 {
        other.act(load(Some(target), &path));
        let Some(RackResult::Loaded {
            rack: fresh,
            on,
            path: from,
        }) = done(&mut other)
        else {
            panic!("failed: {:?}", other.problem());
        };
        assert_eq!(on, Some(target));
        assert_eq!(path, from);
        assert_ne!(header, fresh);
        assert!(!racks.contains(&fresh));
        racks.push(fresh);
        assert_eq!(other.undo_name(), Some("Load rack"));
        let wanted = rack.inside().wanted.clone();
        assert_eq!(wanted.len(), count);
        assert_eq!(wanted[count - 1].memory, Some(Memory::of(b"seed")));
    }
    let numbers = rack.wanted();
    assert_ne!(numbers[0], numbers[1]);
    let new = Memory::of(b"new second sound");
    rack.say(Heard::Remembers(numbers[1], new.clone()));
    other.look();
    other.act(Command::Undo);
    assert_eq!(rack.wanted(), numbers[..1]);
    other.act(Command::Redo);
    assert_eq!(rack.wanted(), numbers);
    assert_eq!(rack.inside().wanted[1].memory, Some(new));
    assert_eq!(rack.inside().wanted[0].memory, Some(Memory::of(b"seed")));
}

#[test]
fn loading_a_rack_does_not_follow_an_edit_or_an_open_into_the_wrong_song() {
    let folder = Folder::new("rack-old-job");
    let path = folder.0.join("Colour.rack");
    preset(&path);
    let (mut s, _room, rack) = studio(bass());
    s.act(load(None, &path));
    s.act(Command::New);
    assert_eq!(done(&mut s), None);
    assert_eq!(s.project(), &Project::default());
    assert!(!s.is_unsaved());
    s.act(load(None, &path));
    s.act(Command::Edit(Edit::AddTrack));
    assert_eq!(done(&mut s), None);
    assert!(s.problems().any(|why| why.contains("song changed")));
    assert_eq!(s.project().tracks.len(), 1);
    assert_eq!(s.project().tracks[0].devices.len(), 1);
    assert_eq!(s.project().tracks[0].devices[0].kind, "bass");
    assert_eq!(rack.wanted(), Vec::<u64>::new());
}

#[test]
fn the_last_message_of_a_stopped_worker_survives_a_preset_save_at_close() {
    let folder = Folder::new("rack-leaving");
    let path = folder.0.join("Leaving.rack");
    let (p, rack) = with_rack();
    let (mut s, _room, host) = studio(p);
    let n = host.wanted()[0];
    host.start(n, 0);
    s.look();
    host.say(Heard::Remembers(n, Memory::of(b"kept")));
    host.stop(n, "stopped for this test");
    s.act(save(rack, &path));
    s.close();
    let file = RackPreset::open(&path).unwrap();
    assert_eq!(file.devices()[1].settings["state"], "a2VwdA==");
    assert!(s.is_unsaved());
}

#[test]
fn a_failed_or_cancelled_read_never_becomes_an_undo_step() {
    let folder = Folder::new("rack-error");
    let path = folder.0.join("Mistake.rack");
    fs::write(&path, b"{}").unwrap();
    let (mut s, _room, rack) = studio(bass());
    let before = s.project().clone();
    let current = before.tracks[0].id;
    s.act(load(Some(current), &path));
    assert_eq!(done(&mut s), None);
    assert!(
        s.rack_file_problem()
            .is_some_and(|why| why.contains("Mistake.rack"))
    );
    fs::remove_file(&path).unwrap();
    preset(&path);
    s.act(load(Some(Id::new()), &path));
    assert_eq!(done(&mut s), None);
    assert!(s.connection_problem().is_some());
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_name(), None);
    assert_eq!(rack.wanted(), Vec::<u64>::new());
    s.act(load(Some(current), &path));
    s.close();
    assert_eq!(done(&mut s), None);
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_name(), None);
    assert_eq!(rack.wanted(), Vec::<u64>::new());
}

fn delayed() -> (Project, Id) {
    let mut p = bass();
    // The selector at 24 closes the only chain, so hearing a single
    // sample after the old graph has gone would be a missed change.
    let mut layer = Layer::new("Late");
    layer.selector = [30, 127];
    let mut header = Device::rack(EFFECT, vec![layer.clone()]);
    let id = header.id;
    header.settings.insert("selector".into(), 24.into());
    let mut delay = Device::new("lookahead", project::Settings::new());
    delay.settings.insert("frames".into(), 6_144.into());
    p.tracks[1].devices.extend([header, delay.inside(&layer)]);
    (p, id)
}

#[test]
fn a_later_turn_or_second_request_cannot_change_the_file_being_written() {
    let folder = Folder::new("rack-later");
    let path = folder.0.join("Late.rack");
    let other = folder.0.join("Other.rack");
    let (p, rack) = delayed();
    let (mut s, _room, _) = studio(p);
    s.act(save(rack, &path));
    s.act(Command::Edit(Edit::set(rack, "selector", 36)));
    s.act(save(rack, &other));
    assert!(
        s.rack_file_problem()
            .is_some_and(|why| why.contains("Wait"))
    );
    let saved = done(&mut s);
    assert!(
        matches!(saved, Some(RackResult::Saved { rack: id, path: ref at, .. }) if id == rack && at == &path)
    );
    assert!(!other.exists());
    assert_eq!(
        RackPreset::open(&path).unwrap().devices()[0].settings["selector"],
        24
    );
    assert_eq!(s.project().tracks[1].devices[1].settings["selector"], 36.0);
    assert!(s.is_unsaved());
    s.act(Command::Undo);
    assert_eq!(s.project().tracks[1].devices[1].settings["selector"], 24);
}

#[test]
fn recall_during_play_survives_undo_redo_and_recovery() {
    let dir = Folder::new("rack-recover");
    let path = dir.0.join("Late.rack");
    let (p, rack) = delayed();
    p.rack_preset(rack, &HashMap::new())
        .unwrap()
        .0
        .save(&path)
        .unwrap();
    let dry = bass();
    let track = dry.tracks[1].id;
    let (mut s, room, _) = studio(dry.clone());
    s.keep_in(project::Vault::open(&dir.0).unwrap());
    s.act(Command::Play);
    wait(&mut s, &room, 24_000);
    assert!(room.heard().iter().flatten().any(|x| x.abs() > 0.01));
    s.act(load(Some(track), &path));
    let Some(RackResult::Loaded { rack: new, .. }) = done(&mut s) else {
        panic!("{:?}", s.problem());
    };
    assert_ne!(new, rack);
    let wet = s.project().clone();
    assert_eq!(wet.tracks[1].devices[1].id, new);
    assert_eq!(wet.tracks[1].devices[2].settings["frames"], 6_144);
    assert_eq!(s.undo_name(), Some("Load rack"));
    let silent = |s: &mut Studio| {
        wait(s, &room, 48_000);
        drop(room.heard());
        wait(s, &room, 48_000);
        let heard = room.heard();
        assert_eq!(heard.len(), 48_000);
        assert!(heard.iter().flatten().all(|x| *x == 0.0));
        assert!(s.is_playing());
    };
    silent(&mut s);
    s.act(Command::Undo);
    assert_eq!(s.project(), &dry);
    wait(&mut s, &room, 48_000);
    assert!(s.is_playing());
    assert!(peak(&mut s, &room) > 0.01);
    s.act(Command::Redo);
    silent(&mut s);
    assert_eq!(s.project(), &wet);
    assert_eq!(s.problem(), None);
    assert!(s.is_playing());
    s.act(Command::Stop);
    s.settle();
    s.close();
    drop(s);
    fs::remove_file(&path).unwrap();
    let vault = project::Vault::open(&dir.0).unwrap();
    let lost = vault.lost().into_iter().next().unwrap().read().unwrap();
    assert_eq!(lost.project, wet);
}

#[test]
fn load_and_save_keep_a_later_plugin_device_without_sending_it_to_the_host() {
    let folder = Folder::new("rack-later");
    let path = folder.0.join("Later.rack");
    let copy = folder.0.join("Copy.rack");
    let (mut p, header) = with_rack();
    let device = &mut p.tracks[1].devices[2];
    device.sound = 2;
    device.settings.insert("state".into(), "c2VlZA==".into());
    let expected = device.settings.clone();
    p.rack_preset(header, &HashMap::new())
        .unwrap()
        .0
        .save(&path)
        .unwrap();
    let (mut s, _room, rack) = studio(bass());
    let on = s.project().tracks[1].id;
    s.act(load(Some(on), &path));
    let Some(RackResult::Loaded { rack: fresh, .. }) = done(&mut s) else {
        panic!("failed: {:?}", s.problem());
    };
    assert_eq!(rack.wanted(), Vec::<u64>::new());
    s.act(save(fresh, &copy));
    assert!(matches!(done(&mut s), Some(RackResult::Saved { .. })));
    let saved = RackPreset::open(&copy).unwrap();
    let missing = &saved.devices()[1];
    assert_eq!(missing.sound, 2);
    assert_eq!(missing.settings, expected);
    s.act(Command::Undo);
    s.act(Command::Redo);
    assert_eq!(rack.wanted(), Vec::<u64>::new());
}
