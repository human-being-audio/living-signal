//! Gestures on the launcher and ordinary turns.
use headless::Quantize;
use model::{Action, Scene};
use timing::Launch;

use super::{Gesture, Launched, Reply, Run};

impl Run {
    pub(super) fn perform(&mut self, gesture: Gesture) {
        let tracks = self.player.song().track_count();
        let all = |action| Scene(vec![action; tracks]);
        let one = |track: usize, action| {
            let mut scene = all(Action::Leave);
            if let Some(on) = scene.0.get_mut(track) {
                *on = action;
            }
            scene
        };
        let back = Action::BackToArrangement;
        let (scene, row) = match gesture {
            Gesture::Hit(id) => {
                if let Some((scene, length)) = self.pads.hit(id) {
                    match self.player.hit(&scene, length) {
                        Ok(launch) => self.launched(&scene, None, launch),
                        Err(error) => self.reply(Reply::Refused(error.to_string())),
                    }
                }
                return;
            }
            Gesture::LaunchScene(row) => (self.scenes.get(row).cloned(), Some(row)),
            Gesture::LaunchSlot { track, row } => {
                let action = self.scenes.get(row).and_then(|scene| scene.0.get(track));
                (action.map(|&action| one(track, action)), Some(row))
            }
            Gesture::StopTrack(track) => (Some(one(track, Action::Stop)), None),
            Gesture::StopAll => (Some(all(Action::Stop)), None),
            Gesture::BackToArrangement(None) => (Some(all(back)), None),
            Gesture::BackToArrangement(Some(track)) => (Some(one(track, back)), None),
            Gesture::Turn { control, value } => return self.turn(control, value),
            Gesture::Reach { control, share } => {
                if let Some(knob) = self.knobs.get(control) {
                    self.turn(control, knob.at(share));
                }
                return;
            }
            Gesture::Switch(control) => {
                if let Some(knob) = self.knobs.get(control) {
                    self.turn(control, knob.other_end(self.player.knob(control)));
                }
                return;
            }
        };
        let changes = |scene: &Scene| scene.0.iter().any(|&action| action != Action::Leave);
        let Some(scene) = scene.filter(changes) else {
            return;
        };
        match self.player.launch(&scene, Quantize::Bar) {
            Ok(launch) => self.launched(&scene, row, launch),
            Err(error) => self.reply(Reply::Refused(error.to_string())),
        }
    }

    fn launched(&mut self, scene: &Scene, row: Option<usize>, launch: Launch) {
        self.touched = true;
        let at = launch.position;
        let cause = launch
            .held_by
            .and_then(|track| self.player.launch_delay(track));
        let song = self.player.song();
        for (track, action) in scene.0.iter().enumerate().take(song.track_count()) {
            let launched = self.launched.entry(song.track_id(track)).or_default();
            if *action != Action::Leave {
                // It replaces whatever was waiting for then or later.
                launched.retain(|before| before.at < at);
                launched.push(Launched {
                    at,
                    row,
                    held: launch.held_by.is_some(),
                    cause: cause.clone(),
                });
            }
        }
    }
}
