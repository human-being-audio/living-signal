//! The jam that the tests work on.

use project::{Address, Clip, Control, Device, Note, Placement, Project, Row, Slot, Track, What};
use timing::Quarters;

pub(crate) fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

/// 120 BPM, so a bar is 96,000 frames. The bass is 128 ms late.
pub(crate) fn jam() -> Project {
    let clip = |name: &str, notes: &[(i64, i64, u8)]| Clip {
        name: name.into(),
        length: q(4, 1),
        notes: notes
            .iter()
            .map(|&(at, length, key)| Note {
                at: q(at, 4),
                length: q(length, 4),
                key,
                ..Note::default()
            })
            .collect(),
        ..Clip::default()
    };
    let device = |kind: &str, settings: &[(&str, u32)]| {
        Device::new(
            kind,
            settings
                .iter()
                .map(|&(name, value)| (name.to_owned(), value.into()))
                .collect(),
        )
    };
    let track = |name: &str, clip, devices| Track {
        name: name.into(),
        placements: vec![Placement {
            clip,
            at: q(0, 1),
            length: q(256, 1),
            offset: q(0, 1),
            ..Placement::default()
        }],
        devices,
        ..Track::default()
    };
    let row = |name: &str, slots: [Slot; 2]| Row {
        name: name.into(),
        slots: slots.to_vec(),
        ..Row::default()
    };
    let drive = device("drive", &[]);
    let turns = Address::new(drive.id, What::OVERSAMPLING);
    Project {
        name: "Jam".into(),
        speed: q(120, 1),
        clips: vec![
            clip("Two step", &[(0, 1, 36), (10, 1, 36)]),
            clip("Long", &[(0, 6, 29), (6, 8, 32)]),
            clip("Drop", &[(0, 1, 36), (3, 1, 36), (10, 1, 36)]),
            clip("Reese", &[(0, 3, 41), (3, 3, 44), (6, 10, 39)]),
        ]
        .into(),
        tracks: vec![
            track("Drums", 0, vec![device("kick", &[])]),
            track(
                "Bass",
                1,
                vec![
                    device("bass", &[]),
                    drive,
                    device("lookahead", &[("frames", 6_144)]),
                    device("gate", &[]),
                ],
            ),
        ]
        .into(),
        scenes: vec![
            row("Drop", [Slot::Clip(2), Slot::Clip(3)]),
            row("Break", [Slot::Empty, Slot::Stop]),
        ]
        .into(),
        controls: vec![Control {
            name: "Oversampling".into(),
            turns,
            ..Control::default()
        }],
        ..Project::default()
    }
}
