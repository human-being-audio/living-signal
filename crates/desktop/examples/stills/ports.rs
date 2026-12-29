//! Connections on a playing track and on the track hearing it.
use desktop::{Window, crowd, jam};
use project::{Device, Format, Port, PortEdit, Track};
use studio::{AudioPort, AudioPorts, Command, Rehearsal, Studio, Understudies};

fn port(number: u32, name: &str, channels: u8) -> AudioPort {
    AudioPort {
        number,
        name: name.into(),
        channels,
        auxiliary: true,
        connected: false,
        stays_on: number == 4,
    }
}

fn saved(bus: &AudioPort) -> Port {
    Port {
        number: bus.number,
        name: bus.name.clone(),
        channels: bus.channels,
        auxiliary: true,
    }
}

pub(super) fn view(name: &str) -> Window {
    let many = name == "keys-crowd";
    let mut song = if many { crowd() } else { jam() };
    let on = if many { 4 } else { 1 };
    if !many {
        for name in ["Sub", "Air", "Return"] {
            song.tracks.push(Track {
                name: name.into(),
                ..Track::default()
            });
        }
    }
    let split = Device::plugin(Format::Clap, "test.Split", "Split", false);
    let device = split.id;
    let slot = song.tracks[on].devices.len();
    song.tracks[on].devices.push(split);
    let key = port(1, "Sidechain", 2);
    let low = port(2, "Low", 1);
    let high = port(3, "High", 2);
    let pick = PortEdit::Listen {
        device,
        input: saved(&key),
        source: Some((song.tracks[0].id, false)),
    };
    song.connect(&pick).expect("a sidechain");
    for (where_to, bus) in [(2, &low), (3, &high), (if many { 6 } else { 4 }, &high)] {
        let receive = PortEdit::Receive {
            track: song.tracks[where_to].id,
            device,
            output: saved(bus),
            on: true,
        };
        song.connect(&receive).expect("an output");
    }
    let room = Rehearsal::default();
    let rack = Understudies::of(&[("Split", false)], &[]);
    let inputs = vec![key, port(4, "Envelope", 1)];
    let outputs = vec![low, port(5, "Mid", 2), high];
    let ports = AudioPorts::new(inputs, outputs).expect("pairs");
    if name != "missing-ports" {
        rack.offer_ports(Format::Clap, "Split", &ports);
    }
    let studio = Studio::new(song, Box::new(room.clone())).with(Box::new(rack));
    let mut w = Window::new(studio);
    w.act(Command::Play);
    room.wait(36_000);
    w.act(Command::Dismiss);
    let page = match name {
        "keys-crowd" => Some((slot, 1, true)),
        "receivers" => Some((slot, 3, false)),
        _ => None,
    };
    w.show_connections(if name == "receiving" { 2 } else { on }, page);
    w
}
