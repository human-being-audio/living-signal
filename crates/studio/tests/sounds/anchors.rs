//! Originals travel with a song and its take, including through a
//! restart between Stop and Capture. No sound card is used.

use super::{
    Command, Duration, Folder, Frame, Instant, Onto, Path, Rehearsal, START, Studio, Vault, add,
    empty, fs, q, read, studio,
};
use studio::{Buffer, Gesture, Venue};

fn follow(s: &mut Studio, beat: timing::Quarters, frame: u64) {
    let mut d = s.project().beat_anchors(0, 0).expect("a recording");
    d.insert(beat, frame).expect("a point in it");
    s.act(Command::Edit(d.edit().expect("can follow")));
    read(s);
    assert_eq!(s.problem(), None);
    assert_eq!(s.undo_name(), Some("Beat anchors"));
}

fn tick(s: &mut Studio, room: &Rehearsal, blocks: usize) {
    for _ in 0..blocks {
        room.wait(256);
        s.look();
    }
}

fn export(s: &mut Studio, path: &Path) {
    fs::create_dir(path).expect("a fresh directory");
    s.act(Command::Export(path.to_owned()));
    let before = Instant::now();
    while s.exporting().is_some() {
        assert!(before.elapsed() < Duration::from_secs(30), "never finished");
        std::thread::sleep(Duration::from_millis(5));
        s.look();
    }
}

fn same(a: &[Frame], b: &[Frame]) {
    assert_eq!(a.len(), b.len());
    let mismatch = a
        .iter()
        .zip(b)
        .position(|(x, y)| x.map(f32::to_bits) != y.map(f32::to_bits));
    assert_eq!(mismatch, None);
}

#[test]
fn launch_recover_capture_reopen_and_export_all_read_the_same_clock() {
    let folder = Folder::new("anchors-kept");
    let vault = Folder::new("anchors-vault");
    let (path, pcm) = folder.noise("Voice.wav", 81, 96_000);
    let mut room = Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let mut first = Studio::new(empty(), Box::new(room.clone()));
    first.keep_in(Vault::open(&vault.0).unwrap());
    add(&mut first, &path, Onto::Slot { track: 0, row: 0 });
    follow(&mut first, q(2, 1), 51_000);
    let maps = first.project().maps.clone();
    let saved = folder.0.join("Launch.song");
    first.act(Command::SaveAs(saved));
    read(&mut first);
    assert_eq!(first.problem(), None);
    fs::remove_file(&path).unwrap();
    first.act(Command::Perform(Gesture::LaunchScene(0)));
    tick(&mut first, &room, 390);
    let heard = room.heard();
    assert_eq!(heard.len(), 99_840);
    assert_ne!(heard[24_000], pcm[24_000]);
    assert!(
        heard
            .chunks(256)
            .all(|part| part.iter().any(|f| f[0].abs() > 0.01))
    );
    first.act(Command::Stop);
    tick(&mut first, &room, 100);
    assert!(first.can_capture());
    first.settle();
    first.close();
    drop(first);

    let vault = Vault::open(&vault.0).unwrap();
    let lost = vault.lost().into_iter().next().unwrap().read().unwrap();
    let (mut second, _) = studio(empty());
    second.recover(lost).expect("fresh studio");
    read(&mut second);
    assert_eq!(second.problem(), None);
    assert_eq!(second.project().maps, maps);
    assert!(second.can_capture());
    second.act(Command::Capture);
    assert_eq!(second.undo_name(), Some("Capture"));
    assert_eq!(second.project().tracks[0].placements[0].clip, 0);
    let captured = folder.0.join("Take.song");
    second.act(Command::SaveAs(captured.clone()));
    read(&mut second);
    assert_eq!(second.problem(), None);

    let (mut third, _) = studio(empty());
    third.act(Command::Open(captured));
    read(&mut third);
    assert_eq!(third.problem(), None);
    assert_eq!(third.project().maps, maps);
    export(&mut third, &folder.0.join("render"));
    assert_eq!(third.problem(), None);
    let mix = fs::read(third.exported().unwrap().join("Mix.wav")).unwrap();
    let mix = sound::Recording::read(&mix).unwrap();
    same(&mix.frames[..96_000], &heard[..96_000]);
}

#[test]
fn the_player_and_a_refused_export_name_the_too_fast_recording() {
    let folder = Folder::new("anchors-fast");
    let (path, _) = folder.noise("Hat.wav", 91, 96_000);
    let mut room = Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let mut studio = Studio::new(empty(), Box::new(room.clone()));
    add(&mut studio, &path, START);
    follow(&mut studio, q(1, 8), 48_000);
    studio.act(Command::Play);
    tick(&mut studio, &room, 40);
    let problem = studio.problem().expect("the silence has a reason");
    assert!(
        problem.contains("Hat") && problem.contains("eight"),
        "{problem}"
    );
    studio.act(Command::Stop);
    tick(&mut studio, &room, 100);
    // A new window cannot pass on the strength of the playback warning.
    let song = folder.0.join("Fast.song");
    studio.act(Command::SaveAs(song.clone()));
    read(&mut studio);
    let (mut studio, _) = self::studio(empty());
    studio.act(Command::Open(song));
    read(&mut studio);
    assert_eq!(studio.problem(), None);
    let into = folder.0.join("render");
    export(&mut studio, &into);
    assert!(studio.exported().is_none());
    assert_eq!(fs::read_dir(&into).unwrap().count(), 0);
    let problem = studio.problem().expect("the refusal has a reason");
    assert!(
        problem.contains("Hat") && problem.contains("eight"),
        "{problem}"
    );
}

#[test]
fn two_silent_files_have_two_distinct_warnings_once_each() {
    let folder = Folder::new("anchors-warnings");
    let (one, _) = folder.noise("Top.wav", 21, 96_000);
    let (two, _) = folder.noise("Bottom.wav", 22, 96_000);
    let mut room = Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let mut studio = Studio::new(empty(), Box::new(room.clone()));
    add(&mut studio, &one, START);
    add(
        &mut studio,
        &two,
        Onto::At {
            track: 1,
            at: q(0, 1),
        },
    );
    let mut draft = studio.project().beat_anchors(0, 0).unwrap();
    draft.link(&[0, 1]).unwrap();
    draft.insert(q(1, 8), 48_000).unwrap();
    studio.act(Command::Edit(draft.edit().unwrap()));
    studio.act(Command::Play);
    tick(&mut studio, &room, 60);
    for name in ["Top", "Bottom"] {
        let count = studio
            .problems()
            .filter(|words| words.contains(name) && words.contains("eight"))
            .count();
        assert_eq!(count, 1, "{name}");
    }
}

#[test]
fn a_learned_slice_survives_recovery_and_capture_and_plays_the_original_hit() {
    use project::{Does, Edit};
    use studio::{Midi, SliceBy};
    use touch::Velocity;
    let folder = Folder::new("slice-kept");
    let vault = Folder::new("slice-vault");
    let (path, pcm) = folder.noise("Snare.wav", 31, 96_000);
    let mut room = Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let mut first = Studio::new(empty(), Box::new(room.clone()));
    first.keep_in(Vault::open(&vault.0).unwrap());
    add(&mut first, &path, START);
    let selected = [(0, first.project().tracks[0].placements[0])];
    let mut draft = first.slices(&selected).unwrap();
    draft.suggest(SliceBy::Grid(q(1, 1))).unwrap();
    first.act(Command::Edit(draft.edit(&first).unwrap()));
    assert_eq!(first.problem(), None);
    let bank = first.project().banks[0].clone();
    let does = Does::Hit(bank.pads[2].id);
    let midi = Midi::NoteOn {
        channel: 2,
        key: 48,
        velocity: Velocity::from_7_bits(119),
    };
    first.act(Command::Learn(Some(does)));
    first.controller().say(midi);
    first.look();
    assert_eq!(first.trigger(does), Some(midi.trigger()));
    first.act(Command::SaveAs(folder.0.join("Before.song")));
    read(&mut first);
    fs::remove_file(&path).unwrap();
    first.controller().say(midi);
    first.look();
    tick(&mut first, &room, 210);
    assert_eq!(first.problem(), None);
    let heard = room.heard();
    same(&heard[..23_936], &pcm[48_000..71_936]);
    assert!(
        heard[24_000..]
            .iter()
            .all(|frame| frame.map(f32::to_bits) == [0; 2])
    );
    first.act(Command::Stop);
    tick(&mut first, &room, 100);
    assert!(first.can_capture());
    first.settle();
    first.close();
    drop(first);
    let lost = Vault::open(&vault.0)
        .unwrap()
        .lost()
        .into_iter()
        .next()
        .unwrap()
        .read()
        .unwrap();
    let (mut second, _) = studio(empty());
    second.recover(lost).expect("fresh studio");
    read(&mut second);
    assert_eq!(second.project().banks[0], bank);
    assert_eq!(second.trigger(does), Some(midi.trigger()));
    second.act(Command::Capture);
    assert_eq!(second.undo_name(), Some("Capture"));
    second.act(Command::Edit(Edit::RemoveBank(bank.id)));
    assert_eq!(second.trigger(does), None);
    let song = folder.0.join("Captured.song");
    second.act(Command::SaveAs(song.clone()));
    read(&mut second);
    let (mut third, _) = studio(empty());
    third.act(Command::Open(song));
    read(&mut third);
    assert_eq!(third.problem(), None);
    assert!(third.project().banks.is_empty());
    export(&mut third, &folder.0.join("slice-render"));
    assert_eq!(third.problem(), None);
    let mix = fs::read(third.exported().unwrap().join("Mix.wav")).unwrap();
    let mix = sound::Recording::read(&mix).unwrap();
    same(&mix.frames[..23_936], &pcm[48_000..71_936]);
    assert!(
        mix.frames[24_000..48_000]
            .iter()
            .all(|frame| frame.map(f32::to_bits) == [0; 2])
    );
}

#[test]
fn recovery_and_save_as_keep_a_broken_bank_and_its_clock_inactive() {
    use project::{Does, Project};
    use serde_json::{Value, json};
    use studio::{Midi, SliceBy};
    use touch::Velocity;
    let folder = Folder::new("damaged-list");
    let vault = Folder::new("damaged-list-vault");
    let (source, _) = folder.noise("Clap.wav", 71, 96_000);
    let (mut make, _) = studio(empty());
    add(&mut make, &source, START);
    follow(&mut make, q(1, 1), 25_000);
    let mut draft = make
        .slices(&[(0, make.project().tracks[0].placements[0])])
        .unwrap();
    draft.suggest(SliceBy::Grid(q(1, 1))).unwrap();
    make.act(Command::Edit(draft.edit(&make).unwrap()));
    let does = Does::Hit(make.project().banks[0].pads[1].id);
    make.act(Command::Learn(Some(does)));
    make.controller().say(Midi::NoteOn {
        channel: 2,
        key: 48,
        velocity: Velocity::from_7_bits(110),
    });
    make.look();
    assert!(make.trigger(does).is_some());
    let song = folder.0.join("Clap.song");
    make.act(Command::SaveAs(song.clone()));
    read(&mut make);
    drop(make);
    let mut file: Value = serde_json::from_slice(&fs::read(&song).unwrap()).unwrap();
    for name in ["maps", "banks"] {
        file[name] = file[name][0].take();
        assert!(file[name].is_object());
    }
    file["needs"] = json!("future");
    fs::write(&song, file.to_string()).unwrap();
    let (mut first, _) = studio(empty());
    first.keep_in(Vault::open(&vault.0).unwrap());
    first.act(Command::Open(song));
    read(&mut first);
    assert!(first.trigger(does).is_none());
    first.act(Command::Tempo(q(156, 1)));
    first.close();
    drop(first);
    let lost = Vault::open(&vault.0)
        .unwrap()
        .lost()
        .into_iter()
        .next()
        .unwrap()
        .read()
        .unwrap();
    let (mut second, _) = studio(empty());
    second.recover(lost).expect("fresh studio");
    read(&mut second);
    assert!(second.trigger(does).is_none());
    let other = folder.0.join("Rescued.song");
    second.act(Command::SaveAs(other.clone()));
    read(&mut second);
    let text = fs::read_to_string(other).unwrap();
    let saved: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(saved["speed"], "156");
    assert_eq!(saved["banks"], file["banks"]);
    assert_eq!(saved["maps"], file["maps"]);
    assert_eq!(
        saved["needs"],
        json!(["beat-map", "slice-pads", ["future"]])
    );
    let recovered = Project::from_text(&text).unwrap();
    assert!(recovered.banks.is_empty());
    assert!(recovered.maps.is_empty());
    assert_eq!(recovered.mappings, []);
    assert!(recovered.clips.iter().all(|clip| clip.sounds.is_empty()));
}

fn measure(studio: &mut Studio, draft: &mut project::AnchorDraft) {
    use studio::Pitch;
    let began = Instant::now();
    let mut search = loop {
        assert!(began.elapsed() < Duration::from_secs(20));
        match studio.prepare_pitch(draft).expect("can read") {
            Pitch::Ready => break None,
            Pitch::Loading => read(studio),
            Pitch::Measuring(search) => break Some(search),
        }
    }
    .expect("the search was needed");
    loop {
        if let Some(result) = search.finish(draft) {
            result.expect("a guide");
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(20));
        std::thread::yield_now();
    }
    assert!(matches!(studio.prepare_pitch(draft), Ok(Pitch::Ready)));
}

#[test]
fn two_microphones_stay_seven_frames_apart_in_both_the_mix_and_the_stems() {
    let folder = Folder::new("keep-pitch");
    let mut song = empty();
    song.tracks[0].name = "Near".into();
    song.tracks[1].name = "Far".into();
    let mut room = Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let mut s = Studio::new(song, Box::new(room.clone()));
    for (track, name, hits) in [
        (0, "Left.wav", &[0, 24_000, 72_000][..]),
        (1, "Right.wav", &[7, 24_007, 48_000, 72_007][..]),
    ] {
        let mut file = vec![[0.0; 2]; 96_000];
        for &hit in hits {
            file[hit][track] = 0.5;
        }
        let path = folder.0.join(name);
        fs::write(&path, sound::write(48_000, &file)).unwrap();
        add(&mut s, &path, Onto::At { track, at: q(0, 1) });
    }
    let mut draft = s.project().beat_anchors(0, 0).unwrap();
    draft.keep_pitch(Some(0)).unwrap();
    // Immediately abandon many different searches without changing
    // the old song or having to wait for any of them.
    for _ in 0..25 {
        drop(s.prepare_pitch(&draft).unwrap());
    }
    draft.link(&[0, 1]).unwrap();
    draft.set(1, q(80, 29), 96_000).unwrap();
    measure(&mut s, &mut draft);
    assert!(s.project().maps.is_empty(), "still a draft");
    s.act(Command::Edit(draft.edit().unwrap()));
    assert_eq!(s.problem(), None);
    assert_eq!(s.project().maps.len(), 1);
    s.act(Command::Undo);
    assert!(s.project().maps.is_empty(), "one edit");
    s.act(Command::Redo);
    let saved = folder.0.join("Two.song");
    s.act(Command::SaveAs(saved.clone()));
    read(&mut s);
    assert_eq!(s.problem(), None);
    s.act(Command::Play);
    tick(&mut s, &room, 270);
    let mut expected = vec![[0.0; 2]; 66_207];
    for i in [0, 16_552, 49_656] {
        expected[i][0] = 0.5;
        expected[i + 7][1] = 0.5;
    }
    expected[33_104][1] = 0.5;
    let heard = room.heard();
    assert_eq!(heard.len(), 69_120);
    same(&heard[..expected.len()], &expected);
    let (mut newer, _room) = studio(empty());
    newer.act(Command::Open(saved));
    read(&mut newer);
    assert_eq!(newer.problem(), None);
    export(&mut newer, &folder.0.join("both"));
    assert_eq!(newer.problem(), None);
    let directory = newer.exported().unwrap();
    for (name, side) in [
        ("Mix.wav", None),
        ("1 Near.wav", Some(1)),
        ("2 Far.wav", Some(0)),
    ] {
        let mut want = expected.clone();
        if let Some(mute) = side {
            for frame in &mut want {
                frame[mute] = 0.0;
            }
        }
        let bytes = fs::read(directory.join(name)).unwrap();
        let file = sound::Recording::read(&bytes).unwrap();
        same(&file.frames[..want.len()], &want);
    }
}

#[test]
fn undoing_the_import_of_a_launched_sound_cannot_leave_an_empty_take() {
    for during in [false, true] {
        for restart in [false, true] {
            let folder = Folder::new("undo-source");
            let vault = Folder::new("undo-source-vault");
            let (path, pcm) = folder.noise("Voice.wav", 77, 96_000);
            let mut room = Rehearsal::default();
            room.set_buffer(Buffer::Frames256);
            let mut s = Studio::new(empty(), Box::new(room.clone()));
            s.keep_in(Vault::open(&vault.0).unwrap());
            add(&mut s, &path, Onto::Slot { track: 0, row: 0 });
            let file = s.project().sounds[0].id;
            s.act(Command::Perform(Gesture::LaunchScene(0)));
            tick(&mut s, &room, 390);
            let heard = room.heard();
            same(&heard[256..96_000], &pcm[256..]);
            if during {
                s.act(Command::Undo);
                tick(&mut s, &room, 400);
            }
            s.act(Command::Stop);
            tick(&mut s, &room, 48);
            if !during {
                s.act(Command::Undo);
            }
            assert!(s.can_capture());
            assert_eq!(s.project().sounds.len(), 0);
            assert!(s.settle());
            if restart {
                s.close();
                drop(s);
                let vault = Vault::open(&vault.0).unwrap();
                let saved = vault.lost().pop().expect("a take");
                s = Studio::new(empty(), Box::new(room.clone()));
                s.resume(saved, vault);
                read(&mut s);
            }
            let current = s.project().clone();
            s.act(Command::Capture);
            assert_eq!(s.problem(), None, "during {during}, restart {restart}");
            assert!(!s.can_capture());
            assert_eq!(s.project().scenes, current.scenes);
            assert_eq!(s.undo_name(), Some("Capture"));
            let at = s.project().tracks[0].placements[0].clip as usize;
            let sounds = &s.project().clips[at].sounds;
            assert_eq!(sounds.len(), 1, "during {during}, restart {restart}");
            assert_eq!(sounds[0].reading.sound, file);
            read(&mut s);
            let output = folder.0.join("output");
            export(&mut s, &output);
            assert_eq!(s.problem(), None);
            let mix = fs::read(s.exported().unwrap().join("Mix.wav")).unwrap();
            let mix = sound::Recording::read(&mix).unwrap();
            same(&mix.frames[..96_000], &pcm);
            s.act(Command::Undo);
            assert_eq!(s.project(), &current);
            assert!(s.can_capture());
        }
    }
}

#[test]
fn the_live_checkpoint_keeps_a_launch_that_undo_has_just_removed() {
    let folder = Folder::new("live-source");
    let vault = Folder::new("at-play");
    let snapshot = Folder::new("after-crash");
    let (path, pcm) = folder.noise("Launch.wav", 29, 96_000);
    let mut room = Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let mut s = Studio::new(empty(), Box::new(room.clone()));
    s.keep_in(Vault::open(&vault.0).unwrap());
    add(&mut s, &path, Onto::Slot { track: 0, row: 0 });
    s.act(Command::Perform(Gesture::LaunchScene(0)));
    tick(&mut s, &room, 390);
    s.act(Command::Undo);
    tick(&mut s, &room, 480);
    assert!(s.is_playing());
    assert!(s.settle(), "{:?}", s.problem());
    // Read only what was on disk before Stop.
    for entry in fs::read_dir(&vault.0).unwrap() {
        let file = entry.unwrap();
        if file
            .path()
            .extension()
            .is_some_and(|ext| ext == "kept" || ext == "take")
        {
            fs::copy(file.path(), snapshot.0.join(file.file_name())).unwrap();
        }
    }
    drop(s);
    let saved = Vault::open(&snapshot.0).unwrap();
    let lost = saved.lost().pop().expect("a live checkpoint");
    let pending = lost.read().unwrap();
    assert_eq!(pending.project.sounds.len(), 0);
    let waiting = pending.take.as_ref().expect("a performance");
    let stop = waiting.tracks[0].placements[0].length;
    assert!(stop > q(4, 1) && stop < q(5, 1), "{stop:?}");
    let (mut next, _) = studio(empty());
    next.resume(lost, saved);
    read(&mut next);
    assert_eq!(next.problem(), None);
    assert_eq!(next.project().sounds.len(), 0);
    next.act(Command::Capture);
    assert_eq!(next.undo_name(), Some("Capture"));
    read(&mut next);
    export(&mut next, &folder.0.join("render"));
    assert_eq!(next.problem(), None);
    let mix = fs::read(next.exported().unwrap().join("Mix.wav")).unwrap();
    let mix = sound::Recording::read(&mix).unwrap();
    same(&mix.frames[..96_000], &pcm);
}
