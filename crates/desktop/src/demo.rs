//! Songs to look at and play with, until there is a way to write one.

use project::{
    Address, Clip, Control, Device, Note, Placement, Project, Row, Settings, Slot, Track, What,
};
use timing::Quarters;

fn sixteenths(count: i64) -> Quarters {
    Quarters::new(count, 4).unwrap_or_default()
}

fn clip(name: &str, length: i64, notes: &[(i64, i64, u8)]) -> Clip {
    let note = |&(at, length, key): &(i64, i64, u8)| Note {
        at: sixteenths(at),
        length: sixteenths(length),
        key,
        ..Note::default()
    };
    Clip {
        name: name.into(),
        length: sixteenths(length),
        notes: notes.iter().map(note).collect(),
        ..Clip::default()
    }
}

fn device(kind: &str, settings: Settings) -> Device {
    Device::new(kind, settings)
}

fn plain(kind: &str) -> Device {
    device(kind, Settings::new())
}

fn track(name: &str, clip: u32, devices: Vec<Device>) -> Track {
    Track {
        name: name.into(),
        // Three minutes at 174 BPM.
        placements: vec![Placement {
            clip,
            at: Quarters::ZERO,
            length: Quarters::whole(512),
            offset: Quarters::ZERO,
            ..Placement::default()
        }],
        devices,
        ..Track::default()
    }
}

fn scene(name: &str, slots: Vec<Slot>) -> Row {
    Row {
        name: name.into(),
        slots,
        ..Row::default()
    }
}

/// The chain that `docs/PRODUCT.md` designs against.
#[must_use]
pub fn jam() -> Project {
    let lookahead = |name: &str, frames: u32| {
        let settings = [
            ("name".into(), name.into()),
            ("frames".into(), frames.into()),
        ];
        device("lookahead", settings.into_iter().collect())
    };
    let ducker = [("by".to_owned(), 0.into())].into_iter().collect();
    let bass = vec![
        plain("bass"),
        plain("drive"),
        lookahead("Equalizer", 2_048),
        lookahead("Spectral", 4_096),
        plain("gate"),
        device("ducker", ducker),
    ];
    let drive = bass[1].id;
    Project {
        name: "Jam".into(),
        speed: Quarters::new(174, 1).unwrap_or_default(),
        clips: vec![
            clip("Two step", 16, &[(0, 1, 36), (10, 1, 36)]),
            clip("Long", 32, &[(0, 6, 29), (6, 8, 32), (16, 14, 27)]),
            clip(
                "Rolling",
                16,
                &[(0, 1, 36), (3, 1, 36), (10, 1, 36), (13, 1, 36)],
            ),
            clip("Reese", 16, &[(0, 3, 41), (3, 3, 44), (6, 10, 39)]),
            clip(
                "Fours",
                16,
                &[(0, 1, 36), (4, 1, 36), (8, 1, 36), (12, 1, 36)],
            ),
            clip(
                "Stabs",
                16,
                &[(0, 1, 29), (3, 1, 29), (6, 2, 32), (12, 2, 27)],
            ),
        ]
        .into(),
        tracks: vec![
            track("Drums", 0, vec![plain("kick")]),
            track("Bass", 1, bass),
        ]
        .into(),
        scenes: vec![
            scene("Drop", vec![Slot::Clip(2), Slot::Clip(3)]),
            scene("Second drop", vec![Slot::Clip(4), Slot::Clip(5)]),
            scene("Break", vec![Slot::Empty, Slot::Stop]),
            scene("Out", vec![Slot::Stop, Slot::BackToArrangement]),
        ]
        .into(),
        master: Track {
            devices: vec![plain("soft clipper")],
            ..Project::default().master
        },
        controls: vec![Control {
            name: "Oversampling".into(),
            turns: Address::new(drive, What::OVERSAMPLING),
            ..Control::default()
        }],
        ..Project::default()
    }
}

/// Sixty-four tracks and twenty-four scenes. Every layout is judged on it.
#[must_use]
pub fn crowd() -> Project {
    const NAMES: [&str; 8] = [
        "Kick",
        "Snare",
        "Hats",
        "Breaks",
        "Sub",
        "Reese",
        "Pads",
        "Vocal chops",
    ];
    const TRACKS: u32 = 64;
    let mut jam = jam();
    let bass = jam.tracks.remove(1).devices;
    let name = |index: u32| {
        let name = NAMES[index as usize % NAMES.len()];
        format!("{name} {}", index as usize / NAMES.len() + 1)
    };
    let tracks = (0..TRACKS).map(|index| {
        let devices = match index % 8 {
            0..=3 => vec![plain("kick")],
            5 => bass.clone(),
            _ => vec![plain("bass"), plain("gate")],
        };
        let clip = u32::from(index % 8 >= 4);
        track(&name(index), clip, devices)
    });
    jam.tracks = tracks.collect();
    let clips = jam.clips.clone();
    let scenes = (0..24_u32).map(|row| {
        let slot = |track: u32| match (track * 7 + row * 3) % 11 {
            0..3 => Slot::Empty,
            3 => Slot::Stop,
            _ if track % 8 < 4 => Slot::Clip([0, 2, 4][(track + row) as usize % 3]),
            _ => Slot::Clip([1, 3, 5][(track + row) as usize % 3]),
        };
        scene(
            &format!("Scene {}", row + 1),
            (0..TRACKS).map(slot).collect(),
        )
    });
    jam.scenes = scenes.collect();
    jam.clips = clips;
    jam.name = "Crowd".into();
    // The control stays with the first of the basses.
    jam.tell_apart();
    jam
}
