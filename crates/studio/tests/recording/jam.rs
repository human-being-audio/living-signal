//! Capture a scene launch and a pair of microphones together.
//! The second microphone hears a delayed or quieter copy of the first.

use super::{
    BEAT, Command, Folder, Frame, Project, Rehearsal, Studio, TakeEdit, beats, build_for,
    capture_by, change, compare, export, from_input, read, until, voice,
};
use crate::{noise, passes, sing};
use project::{Clip, Device, Note, Row, Slot, Track, Vault};
use studio::Gesture;

const DRUMS: usize = 3;

fn new(folder: &Folder, room: &Rehearsal) -> Studio {
    let mut p = Project::default();
    for name in ["Guide", "Voice", "Room", "Drums"] {
        p.tracks.push(Track {
            name: name.into(),
            ..Track::default()
        });
    }
    p.tracks[DRUMS]
        .devices
        .push(Device::new("kick", project::Settings::new()));
    p.clips.push(Clip {
        name: "Answer".into(),
        length: beats(4),
        notes: vec![Note {
            at: beats(2),
            length: beats(1),
            key: 36,
            ..Note::default()
        }],
        ..Clip::default()
    });
    p.scenes.push(Row {
        name: "Jam".into(),
        slots: vec![Slot::Empty, Slot::Empty, Slot::Empty, Slot::Clip(0)],
        ..Row::default()
    });
    let mut studio = Studio::new(p, Box::new(room.clone()));
    studio.keep_in(Vault::open(&folder.at("vault")).expect("a private folder"));
    sing(&mut studio, folder);
    for mic in 0..2 {
        let choice = studio.choices().get(mic).cloned();
        studio.act(Command::Listen {
            track: mic + 1,
            choice,
        });
        studio.look();
    }
    passes::repeat(&mut studio);
    studio
}

fn sing_a_pair(
    studio: &mut Studio,
    room: &Rehearsal,
    folder: &Folder,
    input: &[Frame],
) -> Vec<Frame> {
    drop(room.heard());
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    for (i, block) in input.as_chunks::<4_800>().0.iter().take(88).enumerate() {
        room.feed(block);
        studio.look();
        // Each microphone writes its own mono tape, four bytes per frame.
        let lower = (i * 4800).saturating_sub(4800) as u64 * 4;
        until(studio, |_| {
            let tapes = folder.files("vault", "tape");
            tapes.len() == 2
                && tapes
                    .iter()
                    .all(|path| std::fs::metadata(path).expect("tape").len() >= lower)
        });
    }
    let heard = room.heard();
    let guide = noise();
    let first = (0..heard.len() - 128)
        .find(|i| heard[i + 64..i + 128] == guide[64..128])
        .expect("first frame against the guide");
    studio.act(Command::Stop);
    crate::wait(studio, room, BEAT);
    until(studio, |s| !passes::passes(s).is_empty());
    capture_by(studio, Command::Capture);
    let song = studio.project();
    assert_eq!(song.comps.len(), 2);
    assert_eq!(song.comps[0].picks[0].pass, 2);
    let drums = &song.tracks[DRUMS].placements;
    assert_eq!(drums.len(), 1, "the launch became an Arrangement clip");
    assert_eq!(
        (drums[0].clip, drums[0].at, drums[0].length),
        (0, beats(4), beats(4))
    );
    from_input(input, first)
}

fn rig(song: &Project, folder: &Folder) -> headless::Rig {
    let rate = Rehearsal::SAMPLE_RATE;
    let sounds: Vec<_> = song
        .sounds
        .iter()
        .map(|file| {
            let pcm = read(&folder.at("Sounds").join(&file.file));
            (file.id.get(), sound::Sound::new(rate, pcm))
        })
        .collect();
    let find = |id| {
        sounds
            .iter()
            .find(|(n, _)| *n == id)
            .map(|(_, s)| s.clone())
    };
    build_for(song, rate, None, (&|_, _| None, &find))
        .expect("a jam")
        .rig
}

fn check_mix(song: &Project, folder: &Folder, want: &[Frame]) {
    let rate = Rehearsal::SAMPLE_RATE;
    let wav = export(
        &song.song(rate).expect("a song"),
        rig(song, folder),
        beats(8),
    )
    .expect("export");
    let start = 4 * BEAT;
    for mic in 0..2 {
        let mono: Vec<_> = want.iter().map(|f| [f[mic]; 2]).collect();
        compare(&wav.stems[mic + 1][start..], &mono);
    }
    let kick = &wav.stems[DRUMS][start..];
    assert!(
        kick[..2 * BEAT]
            .iter()
            .all(|f| f.map(f32::to_bits) == [0; 2])
    );
    assert!(kick[2 * BEAT..].iter().any(|f| f[0].abs() > 0.01));
    let mixed: Vec<_> = want
        .iter()
        .zip(kick)
        .map(|(pair, drum)| drum.map(|d| (pair[0] + pair[1]) + d))
        .collect();
    compare(&wav.mix[start..], &mixed);
}

#[test]
fn a_captured_jam_and_a_linked_comp_open_and_export_as_one_song() {
    let folder = Folder::new("jam-comp");
    let room = Rehearsal::default();
    let mut studio = new(&folder, &room);
    let mut input = voice();
    for i in (37..input.len()).rev() {
        input[i][1] = input[i - 37][0];
    }
    let expected = sing_a_pair(&mut studio, &room, &folder, &input);
    link_and_pick(&mut studio);
    let path = folder.at("Together.song");
    studio.act(Command::SaveAs(path.clone()));
    until(&mut studio, |s| s.path() == Some(&path) && !s.is_unsaved());
    studio.close();
    drop(studio);
    let saved = project::open(&path).unwrap();
    assert!(saved.mended.is_empty(), "{:?}", saved.mended);
    let mut song = saved.project;
    assert_eq!(song.comps.len(), 1);
    assert_eq!(song.comps[0].members.len(), 2);
    song.tracks[0].mix.muted = true;
    check_mix(&song, &folder, &expected);
}

fn link_and_pick(studio: &mut Studio) {
    let other = studio.project().comps[1].members[0].clip;
    change(studio, TakeEdit::Link { other });
    change(
        studio,
        TakeEdit::Pick {
            pass: 0,
            start: beats(1),
            end: beats(2),
        },
    );
    for join in [beats(1), beats(2)] {
        change(studio, TakeEdit::Fade { join, frames: 65 });
    }
    until(studio, |s| s.reads() == 0);
}

fn anchor_pair(studio: &mut Studio) {
    let song = studio.project();
    let clip = song.tracks[1].placements[0].clip as usize;
    let first = song.comps[0].members[0].pass(2).expect("third pass").from;
    let mut draft = song.beat_anchors(clip, 0).expect("a recording");
    assert_eq!(draft.originals().len(), 2);
    let at = timing::Quarters::from_ratio(i128::from(first + 24_000), 24_000).expect("120 BPM");
    draft.insert(at, first + 22_200).expect("earlier hit");
    draft.keep_pitch(Some(0)).expect("original pitch");
    let began = std::time::Instant::now();
    let mut search = loop {
        assert!(began.elapsed() < std::time::Duration::from_secs(20));
        match studio.prepare_pitch(&draft).expect("both originals") {
            studio::Pitch::Measuring(job) => break Some(job),
            studio::Pitch::Loading => until(studio, |s| s.reads() == 0),
            studio::Pitch::Ready => break None,
        }
    }
    .expect("the changed map needs one analysis of both microphones");
    loop {
        if let Some(done) = search.finish(&mut draft) {
            done.expect("two voices, one guide");
            break;
        }
        assert!(began.elapsed() < std::time::Duration::from_secs(20));
        std::thread::yield_now();
    }
    studio.act(Command::Edit(draft.edit().expect("anchors")));
    assert_eq!(studio.problem(), None);
}

#[test]
fn the_comped_microphones_keep_one_clock_and_one_pitch_search_after_capture() {
    use headless::{Session, Setup, Which};
    let folder = Folder::new("jam-stretch");
    let room = Rehearsal::default();
    let mut studio = new(&folder, &room);
    let mut input = voice();
    for pair in &mut input {
        pair[1] = pair[0] * 0.5;
    }
    let original = sing_a_pair(&mut studio, &room, &folder, &input);
    link_and_pick(&mut studio);
    anchor_pair(&mut studio);
    let path = folder.at("Anchored.song");
    studio.act(Command::SaveAs(path.clone()));
    until(&mut studio, |s| s.path() == Some(&path) && !s.is_unsaved());
    studio.close();
    drop(studio);
    let saved = project::open(&path).unwrap();
    assert_eq!(saved.mended, Vec::<String>::new());
    let mut song = saved.project;
    assert_eq!(song.maps.len(), 1);
    let map = &song.maps[0];
    assert!(map.stretch.is_some());
    for mic in [&song.tracks[1], &song.tracks[2]] {
        let clip = &song.clips[mic.placements[0].clip as usize];
        assert_eq!(clip.sounds.len(), 3);
        let sides = clip
            .sounds
            .iter()
            .flat_map(project::Cut::readings)
            .collect::<Vec<_>>();
        assert_eq!(sides.len(), 5);
        assert!(sides.iter().all(|s| s.map == Some(map.id)));
    }
    song.tracks[0].mix.muted = true;
    song.tracks[DRUMS].mix.muted = true;
    let model = song.song(Rehearsal::SAMPLE_RATE).unwrap();
    let out = export(&model, rig(&song, &folder), beats(8)).unwrap();
    let start = 4 * BEAT;
    let first = &out.stems[1][start..];
    // The first hit was moved. Silence or the unedited take cannot pass.
    assert!(
        first[..BEAT]
            .iter()
            .zip(&original)
            .filter(|(f, s)| (f[0] - s[0]).abs() > 0.01)
            .count()
            > BEAT / 2
    );
    for phrase in first.as_chunks::<BEAT>().0 {
        assert!(phrase.iter().any(|f| f[0].abs() > 0.1));
    }
    let half: Vec<_> = first.iter().map(|f| f.map(|s| s * 0.5)).collect();
    compare(&out.stems[2][start..], &half);
    let sum: Vec<_> = first.iter().map(|f| f.map(|s| s * 1.5)).collect();
    compare(&out.mix[start..], &sum);
    for (engine, block) in [(Which::Live, 127), (Which::Reference, 1024)] {
        let mut run = Session::new(
            model.clone(),
            rig(&song, &folder),
            Setup {
                engine,
                ..Setup::default()
            },
        )
        .unwrap();
        let begin = run.wait().get() as usize + start;
        for _ in 0..(begin + sum.len()).div_ceil(block as usize) {
            run.render(block).unwrap();
        }
        compare(&run.heard()[begin..], &sum);
    }
}
