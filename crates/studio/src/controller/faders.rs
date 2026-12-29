//! The physical position follows a binding. The player knows where the
//! fader is while it moves, even when the window has not heard yet.

use project::{Does, Mapping, Mix, Project, What, Within};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Movement {
    pub value: u8,
    before: Option<u8>,
}

impl Movement {
    /// Pan has a real centre. One step either way is close enough.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "mixer faders are single precision"
    )]
    pub(crate) fn reaches(self, pan: bool, current: f64) -> Option<f64> {
        let current = current as f32;
        let unit = if pan {
            1.0 / 63.0
        } else {
            (Mix::LOUDEST - Mix::QUIETEST) / 127.0
        };
        let at = |v: u8| {
            if pan {
                ((f32::from(v) - 64.0) / 63.0).clamp(-1.0, 1.0)
            } else {
                let share = f32::from(v) / 127.0;
                Mix::QUIETEST + share * (Mix::LOUDEST - Mix::QUIETEST)
            }
        };
        let near = |v: f32| (v - current).abs() <= unit;
        let to = at(self.value);
        let passes = |v: f32| (v.min(to)..=v.max(to)).contains(&current);
        let took = near(to) || self.before.map(at).is_some_and(|v| near(v) || passes(v));
        took.then_some(f64::from(to))
    }
}

#[derive(Clone, Copy)]
pub(super) struct Bound {
    pub mapping: Mapping,
    pub lane: Option<usize>,
    pub previous: Option<u8>,
}

impl Bound {
    pub(super) fn new(project: &Project, mapping: Mapping) -> Self {
        let lane = on_mixer(project, mapping.does);
        Self {
            mapping,
            lane,
            previous: None,
        }
    }

    pub(super) fn move_to(&mut self, value: u8) -> Movement {
        Movement {
            value,
            before: self.previous.replace(value),
        }
    }
}

/// A send always uses its own lane. Strips keep their names when
/// automation comes and goes.
pub(crate) fn on_mixer(project: &Project, does: Does) -> Option<usize> {
    let (track, key) = match does {
        Does::Turn(index) => {
            let index = index as usize;
            let addr = &project.controls.get(index)?.turns;
            let (_, part) = project.part_at(addr.part)?;
            let send = matches!(part, Within::Send(_)) && part.fader(&addr.what).is_some();
            return send.then_some(index);
        }
        Does::Volume(on) => (on, What::VOLUME),
        Does::Pan(on) => (on, What::PAN),
        Does::Mute(on) => (on, What::MUTED),
        _ => return None,
    };
    let strip = project.track_or_master(track.map(|i| i as usize))?;
    project.lane_on(strip.id, key)
}
