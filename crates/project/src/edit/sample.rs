//! Setting a sample never replaces the instrument that owns its
//! knobs, lanes, note routing and position in a rack.

use crate::{Device, Id, Project, Sample, Sound};

const GONE: &str = "Choose the sampler again";
const MISSING: &str = "Choose the sound again";

impl Project {
    pub(super) fn set_sample(
        &mut self,
        on: Option<Id>,
        mut selection: Sample,
        import: Option<&Sound>,
    ) -> Result<(), &'static str> {
        if let Some(file) = import {
            if file.id != selection.sound
                || matches!(file.id, Id::MASTER | Id::NOBODY)
                || self.sound(file.id).is_some_and(|known| known != file)
            {
                return Err(MISSING);
            }
            selection.sound = self.add_sound(file);
        }
        let file = self.sound(selection.sound).ok_or(MISSING)?;
        let mut reading = selection.reading(file)?;
        if let Some(part) = on {
            let (track, slot) = self.device_at(part).ok_or(GONE)?;
            let device = self.device(part).ok_or(GONE)?;
            if !device.accepts_sample() {
                return Err(GONE);
            }
            if let Some(previous) = device.reading.as_deref() {
                if Sample::of(file, previous) == Ok(selection) {
                    return Ok(());
                }
                reading.unknown.clone_from(&previous.unknown);
            }
            let strip = self.strip_mut(track).ok_or(GONE)?;
            strip.devices[slot].reading = Some(Box::new(reading));
        } else {
            self.instrument_track(file.name.clone(), Device::sampler(reading));
        }
        Ok(())
    }
}
