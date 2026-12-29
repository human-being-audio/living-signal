//! Where the sound goes, on a computer with many outputs.

use desktop::{Window, crowd, jam};
use studio::{Command, Output, Rehearsal, Studio};

use super::{launch, listen};

fn outputs() -> Vec<Output> {
    let named = [
        ("Studio Speakers", 8),
        ("Built-in Speakers", 2),
        ("A USB interface with quite a long name (12345678)", 14),
        ("Audio Bridge 64", 64),
        ("Audio Bridge 16", 16),
        ("Audio Bridge 2-A", 2),
        ("Headset", 1),
    ];
    let output = |(name, channels): (&str, u16)| Output {
        id: name.into(),
        name: name.into(),
        channels,
        is_system: name == "Studio Speakers",
    };
    named.map(output).into()
}

/// `outputs` at rest, `outputs-crowd` while it plays, and `outputs-missing` after the
/// interface was pulled out.
pub(super) fn still(name: &str) -> Window {
    let room = Rehearsal::default();
    room.has_outputs(outputs());
    let song = if name == "outputs-crowd" {
        crowd()
    } else {
        jam()
    };
    let mut window = Window::new(Studio::new(song, Box::new(room.clone())));
    let which = if name == "outputs-crowd" { 3 } else { 2 };
    let to = outputs()[which].pairs()[1].clone();
    window.act(Command::Output(to));
    listen(&mut window, &room, 10);
    if name != "outputs" {
        window.act(launch(1));
        listen(&mut window, &room, 100);
    }
    if name == "outputs-missing" {
        room.has_outputs(outputs()[..2].to_vec());
        room.pull_out("The interface isn't there any more");
        window.look();
        window.act(Command::Play);
        listen(&mut window, &room, 50);
        window.act(Command::Stop);
        listen(&mut window, &room, 50);
    }
    window.show_latency(true);
    window.show_outputs(true);
    window
}
