//! Audio ports are enumerated and activated with the plugin stopped.
//! Keep CLAP indices on its side of the connection and ids in the song.

use clack_extensions::{
    audio_ports::{AudioPortFlags, AudioPortInfoBuffer, AudioPortType, PluginAudioPorts},
    audio_ports_activation::{PluginAudioPortsActivation, SampleSize},
};
use clack_host::prelude::*;
use plugins::{Patch, Socket};

use super::Clap;
use crate::{
    Anything,
    ports::{Layout, Port, Side, mask},
};

impl Clap {
    pub(super) fn audio(&mut self, patch: &Patch) -> Result<Layout, Anything> {
        let mut plugin = self
            .plugin
            .inactive_plugin_handle()
            .ok_or("it is already playing")?;
        let Some(sound) = plugin.get_extension::<PluginAudioPorts>() else {
            return Ok(Layout::default());
        };
        let list = |is_input| -> Result<Vec<Port>, Anything> {
            let count = sound.count(&plugin, is_input);
            if count > 64 {
                return Err("it has too many audio ports".into());
            }
            let mut room = AudioPortInfoBuffer::new();
            let mut list = vec![];
            for index in 0..count {
                let p = sound
                    .get(&plugin, index, is_input, &mut room)
                    .ok_or("it could not describe its audio ports")?;
                let main = p.flags.contains(AudioPortFlags::IS_MAIN);
                if main && index != 0 {
                    return Err("its main audio port is out of place".into());
                }
                list.push(Port {
                    socket: Socket {
                        number: p.id.get(),
                        name: String::from_utf8_lossy(p.name).into_owned(),
                        channels: p.channel_count.try_into()?,
                        auxiliary: !main,
                    },
                    playable: p.port_type.is_none()
                        || p.port_type == AudioPortType::from_channel_count(p.channel_count),
                });
            }
            Ok(list)
        };
        let mut layout = Layout::new([list(true)?, list(false)?], patch, false)?;
        let extension = plugin.get_extension::<PluginAudioPortsActivation>();
        for (side, input) in [(&mut layout.inputs, true), (&mut layout.outputs, false)] {
            for index in 0..side.pairs.len() {
                if side.pairs[index] == Some(0) {
                    continue; // The main path starts active and stays active.
                }
                let active = side.pairs[index].is_some();
                if let Some(change) = &extension {
                    if change.set_active_audio_inactive(
                        &mut plugin,
                        input,
                        index.try_into()?,
                        active,
                        SampleSize::Float32,
                    ) {
                        continue;
                    }
                    if active {
                        return Err("it refused an audio port".into());
                    }
                }
                if !active {
                    side.stays_on(index);
                }
            }
        }
        Ok(layout)
    }
}

/// Clack 0.2.0 builds input constant bits by port index. Use its
/// writable descriptors so we can mark each *channel* instead.
pub(super) fn buffers<'a>(
    list: &'a mut AudioPorts,
    side: &Side,
    samples: &'a mut [Vec<Vec<f32>>],
    frames: usize,
    clear: bool,
) -> OutputAudioBuffers<'a> {
    let ports = samples.iter_mut().map(|port| AudioPortBuffer {
        latency: 0,
        channels: AudioPortBufferType::f32_output_only(port.iter_mut().map(|channel| {
            let piece = &mut channel[..frames];
            if clear {
                piece.fill(0.0);
            }
            piece
        })),
    });
    let mut audio = list.with_output_buffers(ports);
    for (buffer, pair) in audio.as_raw_buffers().iter_mut().zip(&side.pairs) {
        buffer.constant_mask = if pair.is_none() {
            mask(buffer.channel_count as usize)
        } else {
            0
        };
    }
    audio
}

#[expect(
    unsafe_code,
    reason = "the CLAP descriptors with channel masks must become read-only inputs"
)]
pub(super) fn inputs<'a>(
    list: &'a mut AudioPorts,
    side: &Side,
    samples: &'a mut [Vec<Vec<f32>>],
    frames: usize,
) -> InputAudioBuffers<'a> {
    let raw = buffers(list, side, samples, frames, false).into_raw_buffers();
    // SAFETY: buffers borrows the descriptors and their distinct
    // channels for 'a, slicing every channel to exactly frames.
    // An empty list has no pointers and still carries the piece length.
    unsafe { InputAudioBuffers::from_raw_buffers(raw, u32::try_from(frames).unwrap_or(0)) }
}
