//! One control for the lane, its fader and its mapped knob.

use std::collections::{HashMap, HashSet};

use project::{Id, Mix, Project, What, Within, parameter};
use rune::El;

use super::{Knob, Which, Window};

/// Resolved with the names of the controls, only when the song changes.
#[derive(Default)]
pub(crate) struct Faders {
    by_part: HashMap<(Id, &'static str), usize>,
    on_panel: HashSet<usize>,
}

impl Faders {
    pub(crate) fn of(project: &Project) -> Self {
        let mut all = Self::default();
        let mut first = HashSet::new();
        let mut visible = HashSet::new();
        for strip in &project.tracks {
            first.clear();
            for send in &strip.sends {
                if first.insert(send.to) {
                    visible.insert(send.id);
                }
            }
        }
        let parts = project.parts_at();
        for (index, lane) in project.controls.iter().enumerate() {
            let id = lane.turns.part;
            if let Some(&(_, within)) = parts.get(&id)
                && let Some(knob) = within.fader(&lane.turns.what)
            {
                all.by_part.insert((id, knob.key), index);
                if within == Within::Itself || visible.contains(&id) {
                    all.on_panel.insert(index);
                }
            }
        }
        all
    }

    pub(crate) fn lane(&self, id: Id, key: &'static str) -> Option<usize> {
        self.by_part.get(&(id, key)).copied()
    }
}

impl Window {
    pub(crate) fn typing_units(&self) -> bool {
        self.gestures.pad.typing()
            || self
                .turning
                .as_ref()
                .is_some_and(|turning| !turning.typed.is_empty() && turning.knob != Knob::Tempo)
    }

    /// The first send to each return already has a fader. Leave
    /// another send to the same place a row of its own.
    pub(crate) fn extra_controls(&self, track: usize) -> impl Iterator<Item = usize> {
        self.controls_of(track)
            .filter(|i| !self.labels.faders.on_panel.contains(i))
    }

    pub(crate) fn on_fader(&self, which: Which, knob: Knob) -> Option<usize> {
        let project = self.studio.project();
        let strip = project.track_or_master(which)?;
        let (id, key) = match knob {
            Knob::Volume => (strip.id, What::VOLUME),
            Knob::Pan => (strip.id, What::PAN),
            Knob::Send(to) => (project.send(which?, to)?.id, What::VOLUME),
            Knob::Control(index) => return Some(index),
            Knob::Tempo => return None,
        };
        self.labels.faders.lane(id, key)
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "faders are stored in single precision"
    )]
    pub(crate) fn mix(&self, which: Which) -> Mix {
        let Some(strip) = self.studio.project().track_or_master(which) else {
            return Mix::default();
        };
        let mut mix = strip.mix;
        let value = |key| {
            let control = self.labels.faders.lane(strip.id, key)?;
            self.studio.control_value(control)
        };
        if let Some(db) = value(What::VOLUME) {
            mix.volume = parameter::VOLUME.limited(db) as f32;
        }
        if let Some(pan) = value(What::PAN) {
            mix.pan = parameter::PAN.limited(pan) as f32;
        }
        if let Some(mute) = value(What::MUTED) {
            mix.muted = mute >= 0.5;
        }
        mix
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "the display only spans -60 to +6"
    )]
    pub(super) fn share_to(&self, which: Which, to: usize) -> f32 {
        let Some(send) = which.and_then(|track| self.studio.project().send(track, to)) else {
            return Mix::QUIETEST;
        };
        let value = self
            .labels
            .faders
            .lane(send.id, What::VOLUME)
            .and_then(|i| self.studio.control_value(i));
        value.map_or(send.volume, |v| parameter::SEND.limited(v) as f32)
    }
}

/// Pan is shown and entered as a percentage. Levels use dB.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the range is that of a fader"
)]
pub(crate) fn accessible(slider: El, which: Which, knob: Knob, value: f32) -> El {
    let slider = slider
        .on_secondary_press(move |w: &mut Window, at, tx| w.fader_actions(which, knob, at, tx));
    let slider = slider.on_focus_change(move |w: &mut Window, focused, _| {
        if !focused && w.typed(which, knob).is_some() {
            w.turning = None;
        }
    });
    if !matches!(knob, Knob::Pan | Knob::Send(_) | Knob::Volume) {
        return slider;
    }
    let (lo, hi) = knob.range();
    slider
        .range_value(value.into(), lo.into(), hi.into())
        .on_set_value(move |w: &mut Window, to, _| {
            if to.is_finite() {
                w.put(which, knob, to as f32, false);
            }
        })
        .on_step(move |w: &mut Window, by, _| {
            let now = w.set_to(which, knob);
            let next = f64::from(now) + f64::from(by);
            w.put(which, knob, next as f32, false);
        })
        .on_step_limit(move |w: &mut Window, end, _| {
            w.put(which, knob, if end { hi } else { lo }, false);
        })
}

impl Window {
    pub(super) fn reset_fader(&mut self, which: Which, knob: Knob) {
        self.turning = None;
        if let Knob::Control(control) = knob {
            let usual = self.knob(control).usual;
            self.turn_control(control, usual, false);
        } else {
            self.put(which, knob, knob.usual(), false);
        }
    }

    fn fader_actions(
        &mut self,
        which: Which,
        knob: Knob,
        at: rune::PointerPress,
        tx: &mut rune::Tx,
    ) {
        let (key, name) = super::fader_name(self, which, knob);
        let track = which.unwrap_or(self.studio.project().tracks.len());
        let base = format!("{key}-{}", self.track_id(track));
        let origin = match knob {
            Knob::Send(to) => format!("{base}-{}", self.track_id(to)),
            Knob::Control(i) => format!("control-{}", self.control_id(i)),
            _ => base,
        };
        let mut p = crate::context::Popup::new(name, origin);
        p.add("Reset to default", move |w, _| w.reset_fader(which, knob));
        if knob == Knob::Tempo {
            p.add("Time signature…", |w, tx| {
                w.open_menu(crate::window::Menu::Signature, tx);
            });
        } else {
            p.add("Mixer controls…", move |w, tx| {
                w.show_devices(track);
                w.open_menu(crate::window::Menu::Mixer, tx);
            });
            crate::grid::gestures::devices(&mut p, track);
        }
        p.open(self, at, tx);
    }
}
