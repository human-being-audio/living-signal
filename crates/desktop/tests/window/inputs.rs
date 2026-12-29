//! What a track listens to, and what is recorded of it. The microphone of a rehearsal hears
//! the song itself.

use desktop::jam;
use rune::{Key, Mods};

use crate::{Desk, until};

/// Have the bass listen to both sides of the room.
fn choose(desk: &mut Desk) {
    desk.click("Bass input");
    assert!(desk.find("Monitor").is_none(), "nothing to hear yet");
    let all = [
        "No input",
        "Room 1",
        "Room 2",
        "Room 1 and 2",
        "Line in 1",
        "Line in 2",
        "Line in 1 and 2",
    ];
    assert_eq!(desk.choices(), all);
    desk.click("Room 1 and 2");
    desk.wait(480);
}

#[test]
fn a_track_listens_once_somebody_has_chosen_an_input() {
    let mut desk = Desk::with(jam(), (1_100.0, 700.0));
    assert!(desk.find("Bass input").is_none(), "nobody asked for it");
    desk.click("Edit");
    assert_eq!(desk.get("Bass input").value, "No input");
    assert_eq!(desk.room.open_inputs(), 0);
    choose(&mut desk);
    assert_eq!(desk.room.open_inputs(), 1);
    assert_eq!(desk.get("Bass input").value, "Room 1 and 2");
    assert_eq!(desk.get("Listening").role, "status");
    // It stays in sight, whatever is shown.
    desk.click("Edit");
    assert_eq!(desk.get("Bass input").value, "Room 1 and 2");
    assert_eq!(desk.get("Drums input").value, "No input");
    desk.click("Bass input");
    desk.click("No input");
    desk.wait(480);
    assert_eq!(desk.room.open_inputs(), 0);
    assert!(desk.find("Bass input").is_none() && desk.find("Listening").is_none());
}

#[test]
fn the_arrangement_shows_who_listens_as_well() {
    let mut desk = Desk::arrangement();
    assert!(desk.find("Bass input").is_none());
    desk.click("Edit");
    choose(&mut desk);
    assert_eq!(desk.get("Drums input").value, "No input");
    desk.click("Edit");
    assert_eq!(desk.get("Bass input").value, "Room 1 and 2");
    assert!(desk.find("Drums input").is_none(), "there is no need to");
    desk.get("Listening");
}

#[test]
fn a_recording_is_seen_while_it_grows_and_becomes_a_clip() {
    let mut desk = Desk::arrangement();
    desk.click("Edit");
    choose(&mut desk);
    desk.click("Edit");
    desk.click("Play");
    desk.wait(192_000);
    until(&mut desk, |desk| desk.find("Recording").is_some());
    assert_eq!(desk.get("Bass input").value, "Room 1 and 2, recording");
    assert_eq!(desk.get("Recording").role, "status");
    assert!(desk.find("Listening").is_none());
    let before = desk.screen.state.studio.project().sounds.len();
    desk.click("Capture");
    for _ in 0..2_000 {
        desk.wait(480);
        if desk.screen.state.studio.project().sounds.len() > before {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let project = desk.screen.state.studio.project();
    assert_eq!(
        (project.sounds.len(), &*project.sounds[0].name),
        (1, "Bass")
    );
    assert_eq!(desk.screen.state.studio.problem(), None);
    desk.click("Stop");
    desk.wait(48_000);
    // Nothing is recorded once the song has stopped, whatever is still being written.
    assert_eq!(desk.get("Listening").role, "status");
    assert!(desk.find("Recording").is_none());
}

#[test]
fn monitoring_has_its_own_switch_and_leaves_the_input_open() {
    let mut desk = Desk::with(jam(), (1_064.0, 400.0));
    desk.click("Edit");
    choose(&mut desk);
    desk.click("Bass input");
    let monitor = desk.get("Monitor");
    assert_eq!(monitor.role, "menu-item-check-box");
    assert!(!monitor.checked);
    desk.key(Key::Tab, Mods::default());
    desk.key(Key::Home, Mods::default());
    assert!(desk.get("Monitor").focused);
    desk.key(Key::Enter, Mods::default());
    desk.wait(24_000);

    let heard = desk.get("Bass input").value;
    assert!(heard.starts_with("Room 1 and 2, monitoring"), "{heard}");
    assert!(
        heard.contains("Spectral") && heard.contains("ms"),
        "{heard}"
    );
    assert_eq!(desk.get("Drums input").value, "No input");
    assert_eq!(desk.room.open_inputs(), 1);
    // A rehearsal takes 10 ms to hear itself. About 32 more frames and the
    // devices' 6,207 at 48 kHz bring that to 140 ms.
    desk.click("Monitor 140 ms");
    desk.get("Bass · Spectral");
    desk.get("Equalizer");
    desk.key(Key::Escape, Mods::default());
    desk.click("Show Arrangement");
    assert_eq!(desk.get("Bass input").value, heard);
    desk.click("Bass input");
    assert!(desk.get("Monitor").checked && desk.get("Room 1 and 2").checked);
    desk.click("Monitor");
    desk.wait(480);
    assert_eq!(desk.get("Bass input").value, "Room 1 and 2");
    assert_eq!(desk.room.open_inputs(), 1);
    desk.get("Latency 129 ms");
}

#[test]
fn the_transport_shows_the_slowest_monitor_until_the_input_goes() {
    let mut desk = Desk::with(jam(), (1_064.0, 320.0));
    desk.click("Edit");
    choose(&mut desk);
    desk.click("Bass input");
    desk.click("Monitor");
    desk.click("Drums input");
    desk.click("Room 1");
    desk.click("Drums input");
    desk.click("Monitor");
    desk.wait(24_000);
    assert_eq!(desk.room.open_inputs(), 1);
    desk.get("Monitor 140 ms");
    assert!(desk.get("Drums input").value.contains("monitoring"));
    desk.click("Mute Bass");
    desk.click("Bass input");
    assert!(desk.get("Monitor").checked);
    desk.key(Key::Escape, Mods::default());
    desk.room.unplug("Disconnected");
    desk.wait(480);
    desk.get("Latency 129 ms");
    assert_eq!(desk.get("Bass input").value, "No input");
    assert_eq!(desk.get("Drums input").value, "No input");
}

#[test]
fn a_recording_stays_visible_through_the_monitor() {
    let mut desk = Desk::with(jam(), (1_064.0, 400.0));
    desk.click("Edit");
    choose(&mut desk);
    desk.click("Bass input");
    desk.click("Monitor");
    desk.click("Play");
    desk.wait(24_000);
    until(&mut desk, |desk| desk.find("Recording").is_some());
    let heard = desk.get("Bass input").value;
    assert!(
        heard.contains("recording") && heard.contains("monitoring"),
        "{heard}"
    );
    desk.click("Bass input");
    desk.click("Room 1");
    desk.wait(480);
    assert_eq!(desk.get("Bass input").value, "Room 1, recording");
    desk.click("Bass input");
    assert!(!desk.get("Monitor").checked);
}
