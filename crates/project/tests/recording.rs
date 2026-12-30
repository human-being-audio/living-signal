//! What was recorded gets into the song with the take that it belongs to.

use std::{collections::HashMap, path::Path};

use model::{Cue, Performance};
use project::{Cut, Opened, Project, Reading, Recorded, Sound, Track};
use timing::{Occurrence, Quarters};

/// The number that a recording has until it is a file.
const TAPE: u64 = 0x00C0_FFEE;

const fn beats(beats: u32) -> Quarters {
    Quarters::whole(beats)
}

/// Two tracks at 120 beats in a minute, which is 24,000 frames for each.
fn empty() -> Project {
    Project {
        tracks: vec![Track::default(), Track::default()].into(),
        ..Project::default()
    }
}

/// Somebody sings along from beat 5 to beat 14.
fn sung(project: &Project) -> model::Song {
    let song = project.song(48_000).expect("it can be played");
    let mut performance = Performance::new(&song);
    performance.record(1, TAPE, Occurrence::new(5 * 24_000));
    performance.take(&song, beats(14)).expect("it fits")
}

/// The file for that has two seconds more in front, so it begins with beat 0.
fn file() -> HashMap<u64, Recorded> {
    let about = (48_000, 480_000, 1);
    let sound = Sound::new(Path::new("Vocals"), "5c".repeat(32), about);
    HashMap::from([(
        TAPE,
        Recorded {
            sound,
            first: 1_000,
        },
    )])
}

#[test]
fn a_take_brings_its_own_sound() {
    let song = empty();
    let took = song.with_recorded(&sung(&song), &file());
    let recorded = &file()[&TAPE].sound;
    assert_eq!(took.sounds.len(), 1);
    assert_eq!(took.sounds[0].name, "Vocals");
    assert_eq!(took.sounds[0].hash, recorded.hash);
    let placed = took.tracks[1].placements[0];
    assert_eq!((placed.at, placed.length), (beats(4), beats(12)));
    let clip = &took.clips[placed.clip as usize];
    assert_eq!((clip.name.as_str(), clip.length), ("Take 1", beats(12)));
    let cut = Cut {
        // Beat 4, counted from the first frame of the file.
        reading: Reading::new(took.sounds[0].id, 4 * 24_000 - 1_000),
        ..Cut::default()
    };
    assert_eq!(clip.sounds, [cut]);
    assert_eq!(took.tracks[0].placements, []);
    // When the song comes there, that is what is played.
    let again = took.song(48_000).unwrap();
    let mut performance = Performance::new(&again);
    let end = Occurrence::new(5 * 24_000);
    let heard = performance.play(&again, 1, end).unwrap().sounds;
    let begins = Cue::Sound {
        sound: took.sounds[0].id.get(),
        at: 4 * 24_000 - 1_000,
        begins: true,
    };
    assert_eq!(heard, [(Occurrence::new(4 * 24_000), begins)]);
}

#[test]
fn a_song_that_took_nothing_has_no_more_sounds_than_before() {
    let song = empty();
    let nothing = song.song(48_000).unwrap();
    assert_eq!(song.with_recorded(&nothing, &file()), song);
}

/// `WebAssembly` has no files to try this on.
#[cfg(not(target_family = "wasm"))]
#[test]
fn a_take_that_is_not_a_file_yet_outlives_the_program() {
    use project::{Unsaved, Vault};

    let folder = std::env::temp_dir().join(format!("tapes-{}", std::process::id()));
    let vault = Vault::open(&folder).unwrap();
    assert_eq!(vault.folder(), folder);
    let song = empty();
    let take = sung(&song);
    let tapes = HashMap::from([(TAPE, Recorded::tape(TAPE, 48_000))]);
    let unsaved = Unsaved {
        path: None,
        revision: None,
        project: song.clone(),
        before: None,
        take: Some(song.with_recorded(&take, &tapes)),
        taken: None,
        takes: vec![],
        sounds: [].into(),
        tapes: [(TAPE, folder.join("tape.wav"))].into(),
    };
    vault.keep(&unsaved).unwrap();
    drop(vault);
    let next = Vault::open(&folder).unwrap();
    let lost = next.lost().pop().unwrap();
    let read = lost.read().unwrap();
    assert_eq!(read.tapes, unsaved.tapes);
    // It still says which tape it is, and which frame of it.
    let again = read.take.unwrap().song(48_000).unwrap();
    let cuts = |song: &model::Song| {
        let clip = song.track(1)[0].clip;
        song.clip(clip).unwrap().cuts().to_vec()
    };
    assert_eq!(cuts(&again), cuts(&take));
    assert_eq!(cuts(&again)[0].sound, TAPE);
    lost.discard();
    drop(next);
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_song_with_a_recording_reads_back_the_same() {
    let song = empty();
    let took = song.with_recorded(&sung(&song), &file());
    let Opened { project, mended } = Project::read(&took.to_text()).unwrap();
    assert_eq!((project, mended.len()), (took, 0));
}
