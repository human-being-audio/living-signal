//! A strip with its four lanes and two sends to the same return.

use studio::{Automation, Command};

use super::{Edit, Quarters, Step, What, Window, after, jam};

pub(super) fn faders(name: &str) -> Window {
    let mut song = jam();
    song.tracks.push(project::Track {
        name: "Room".into(),
        ..project::Track::default()
    });
    for (before_volume, volume) in [(false, -9.0), (true, -15.0)] {
        song.tracks[1].sends.push(project::Send {
            to: 2,
            volume,
            before_volume,
            ..project::Send::default()
        });
    }
    let strip = &song.tracks[1];
    let choices = [
        (strip.id, What::VOLUME, "Volume", -8.0, 0.0),
        (strip.id, What::PAN, "Pan", 0.25, -0.75),
        (strip.id, What::MUTED, "Mute", 0.0, 1.0),
        (
            strip.sends[0].id,
            What::VOLUME,
            "Send 1 to Room",
            -6.0,
            -30.0,
        ),
    ];
    for (part, key, title, value, next) in choices {
        song.apply(&Edit::Automate {
            at: project::Address::new(part, key),
            name: title.into(),
            value,
            line: key != What::MUTED,
        });
        if let Some(lane) = song.controls.last_mut() {
            lane.steps.push(Step::new(Quarters::whole(4), next));
        }
    }
    let steps = if matches!(name, "automation" | "held" | "held-lanes") {
        let mode = |at: usize, mode| Command::Mode {
            lane: song.controls[at].id,
            mode,
        };
        vec![
            (0, mode(1, Automation::Write)),
            (0, mode(2, Automation::Touch)),
            (0, Command::Play),
            (
                12_288,
                Command::Turn {
                    control: 1,
                    value: -19.5,
                },
            ),
            (
                12_288,
                Command::Turn {
                    control: 4,
                    value: -18.0,
                },
            ),
            (12_288, Command::Dismiss),
        ]
    } else {
        vec![]
    };
    let mut window = after(song, &steps);
    match name {
        "fader-choices" => window.show_mix_choices(1),
        "fader-lanes" | "held-lanes" => window.show_arrangement(),
        "automation" => window.show_automation(),
        _ => {}
    }
    window
}
