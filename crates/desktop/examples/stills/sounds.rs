//! Show source edits in a small song or among 64 tracks.
use super::{Command, Edit, Placement, Project, Quarters, Window, after, crowd, hits, jam};
use project::Onto;

/// Songs with sounds in them, from files that are made up here. The voice begins part way
/// in, and one file is gone.
pub(super) fn sounding(is_open: bool) -> std::io::Result<Window> {
    sounding_for(is_open, true)
}

pub(super) fn sounding_for(is_open: bool, missing: bool) -> std::io::Result<Window> {
    recorded(jam(), is_open, missing)
}

fn recorded(song: Project, is_open: bool, missing: bool) -> std::io::Result<Window> {
    let folder = std::env::temp_dir().join(format!("stills-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let write = |name: &str, frames: &[[f32; 2]]| {
        let path = folder.join(name);
        std::fs::write(&path, sound::write(48_000, frames)).map(|()| path)
    };
    // A beat lasts 16,552 frames at 174 BPM.
    let files = [
        (write("Break.wav", &hits(16_552 * 8, 16_552))?, 0, 0),
        (write("Vocal.wav", &hits(1_000_000, 90_000))?, 1, 8),
        (write("Hit.wav", &hits(30_000, 40_000))?, 1, 72),
    ];
    let mut window = after(song, &[]);
    let wait = |window: &mut Window| {
        while window.studio.reads() > 0 {
            window.look();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        window.look();
    };
    for (path, track, at) in files {
        let at = Quarters::whole(at);
        let onto = Onto::At { track, at };
        window.act(Command::AddSound { path, onto });
        wait(&mut window);
    }
    let song = folder.join("Sounds.song");
    window.act(Command::SaveAs(song.clone()));
    wait(&mut window);
    let gone = window.studio.project().sounds[2].beside(&song);
    if missing {
        std::fs::remove_file(gone.unwrap_or_default())?;
    }
    window.act(Command::Open(song));
    wait(&mut window);
    std::fs::remove_dir_all(&folder)?;
    let project = window.studio.project();
    let (breaks, voice) = (
        project.tracks[0].placements[0],
        project.tracks[1].placements[0],
    );
    let longer = Placement {
        length: Quarters::whole(24),
        ..breaks
    };
    let later = Placement {
        at: Quarters::whole(20),
        length: Quarters::whole(44),
        offset: Quarters::whole(12),
        ..voice
    };
    window.act(Command::Edit(Edit::Place {
        remove: vec![(0, breaks), (1, voice)],
        add: vec![(0, longer), (1, later)],
    }));
    window.show_arrangement();
    if is_open {
        let clip = window.studio.project().tracks[0].placements[0].clip;
        window.show_notes(clip as usize, false);
    }
    Ok(window)
}

pub(super) fn edits(name: &str) -> Window {
    let gain = matches!(name, "gain" | "gain-crowd" | "gained");
    let speed = gain || matches!(name, "speed" | "sped" | "speed-crowd");
    let song = if name.ends_with("-crowd") {
        crowd()
    } else {
        jam()
    };
    let mut window = recorded(song, true, !speed).expect("room for sound files");
    let settings = project::SoundSettings {
        gain: if gain {
            model::ClipGain::from_tenths(-45)
        } else {
            None
        },
        speed: if speed { model::Speed::new(3, 2) } else { None },
        reverse: Some(true),
        fade_in: Some(22_000),
        fade_out: Some(36_000),
    };
    if matches!(
        name,
        "sound-edits" | "speed" | "speed-crowd" | "gain" | "gain-crowd"
    ) {
        window.show_sound_edits(settings);
    } else {
        let project = window.studio.project();
        let clip = project.tracks[0].placements[0].clip as usize;
        let edit = project
            .edit_sound(clip, None, 48_000, project::SoundChange::Set(settings))
            .expect("a break");
        window.act(Command::Edit(edit));
    }
    window
}

pub(super) fn slices(name: &str) -> Window {
    let song = if name.ends_with("-crowd") {
        crowd()
    } else {
        jam()
    };
    let mut window = recorded(song, false, false).expect("room for sound files");
    window.show_slices(name.starts_with("pads"));
    window.act(Command::PlayOrStop);
    window
}

pub(super) fn anchors(name: &str) -> Window {
    let song = if name.ends_with("-crowd") {
        crowd()
    } else {
        jam()
    };
    let mut window = recorded(song, true, false).expect("room for sound files");
    let p = window.studio.project();
    let clip = p.tracks[0].placements[0].clip as usize;
    let mut draft = p.beat_anchors(clip, 0).expect("a recording");
    for i in 1..8 {
        draft
            .insert(Quarters::whole(i), u64::from(i) * 16_552)
            .expect("a beat inside the recording");
    }
    if name.starts_with("pitch") {
        draft.keep_pitch(Some(-73)).expect("a tuning");
        let before = std::time::Instant::now();
        while before.elapsed() < std::time::Duration::from_secs(20) {
            match window.studio.prepare_pitch(&draft).expect("a recording") {
                studio::Pitch::Ready => break,
                studio::Pitch::Loading => {
                    window.look();
                }
                studio::Pitch::Measuring(mut search) => {
                    while before.elapsed() < std::time::Duration::from_secs(20) {
                        if let Some(done) = search.finish(&mut draft) {
                            done.expect("a guide");
                            break;
                        }
                        std::thread::yield_now();
                    }
                }
            }
        }
    }
    window.act(Command::Edit(draft.edit().expect("a clock")));
    window.act(Command::PlayOrStop);
    if name != "anchored" {
        window.show_beat_anchors(3);
    }
    window
}

/// Both the song and the audition go to the same simulated output.
pub(super) fn finder(name: &str) -> Window {
    use std::{
        fs,
        time::{Duration, Instant},
    };

    let song = if name.ends_with("crowd") {
        crowd()
    } else {
        jam()
    };
    let room = studio::Rehearsal::default();
    let mut window = Window::new(studio::Studio::new(song, Box::new(room.clone())));
    window.act(Command::Play);
    window.show_arrangement();
    if !name.starts_with("sample") {
        window.show_find_sounds();
    }
    if name == "find-empty" {
        return window;
    }
    let folder = std::env::temp_dir().join(format!("Library-{}", project::Id::new().get()));
    let sounds = folder.join("Sessions");
    let drums = [
        "Break 174",
        "Clap",
        "Closed hat",
        "Kick",
        "Open hat",
        "Snare",
        "Tambourine",
    ];
    let sample = sound::write(48_000, &hits(8 * 16_552, 16_552));
    for pack in ["Drums", "Resampled"] {
        let files = sounds.join(pack);
        fs::create_dir_all(&files).expect("temporary folder");
        for drum in drums {
            fs::write(files.join(format!("{drum}.wav")), &sample).expect("test file");
        }
    }
    window.act(Command::FindSounds(sounds));
    let wait = |window: &mut Window, busy: fn(&studio::Studio) -> bool| {
        let began = Instant::now();
        while busy(&window.studio) {
            assert!(began.elapsed() < Duration::from_secs(30), "file worker");
            window.look();
            std::thread::yield_now();
        }
    };
    wait(&mut window, studio::Studio::finding);
    let list = window.studio.found().expect("the folder");
    let file = list.matching("").next().expect("first result").choice;
    if name.starts_with("sample") {
        sampler(&mut window, file, name.starts_with("sampler"), wait);
    } else {
        window.act(Command::Audition { file, from: 0 });
        wait(&mut window, |s| matches!(s.auditioning(), Some((_, None))));
    }
    room.wait(37_440);
    window.look();
    fs::remove_dir_all(folder).expect("the temporary sounds");
    window
}

fn sampler(
    window: &mut Window,
    file: studio::SoundChoice,
    controls: bool,
    wait: impl Fn(&mut Window, fn(&studio::Studio) -> bool),
) {
    use studio::{Sampling, Studio};
    window.act(Command::Sample(Sampling::Choose { file, on: None }));
    wait(window, Studio::loading_sample);
    let draft = window.studio.sample_draft().expect("the original");
    let mut selection = draft.selection;
    selection.from = 16_552;
    selection.end = 99_312;
    selection.gain = model::ClipGain::from_tenths(-45).expect("a level");
    selection.speed = model::Speed::new(3, 2).expect("a speed");
    selection.backwards = true;
    window.act(Command::Sample(Sampling::Apply {
        draft: draft.id,
        selection,
    }));
    wait(window, Studio::applying_sample);
    let id = window.studio.take_sampled().expect("a new track");
    if controls {
        let (track, slot) = window.studio.project().device_at(id).expect("the sampler");
        window.show_controls(track, slot);
    } else {
        window.show_sample(id);
        wait(window, Studio::loading_sample);
        let draft = window.studio.sample_draft().expect("the saved interval");
        window.act(Command::Sample(Sampling::Audition {
            draft: draft.id,
            selection,
        }));
        wait(window, |s| {
            s.sample_progress().is_none() && s.sample_problem().is_none()
        });
        assert_eq!(window.studio.sample_problem(), None);
    }
}

/// File creation and playback are real, with a simulated output. In
/// the waiting view only a stand-in is starting up.
pub(super) fn bounce(name: &str) -> Window {
    use super::{Condition, Device, Format, Rehearsal, Studio, Understudies};
    let mut song = if name.ends_with("-crowd") {
        crowd()
    } else {
        jam()
    };
    for track in song.tracks.iter_mut() {
        track.placements[0].length = Quarters::whole(16);
    }
    let waits = name.starts_with("bouncing");
    let rack = Understudies::of(&[("Silk", true)], &[]);
    if waits {
        song.tracks[0].devices[0] = Device::plugin(Format::Clap, "test.Silk", "Silk", true);
        rack.set(Format::Clap, "Silk", &Condition::Starting);
    }
    let source = song.tracks[0].placements[0];
    let room = Rehearsal::default();
    let studio = Studio::new(song, Box::new(room.clone())).with(Box::new(rack));
    let mut window = Window::new(studio);
    window.show_arrangement();
    if name == "bounce-menu" {
        window.show_clip_actions();
    } else {
        window.act(Command::Bounce(vec![(0, source)]));
        let started = std::time::Instant::now();
        while window.studio.bouncing().is_some() {
            if waits && window.studio.bounce_progress().as_deref() == Some("Waiting for Silk") {
                break;
            }
            window.look();
            assert!(started.elapsed().as_secs() < 30);
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        if !waits {
            assert_eq!(window.studio.undo_name(), Some("Bounce in place"));
        }
    }
    window.act(Command::Play);
    super::listen(&mut window, &room, 46);
    window
}
