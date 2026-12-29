//! Show the original pass against the placement clock, independent
//! of the Arrangement viewport or the cuts heard in the comp.

use project::{Clip, Cut, Exact, Placement, Reading, TakeLane};
use rune::{Color, El};
use timing::Quarters;

use super::{Seen, Window, beats, lost, pieces};

pub(crate) struct PassWave {
    pub(crate) layers: Vec<El>,
    pub(crate) lost: Option<String>,
    pub(crate) notice: Option<&'static str>,
}

pub(crate) fn lane_wave(
    window: &Window,
    lane: &TakeLane,
    (at, length): (Quarters, Quarters),
    (width, height): (f32, f32),
    colors: (Color, Color),
) -> PassWave {
    let reading = Reading {
        to: Some(Exact::whole(lane.to)),
        ..Reading::new(lane.sound, lane.from)
    };
    let cut = Cut {
        at: lane.at,
        length: lane.end.minus(lane.at).ok(),
        reading,
        ..Cut::default()
    };
    let clip = Clip {
        length,
        sounds: vec![cut],
        ..Clip::default()
    };
    let placed = Placement {
        at,
        length,
        ..Placement::default()
    };
    let studio = &window.studio;
    let sounds = studio.sounds_in(&clip);
    let stripes =
        pieces(studio, &sounds, &clip, &placed, width / beats(length)).unwrap_or_default();
    let waves = stripes
        .iter()
        .filter_map(|p| p.view((&window.waves, Seen::ALL), (0.0, height), colors));
    let marks = stripes.iter().filter_map(|p| p.mark(0.0, colors.1));
    PassWave {
        layers: waves.chain(marks).collect(),
        lost: lost(studio, &clip, &placed),
        notice: match sounds.first().and_then(|(_, state)| *state) {
            Some(studio::Reading::Ready(_)) => None,
            Some(studio::Reading::Missing(_)) => Some("Missing sound"),
            _ => Some("Reading sound"),
        },
    }
}
