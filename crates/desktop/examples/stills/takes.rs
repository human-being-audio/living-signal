//! The takes that wait, under `Capture`.

use std::{thread, time::Duration};

use desktop::{Window, jam};
use project::{Edit, Named};
use studio::{Command, Rehearsal, Studio};

use super::{launch, listen};

/// Play something for some looks at it, and stop.
fn run(window: &mut Window, room: &Rehearsal, scene: usize, looks: usize) {
    window.act(launch(scene));
    listen(window, room, looks);
    window.act(Command::Stop);
    listen(window, room, looks.min(50));
}

/// `takes-empty`, `takes-one`, `takes` with four of them, two of which have recordings,
/// `takes-closed` before anybody has opened that list, `takes-playing` while the song goes
/// on, `takes-coming` while one is made, `takes-refused` after a track that one of them
/// needs is gone, and `takes-many` with long names.
pub(super) fn still(name: &str) -> Window {
    let room = Rehearsal::default();
    let mut song = jam();
    for track in song.tracks.iter_mut() {
        track.placements.clear();
    }
    let mut window = Window::new(Studio::new(song, Box::new(room.clone())));
    listen(&mut window, &room, 5);
    let runs = match name {
        "takes-empty" => 0,
        "takes-one" => 1,
        "takes-many" => 230,
        _ => 4,
    };
    for at in 0..runs {
        if at == 2 && runs == 4 {
            let choice = window.studio.choices().get(2).cloned();
            window.act(Command::Listen { track: 1, choice });
            listen(&mut window, &room, 50);
        }
        let looks = if runs > 4 { 12 } else { 350 + 400 * at };
        run(&mut window, &room, at % 2, looks);
    }
    if name == "takes-many" {
        for (at, name) in ["A kick that somebody recorded in the hall", "Bass"]
            .iter()
            .enumerate()
        {
            window.act(Command::Edit(Edit::Name {
                what: Named::Track(at),
                name: format!("{name}, the second and rather longer version of it"),
            }));
        }
    }
    window.show_takes(name != "takes-closed");
    let ids: Vec<_> = window
        .studio
        .waiting_takes()
        .map(|(take, _)| take)
        .collect();
    match name {
        "takes-playing" => {
            window.act(launch(1));
            listen(&mut window, &room, 200);
        }
        "takes-coming" => window.act(Command::CaptureTake(ids[1])),
        "takes-refused" => {
            window.act(Command::Edit(Edit::RemoveTrack(0)));
            window.act(Command::CaptureTake(ids[1]));
            while window.studio.is_capturing() {
                thread::sleep(Duration::from_millis(5));
                window.look();
            }
        }
        _ => {}
    }
    window
}
