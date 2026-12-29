use clack_extensions::{
    audio_ports::{
        AudioPortFlags, AudioPortInfo, AudioPortInfoWriter, AudioPortType, PluginAudioPortsImpl,
    },
    audio_ports_activation::{
        PluginAudioPortsActivationImpl, PluginAudioPortsActivationSetImpl, SampleSize,
    },
};
use clack_plugin::prelude::*;

use super::{MainThread, Processor};
use crate::routes::{NAMES, Routes, Sample, WIDTH};

impl PluginAudioPortsImpl for MainThread<'_> {
    fn count(&self, input: bool) -> u32 {
        if let Some(routes) = &self.shared.routes {
            return u32::try_from(routes.count(input)).unwrap_or(0);
        }
        u32::from(self.shared.audio_ports.is_none() && (input || self.shared.settings.has_output()))
    }

    fn get(&self, index: u32, input: bool, writer: &mut AudioPortInfoWriter) {
        let bus = self
            .shared
            .routes
            .as_ref()
            .map_or(0, |r| r.bus(input, index as usize));
        let channels = WIDTH[bus];
        writer.set(&AudioPortInfo {
            id: ClapId::new([0, 30, 20, 10][bus]),
            name: NAMES[bus].as_bytes(),
            channel_count: channels,
            flags: if bus == 0 {
                AudioPortFlags::IS_MAIN
            } else {
                AudioPortFlags::empty()
            },
            port_type: AudioPortType::from_channel_count(channels),
            in_place_pair: None,
        });
    }
}

impl PluginAudioPortsActivationImpl for MainThread<'_> {
    fn can_activate_while_processing(&self) -> bool {
        false
    }
}

impl PluginAudioPortsActivationSetImpl for MainThread<'_> {
    fn set_active(&self, input: bool, index: u32, on: bool, size: SampleSize) -> bool {
        matches!(size, SampleSize::Float32)
            && self
                .shared
                .routes
                .as_ref()
                .is_some_and(|r| r.set(input, index as usize, on))
    }
}

impl PluginAudioPortsActivationSetImpl for Processor<'_> {
    fn set_active(&self, _: bool, _: u32, _: bool, _: SampleSize) -> bool {
        false
    }
}

const BAD: PluginError = PluginError::Message("the wrong ports were active");

pub(super) fn play(
    routes: &Routes,
    mut audio: Audio,
    room: &mut [Sample],
) -> Result<ProcessStatus, PluginError> {
    let heard = room.get_mut(..audio.frames_count() as usize).ok_or(BAD)?;
    heard.fill(Sample::default());
    if audio.input_port_count() != routes.count(true)
        || audio.output_port_count() != routes.count(false)
    {
        return Err(BAD);
    }
    for (i, p) in audio.raw_input_buffers().iter().enumerate() {
        if !routes.ready(true, i, routes.bus(true, i), p.constant_mask) {
            return Err(BAD);
        }
    }
    for (i, p) in audio.raw_output_buffers().iter().enumerate() {
        if !routes.ready(false, i, routes.bus(false, i), p.constant_mask) {
            return Err(BAD);
        }
    }
    for (index, port) in audio.input_ports().enumerate() {
        let bus = routes.bus(true, index);
        if port.channel_count() != WIDTH[bus] {
            return Err(BAD);
        }
        let channels = port.channels()?.into_f32().ok_or(BAD)?;
        for (side, channel) in channels.iter().enumerate() {
            for (frame, &sample) in heard.iter_mut().zip(channel) {
                if !routes.connected(bus) && sample != 0.0 {
                    return Err(BAD);
                }
                frame.0[bus][side] = sample;
            }
        }
    }
    for (index, mut port) in audio.output_ports().enumerate() {
        let bus = routes.bus(false, index);
        if port.channel_count() != WIDTH[bus] {
            return Err(BAD);
        }
        let mut channels = port.channels()?.into_f32().ok_or(BAD)?;
        for side in 0..WIDTH[bus] {
            let channel = channels.channel_mut(side).ok_or(BAD)?;
            for (frame, sample) in heard.iter().zip(channel) {
                if *sample != 0.0 {
                    return Err(BAD);
                }
                if routes.connected(bus) {
                    *sample = frame.out(bus, side as usize);
                }
            }
        }
    }
    Ok(ProcessStatus::Continue)
}
