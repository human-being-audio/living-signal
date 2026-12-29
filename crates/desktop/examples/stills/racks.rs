//! A bass with the attack of a second layer.
use desktop::{Window, crowd, jam};
use project::{Device, Layer, Macro, Push, racks::INSTRUMENT};
use studio::{Command, KNOWN, Rehearsal, Studio};

pub(super) fn view(name: &str) -> Window {
    let many = matches!(name, "rack-crowd" | "macro-crowd" | "saved-crowd");
    let mut song = if many { crowd() } else { jam() };
    let on = if many { 4 } else { 1 };
    let sub = Layer::new("Round bass");
    let hard = Layer {
        velocity: [32_768, u16::MAX],
        keys: [24, 72],
        selector: [32, 127],
        ..Layer::new("Hard attack")
    };
    let mut rack = Device::rack(INSTRUMENT, vec![sub.clone(), hard.clone()]);
    rack.settings.insert("selector".into(), 80.into());
    let part = if matches!(name, "rack" | "rack-crowd") {
        rack.id
    } else {
        hard.id
    };
    let rack_id = rack.id;
    let chain = &mut song.tracks[on].devices;
    chain[0].layer = Some(sub.id);
    chain.insert(0, rack);
    let more = ["kick", "drive", "echo"].map(|kind| {
        KNOWN
            .iter()
            .find(|k| k.kind == kind)
            .expect("known")
            .device()
            .inside(&hard)
    });
    chain.splice(2..2, more);
    let mut dirt = Macro::new("Dirt");
    let focus = dirt.id;
    if name.starts_with("macro") {
        dirt.value = 0.5;
        dirt.routes = vec![
            Push::new(chain[1].id, "cutoff", 0., 600.),
            Push::new(chain[3].id, "drive", -1., 2.),
            Push::new(chain[4].id, "feedback", 8., -15.),
        ];
        let mut attack = Macro::new("Hard attack");
        attack.value = 0.67;
        attack.routes = vec![
            Push::new(chain[2].id, "pitch", -12., 8.),
            Push::new(rack_id, "selector", -35., 40.),
        ];
        let mut macros = vec![dirt, attack];
        for (n, value) in [("Width", 0.28), ("Tail", 0.52)] {
            let mut m = Macro::new(n);
            m.value = value;
            m.routes = vec![if n == "Tail" {
                Push::new(chain[2].id, "decay", -75., 75.)
            } else {
                Push::new(chain[1].id, "spread", -0.25, 2.)
            }];
            macros.push(m);
        }
        if name == "macro-small" {
            macros.extend(
                [
                    "Low end",
                    "Send to space",
                    "Movement",
                    "Push into the next phrase",
                ]
                .map(Macro::new),
            );
        }
        chain[0].rack.as_mut().expect("rack").macros = macros;
    }
    let room = Rehearsal::default();
    let mut w = Window::new(Studio::new(song, Box::new(room.clone())));
    match name {
        "saved-rack" | "saved-crowd" | "rack-details" => {
            let reply = studio::RackResult::Saved {
                rack: rack_id,
                path: "Low tide.rack".into(),
                left: vec![
                    "Automation of Cutoff".into(),
                    "Controller assignments".into(),
                    "Ducker 6 listening to Kick".into(),
                ],
                stored: vec!["Colour".into()],
            };
            w.show_saved_rack(reply, name == "rack-details");
        }
        "macro-heard" => w.show_controls(on, 1),
        "macro-routes" => w.show_macros(on, rack_id, Some(focus)),
        "macros" | "macro-crowd" | "macro-small" => w.show_macros(on, rack_id, None),
        _ => w.show_rack(on, part, name == "rack-devices"),
    }
    w.act(super::launch(0));
    super::listen(&mut w, &room, 44);
    w.act(Command::Dismiss);
    w
}
