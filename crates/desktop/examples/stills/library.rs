//! A populated browser with no search of this computer's plugins.
use desktop::{Window, jam};
use project::Format;
use studio::{GivenUp, Listed, Rehearsal, Studio, Understudies};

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
