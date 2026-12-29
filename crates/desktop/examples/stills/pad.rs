//! Hands on one axis of a pad and on a dial, with a lane for each.
use desktop::{Window, jam};
use studio::{Command, Rehearsal, Studio};

pub(super) fn held() -> Window {
    let room = Rehearsal::default();
    let mut song = jam();
    song.controls.clear();
    let mut window = Window::new(Studio::new(song, Box::new(room.clone())));
    for (device, setting) in [(0, 0), (0, 1), (5, 0)] {
        window.act(Command::Automate {
            track: 1,
            device,
            setting,
        });
    }
    window.show_devices(1);
    window.act(Command::Play);
    super::listen(&mut window, &room, 20);
    for (control, value) in [(0, 2_190.0), (2, 12.0)] {
        window.act(Command::Turn { control, value });
    }
    super::listen(&mut window, &room, 20);
    window
}
