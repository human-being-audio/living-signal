//! A populated browser with no search of this computer's plugins.
use desktop::{Window, jam};
use project::{Chain, Edit, Format};
use studio::{Command, Condition, GivenUp, Listed, Rehearsal, Studio, Understudies};

pub(super) fn open() -> Window {
    let plugin = |format, name: &str, vendor: &str, is_instrument| Listed {
        format,
        id: format!("{vendor}.{name}"),
        name: name.into(),
        vendor: vendor.into(),
        is_instrument,
    };
    let listed = vec![
        plugin(Format::Vst3, "Daybreak", "North", true),
        plugin(Format::Clap, "Daybreak", "North", true),
        plugin(Format::Clap, "Mist", "North", false),
        plugin(Format::Vst3, "Mist", "North", false),
        plugin(Format::Vst3, "Scatter", "Overtone", true),
        plugin(Format::Vst3, "Long Hall", "Overtone", false),
    ];
    let failed = vec![GivenUp {
        name: "Old Echo.vst3".into(),
        why: "Could not start".into(),
    }];
    let rack = Understudies::having(listed, failed);
    let studio = Studio::new(jam(), Box::new(Rehearsal::default())).with(Box::new(rack));
    let mut window = Window::new(studio);
    window.show_devices(1);
    window.show_library();
    window
}

/// Plugins on a track: one that runs, one that starts, and one that has stopped.
pub(super) fn plugged() -> Window {
    let plugins = [
        ("Pro-Q 4", false),
        ("Silver Room", false),
        ("Tape", false),
        ("Voice", true),
    ];
    let rack = Understudies::of(&plugins, &[("Old Reverb.clap", "it crashed")]);
    rack.set(Format::Clap, "Silver Room", &Condition::Starting);
    rack.set(
        Format::Clap,
        "Tape",
        &Condition::Stopped("it crashed".into()),
    );
    let room = Rehearsal::default();
    let studio = Studio::new(jam(), Box::new(room)).with(Box::new(rack));
    let plugins = studio.plugins();
    let effects = plugins.iter().filter(|plugin| !plugin.is_instrument);
    let effects: Vec<_> = effects.map(Listed::device).collect();
    let mut window = Window::new(studio);
    for device in effects {
        let (at, control) = (usize::MAX, None);
        let change = Chain::Add {
            at,
            device,
            control,
        };
        window.act(Command::Edit(Edit::Chain { track: 0, change }));
    }
    window.show_devices(0);
    window
}

/// The list of effects, with plugins that are there in one format or in both.
pub(super) fn choosing() -> Window {
    let one = |format, name: &str, vendor: &str| Listed {
        format,
        id: format!("{name}, {vendor}"),
        name: name.into(),
        vendor: vendor.into(),
        is_instrument: false,
    };
    let listed = vec![
        one(Format::Vst3, "Pro-Q 4", "FabFilter"),
        one(Format::Clap, "Pro-Q 4", "FabFilter"),
        one(Format::Vst3, "Abbey Road Chambers Stereo", "Waves"),
        one(Format::Clap, "Silver Room", "Tests"),
        one(Format::Vst3, "Raum", "Native Instruments"),
    ];
    let given_up = vec![GivenUp {
        name: "Old Reverb.vst3".into(),
        why: "it crashed".into(),
    }];
    let rack = Understudies::having(listed, given_up);
    let room = Rehearsal::default();
    let studio = Studio::new(jam(), Box::new(room)).with(Box::new(rack));
    let mut window = Window::new(studio);
    window.show_devices(1);
    window.show_choices("");
    window
}
