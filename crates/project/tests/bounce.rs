//! Spans, joins and the exact change of the song. The studio checks
//! the samples and what happens to the files.

use std::path::Path;

use project::{Address, Clip, Control, Device, Id, Mix, Note, Placement, Project, Sound, Track};
use timing::Quarters;

const fn beat(n: u32) -> Quarters {
    Quarters::whole(n)
}

fn file(frames: u64) -> Sound {
    Sound::new(
        Path::new("Bounce Bass.wav"),
        "03".repeat(32),
        (48_000, frames, 2),
    )
}

fn piece(at: u32) -> Placement {
    Placement {
        at: beat(at),
        length: beat(1),
        ..Placement::default()
    }
}

fn split() -> Project {
    let clip = Clip {
        length: beat(2),
        numbers: 1,
        notes: vec![Note {
            number: 1,
            length: beat(2),
            key: 60,
            ..Note::default()
        }],
        ..Clip::default()
    };
    let right = Placement {
        offset: beat(1),
        continues: true,
        ..piece(3)
    };
    let strip = Track {
        name: "Bass".into(),
        nudge_microseconds: -5_000,
        mix: Mix {
            muted: true,
            volume: -12.0,
            ..Mix::default()
        },
        devices: vec![
            Device::new("bass", project::Settings::new()),
            Device::new("gain", project::Settings::new()),
        ],
        placements: vec![right, piece(5), piece(2)],
        ..Track::default()
    };
    let lane = |part| Control {
        turns: Address::new(part, "volume"),
        ..Control::default()
    };
    Project {
        controls: vec![
            lane(strip.id),
            lane(strip.devices[0].id),
            lane(strip.devices[1].id),
        ],
        tracks: vec![strip].into(),
        clips: vec![clip].into(),
        ..Project::default()
    }
}

#[test]
fn joined_pieces_keep_their_clock_and_only_the_instrument_lane() {
    let song = split();
    let track = &song.tracks[0];
    let all = &track.placements;
    let selection = [(0, all[0]), (0, all[2])];
    let plan = song.bounce(&selection, 48_000).unwrap();
    let source = plan.sources().next().unwrap().unwrap();
    assert_eq!(
        (source.first, source.end, source.until),
        (48_000, 96_000, beat(4))
    );
    assert_eq!(source.name, "Bounce Bass");
    let isolated = &source.project.tracks[0];
    assert_eq!(isolated.devices, track.devices[..1]);
    assert_eq!(source.project.controls, song.controls[1..2]);
    assert_eq!(isolated.nudge_microseconds, 0);
    assert_eq!(isolated.mix, Mix::default());
    assert!(isolated.placements[1].continues);
    assert_eq!(isolated.placements[1].offset, beat(1));

    let recording = file(49_440);
    let (after, selected) = plan.finish(std::slice::from_ref(&recording)).unwrap();
    assert_eq!(selected.len(), 1);
    let (index, new) = selected[0];
    assert_eq!(index, 0);
    assert_eq!(new.at, beat(2));
    assert_eq!(new.length, Quarters::new(103, 50).unwrap());
    assert!(!new.continues);
    assert!(!all.iter().any(|p| p.id == new.id));
    let result = &after.tracks[0];
    assert_eq!(result.placements.len(), 2);
    assert_eq!(result.placements[1].id, all[1].id);
    assert_eq!(result.nudge_microseconds, -5_000);
    assert_eq!(result.devices, track.devices);
    assert_eq!(result.mix, track.mix);
    assert_eq!(after.controls, song.controls);
    let clip = &after.clips[new.clip as usize];
    assert_eq!(clip.length, new.length);
    assert_eq!(clip.notes, []);
    assert_eq!(clip.sounds[0].reading.sound, recording.id);
    assert_eq!(clip.sounds[0].number, 1);
    assert_ne!(clip.id, song.clips[0].id);
    assert_eq!(after.clips[0], song.clips[0]);
    after.song(48_000).unwrap();
}

#[test]
fn a_stale_half_split_or_hole_cannot_remove_what_was_not_chosen() {
    let mut song = split();
    let all = song.tracks[0].placements.clone();
    let a = (0, all[0]);
    let b = (0, all[2]);
    let stale = (
        0,
        Placement {
            id: Id::new(),
            ..all[0]
        },
    );
    for half in [a, b] {
        let reason = song.bounce(&[half], 48_000).unwrap_err();
        assert_eq!(reason, "Select all the joined pieces of the clip");
    }
    for parts in [vec![], vec![a, b, b], vec![stale, b]] {
        song.bounce(&parts, 48_000).unwrap_err();
    }
    song.tracks[0].placements.push(piece(7));
    let right = (0, song.tracks[0].placements[3]);
    song.bounce(&[a, b, right], 48_000).unwrap_err();
    let parts = [a, b];
    let plan = song.bounce(&parts, 48_000).unwrap();
    plan.finish(&[]).unwrap_err();
    plan.finish(&[file(47_999)]).unwrap_err();
    plan.finish(&[file(72_001)]).unwrap_err();
    plan.finish(&[file(72_000)]).unwrap();
    assert!(song.sounds.is_empty());
    assert_eq!(song.tracks[0].placements.len(), 4);
    song.tracks[0].devices.remove(0);
    song.bounce(&parts, 48_000).unwrap_err();
}

#[test]
fn a_rest_stays_and_an_end_between_frames_keeps_its_beat() {
    let mut song = split();
    let end = Quarters::new(1, 7).unwrap();
    let third = Placement {
        length: end,
        ..piece(5)
    };
    song.tracks[0].placements[1] = third;
    let parts: Vec<_> = song.tracks[0].placements.iter().map(|p| (0, *p)).collect();
    let plan = song.bounce(&parts, 48_000).unwrap();
    // 3 beats plus 1/7, rounded up only for the file.
    let (_, after) = plan.finish(&[file(75_429)]).unwrap();
    assert_eq!(after[0].1.length, Quarters::new(22, 7).unwrap());
}
