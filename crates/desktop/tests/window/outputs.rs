//! Where the sound goes is chosen where the buffer is. The room has two outputs.

use desktop::jam;
use rune::{Key, Mods};
use studio::{Command, Destination, Output, Rehearsal, Studio};

use crate::Desk;

fn enter(desk: &mut Desk) {
    desk.key(Key::Enter, Mods::default());
    desk.wait(4_800);
}

fn opened() -> Desk {
    let mut desk = Desk::with(jam(), (1_064.0, 600.0));
    desk.wait(4_800);
    desk.click("Latency 129 ms");
    desk
}

#[test]
fn an_output_and_its_channels_are_chosen_by_keyboard() {
    let mut desk = opened();
    let button = desk.get("Audio output");
    assert_eq!(
        (button.role.as_str(), button.value.as_str()),
        ("button", "System output")
    );
    assert!(desk.find("Interface").is_none(), "nobody has asked yet");
    // From the buffer sizes it is the next thing.
    desk.key(Key::Tab, Mods::default());
    assert!(desk.get("Audio output").focused);
    enter(&mut desk);
    let system = desk.get("System output");
    assert_eq!(system.role, "radio-button");
    assert_eq!(system.value, "Speakers");
    assert!(system.checked && system.focused);
    assert!(desk.find("Channels").is_none());
    for _ in 0..2 {
        desk.key(Key::Down, Mods::default());
    }
    let interface = desk.get("Interface");
    assert!(interface.focused && !interface.checked);
    assert!(desk.get("System output").checked, "nothing has changed yet");
    enter(&mut desk);
    let interface = desk.get("Interface");
    assert!(interface.checked && interface.focused);
    assert_eq!(desk.get("Audio output").value, "Interface 1 and 2");
    assert_eq!(desk.get("Channels").role, "radio-group");
    for (name, checked) in [
        ("Channels 1 and 2", true),
        ("Channels 3 and 4", false),
        ("Channels 5 and 6", false),
        ("Channels 7 and 8", false),
    ] {
        let pair = desk.get(name);
        assert_eq!(pair.role, "radio-button");
        assert_eq!(pair.checked, checked, "{name}");
    }
    desk.key(Key::Tab, Mods::default());
    assert!(desk.get("Channels 1 and 2").focused);
    desk.key(Key::Right, Mods::default());
    enter(&mut desk);
    assert!(desk.get("Channels 3 and 4").checked);
    assert_eq!(desk.get("Audio output").value, "Interface 3 and 4");
    // The one that is chosen already keeps its channels.
    desk.click("Interface");
    assert_eq!(desk.get("Audio output").value, "Interface 3 and 4");
    desk.key(Key::Escape, Mods::default());
    assert!(desk.find("Audio output").is_none());
    assert!(desk.get("Latency 129 ms").focused);
    desk.click("Latency 129 ms");
    assert_eq!(desk.get("Audio output").value, "Interface 3 and 4");
    assert!(desk.find("System output").is_none(), "it is closed again");
}

/// It takes a moment until the new stream asks for its first frames.
#[test]
fn the_focus_stays_on_a_choice_while_the_sound_card_opens_again() {
    let mut desk = opened();
    desk.key(Key::Left, Mods::default());
    enter(&mut desk);
    let smaller = desk.get("128 frames");
    assert!(smaller.checked && smaller.focused);
    desk.click("Audio output");
    desk.key(Key::Down, Mods::default());
    enter(&mut desk);
    let speakers = desk.get("Speakers");
    assert!(speakers.checked && speakers.focused);
}

#[test]
fn the_output_waits_until_the_song_has_stopped() {
    let mut desk = opened();
    desk.click("Play");
    desk.wait(24_000);
    desk.click("Audio output");
    desk.get("Stop to change");
    assert!(desk.get("Interface").disabled);
    desk.click("Interface");
    assert!(desk.get("System output").checked);
    desk.click("Stop");
    desk.wait(48_000);
    desk.click("Interface");
    desk.wait(4_800);
    assert!(desk.get("Interface").checked);
}

#[test]
fn an_output_that_is_missing_is_still_named_until_another_is_chosen() {
    let mut desk = opened();
    let speakers = Output {
        id: "speakers".into(),
        name: "Speakers".into(),
        channels: 2,
        is_system: true,
    };
    desk.click("Audio output");
    desk.click("Interface");
    desk.wait(4_800);
    desk.click("Channels 5 and 6");
    desk.wait(4_800);
    desk.click("Play");
    desk.wait(24_000);
    desk.room.has_outputs(vec![speakers]);
    desk.room.pull_out("Interface isn't there any more");
    desk.wait(4_800);
    assert_eq!(
        desk.get("Problem").description,
        "Interface isn't there any more"
    );
    desk.click("Play");
    desk.wait(24_000);
    assert_eq!(
        desk.get("Problem").description,
        "Can't find Interface 5 and 6. Using System output"
    );
    desk.click("Stop");
    desk.wait(48_000);
    // Open the list again to see what is there now.
    desk.click("Audio output");
    desk.click("Audio output");
    let missing = desk.get("Interface 5 and 6");
    assert_eq!(missing.value, "Not connected");
    assert!(missing.checked && missing.disabled);
    assert!(desk.find("Channels").is_none());
    desk.click("System output");
    desk.wait(4_800);
    assert!(desk.get("System output").checked);
    assert!(desk.find("Interface 5 and 6").is_none());
    assert!(desk.find("Problem").is_none());
}

/// Many outputs, each with as many channels as they have. The lower window is the
/// smallest there is.
#[test]
fn what_is_chosen_is_in_view_when_the_list_opens() {
    let output = |number: u16| Output {
        id: number.to_string(),
        name: format!("Bridge {number}"),
        channels: 64,
        is_system: number == 0,
    };
    for height in [600.0, 320.0] {
        let room = Rehearsal::default();
        room.has_outputs((0..20).map(output).collect());
        let mut studio = Studio::new(jam(), Box::new(room.clone()));
        studio.act(Command::Output(output(17).pairs()[20].clone()));
        let mut desk = Desk::around(studio, room, (1_064.0, height));
        desk.wait(4_800);
        desk.click("Latency 129 ms");
        for playing in [false, true] {
            if playing {
                desk.click("Play");
                desk.wait(24_000);
            }
            desk.click("Audio output");
            desk.wait(4_800);
            let inside = |outer: &str, inner: &str| {
                let [_, top, _, tall] = desk.get(outer).bounds;
                let [_, y, _, h] = desk.get(inner).bounds;
                let fits = y >= top - 0.5 && y + h <= top + tall + 0.5;
                assert!(
                    fits,
                    "{inner} at {y}, {h} tall, in {outer} at {top}, {tall} tall"
                );
            };
            inside("Outputs", "Bridge 17");
            inside("Channels", "Channels 41 and 42");
            inside("Buffer size and latency", "Outputs");
            inside("Buffer size and latency", "Channels");
            assert!(desk.get("Bridge 17").checked);
            assert!(desk.get("Channels 41 and 42").checked);
            desk.click("Audio output");
        }
    }
}

#[test]
fn a_single_output_with_two_channels_has_no_channels_to_choose() {
    let mut desk = opened();
    desk.click("Audio output");
    desk.click("Speakers");
    desk.wait(4_800);
    assert!(desk.get("Speakers").checked);
    assert!(!desk.get("System output").checked);
    assert!(desk.find("Channels").is_none());
    assert_eq!(Destination::default().name(), "System output");
}
