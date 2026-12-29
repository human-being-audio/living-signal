//! Device inputs that stay in the song when a source cannot play.

use super::{Device, Of, OrKept, OtherInput, Reader, WrittenDevice, WrittenInput, at, owned};
use serde_json::Value;

impl Reader<'_> {
    pub(super) fn device(&mut self, track: &str, device: WrittenDevice<'_>) -> Device {
        let WrittenDevice {
            id,
            kind,
            sound,
            layer,
            rack,
            inputs,
            settings,
            unknown,
        } = device;
        let mut unknown = owned(unknown);
        let xy = Device::read_axes(&mut unknown);
        if unknown.contains_key("xy") {
            self.mends.keep(format!(
                "X/Y controls on {track} that can't be read, which are kept"
            ));
        }
        let mut device = Device {
            xy,
            id,
            kind: kind.into_owned(),
            sound,
            settings: settings.into_owned(),
            reading: None,
            layer,
            rack: rack.map(|rack| Box::new(rack.into_owned())),
            inputs: crate::Connections::default(),
            unknown,
        };
        let inputs = inputs.map(|list| match list {
            crate::format::parts::DeviceInputs::Other(value) => value,
            crate::format::parts::DeviceInputs::Ducker(known) => {
                serde_json::to_value(known).unwrap_or_default()
            }
        });
        if device.is_plugin() {
            device.inputs = crate::Connections::read(inputs, true, track, self.mends);
            return device;
        }
        if !device.can_listen() {
            if let Some(inputs) = inputs {
                device.unknown.insert("inputs".into(), inputs);
            }
            return device;
        }
        if device.settings.remove(Device::BY).is_some() {
            // It would be taken for the place of a track.
            let what = format!("a setting of the {} on {track}", device.kind);
            self.mends.add(format!("{what} that can't be read"));
        }
        let mut inputs: Vec<OrKept<WrittenInput<'_>>> = match inputs {
            Some(Value::Array(entries)) => entries
                .into_iter()
                .map(|raw| crate::json::part(&raw).map_or(OrKept::Kept(raw), OrKept::Part))
                .collect(),
            None => vec![],
            Some(other) => {
                device.unknown.insert("inputs".into(), other);
                self.mends.keep(format!(
                    "what the ducker on {track} listens to, which is kept"
                ));
                return device;
            }
        };
        let key = inputs.iter().position(OrKept::is_key);
        let key = key.map(|at| inputs.remove(at));
        let place = key.as_ref().and_then(OrKept::part);
        // Naming a port cannot be a request for the default sound.
        let place = place.filter(|input| !input.unknown.contains_key("port"));
        let place = place.and_then(|input| at(&self.places.tracks, &input.part));
        let lost = match key {
            Some(OrKept::Part(input)) if place.is_some() => {
                self.beside.keep(Of::Input(id), owned(input.unknown));
                None
            }
            lost => lost.map(|lost| self.other_input(lost)),
        };
        let kind = &device.kind;
        if lost.is_some() {
            let what = format!("what the {kind} on {track} listens to, which is kept");
            self.mends.keep(what);
        }
        let mut others = vec![];
        for input in inputs {
            if input.part().is_none() {
                let what = format!("an input of the {kind} on {track} that can't be read");
                self.mends.keep(format!("{what}, which is kept"));
            }
            others.push(self.other_input(input));
        }
        self.beside.keep_inputs(id, lost, others);
        device.listen_to(place);
        device
    }

    fn other_input(&self, input: OrKept<WrittenInput<'_>>) -> OtherInput {
        match input {
            OrKept::Part(input) => {
                let mut fields = owned(input.unknown);
                fields.extend(input.into.map(|into| ("into".into(), into)));
                OtherInput::From {
                    part: input.part,
                    was_track: self.places.tracks.contains_key(&input.part),
                    fields,
                }
            }
            OrKept::Kept(damaged) => OtherInput::Damaged(damaged),
        }
    }
}
