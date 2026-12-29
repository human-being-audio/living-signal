//! The features a reader must understand before it can play the song.
use super::{
    AUDIO_PORTS, BEAT_MAP, DEVICE_CONTROLS, HELD_SAMPLES, LINE_PARTS, MACROS, MIXER_LANES,
    NOTE_CHANCE, NOTE_COPIES, Project, RACKS, SAMPLER, SLICE_PADS, STRETCH, TAKE_LANES, Value,
};

impl Project {
    pub(super) fn needs(&self, held_samples: bool, copies: bool) -> Option<Value> {
        let damaged = self.beside.needs().cloned();
        let mut all = Vec::new();
        if copies {
            all.push(Value::from(NOTE_COPIES));
        }
        if !self.maps.is_empty()
            || !self.beside.maps().is_empty()
            || self.beside.kept_map_use(None)
            || self.readings().any(|r| r.map.is_some())
        {
            all.push(Value::from(BEAT_MAP));
        }
        if self.clips.iter().any(|c| {
            c.notes
                .iter()
                .any(|n| n.chance != 1000 || n.rolls_as.is_some() || n.original_roll().is_some())
        }) || self
            .tracks
            .iter()
            .any(|t| t.placements.iter().any(|p| p.rolls.is_some()))
        {
            all.push(Value::from(NOTE_CHANCE));
        }
        if !self.comps.is_empty() || !self.beside.comps().is_empty() {
            all.push(Value::from(TAKE_LANES));
        }
        if !self.banks.is_empty()
            || !self.beside.banks().is_empty()
            || self.beside.kept_limit()
            || self.readings().any(|r| r.limit.is_some())
        {
            all.push(Value::from(SLICE_PADS));
        }
        if self.maps.iter().any(|m| m.stretch.is_some()) || self.beside.kept_stretch() {
            all.push(Value::from(STRETCH));
        }
        if self.needs_controls() {
            all.push(Value::from(DEVICE_CONTROLS));
        }
        if self.needs_mixer() {
            all.push(Value::from(MIXER_LANES));
        }
        if self.needs_lines() {
            all.push(Value::from(LINE_PARTS));
        }
        if self.has_ports() {
            all.push(Value::from(AUDIO_PORTS));
        }
        if self.has_racks() {
            all.push(Value::from(RACKS));
            if self.has_macros() {
                all.push(Value::from(MACROS));
            }
        }
        if self
            .strips()
            .flat_map(|t| &t.devices)
            .any(|d| d.kind == SAMPLER)
        {
            all.push(Value::from(SAMPLER));
        }
        if held_samples {
            all.push(Value::from(HELD_SAMPLES));
        }
        if all.is_empty() {
            return damaged;
        }
        match damaged {
            Some(Value::Array(others)) => all.extend(others),
            // A name that wasn't in a list must stay unreadable.
            Some(name @ Value::String(_)) => all.push(Value::Array(vec![name])),
            Some(other) => all.push(other),
            None => {}
        }
        Some(Value::Array(all))
    }
}
