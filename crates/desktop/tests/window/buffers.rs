//! The sound card can give us a different buffer from the one we asked for.

use desktop::jam;
use rune::{Key, Mods};

use crate::Desk;

#[test]
fn the_buffer_is_chosen_by_keyboard_and_the_output_is_what_actually_arrived() {
    let mut desk = Desk::with(jam(), (1_064.0, 320.0));
    desk.wait(4_800);
    desk.click("Latency 129 ms");
    assert_eq!(desk.get("Buffer size").role, "radio-group");
    for frames in [32, 64, 128, 256, 512, 1024] {
        let choice = desk.get(&format!("{frames} frames"));
        assert_eq!(choice.role, "radio-button");
        assert_eq!(choice.checked, frames == 256);
        assert!(!choice.disabled);
    }
    assert_eq!(desk.get("Output").value, "480 frames · 10 ms");
    assert!(desk.get("256 frames").focused);
    desk.key(Key::Left, Mods::default());
    assert!(desk.get("128 frames").focused);
    assert!(desk.get("256 frames").checked, "nothing has changed yet");
    desk.key(Key::Enter, Mods::default());
    desk.wait(4_800);
    assert!(desk.get("128 frames").checked);
    assert_eq!(desk.get("Output").value, "128 frames · 2.7 ms");
    desk.key(Key::Escape, Mods::default());
    assert!(desk.find("Buffer size").is_none());
    assert!(desk.get("Latency 129 ms").focused);
}

#[test]
fn the_buffer_waits_until_the_song_has_stopped() {
    let mut desk = Desk::with(jam(), (1_064.0, 400.0));
    desk.click("Play");
    desk.wait(24_000);
    desk.click("Latency 129 ms");
    desk.get("Stop to change");
    assert!(desk.get("64 frames").disabled);
    desk.click("64 frames");
    assert!(desk.get("256 frames").checked);
    desk.click("Stop");
    desk.wait(48_000);
    assert!(desk.find("Stop to change").is_none());
    desk.click("64 frames");
    desk.wait(4_800);
    assert!(desk.get("64 frames").checked);
    assert_eq!(desk.get("Output").value, "64 frames · 1.3 ms");
}

#[test]
fn the_open_list_keeps_up_with_the_sound_card_even_at_rest() {
    let mut desk = Desk::new();
    desk.wait(4_800);
    desk.click("Latency 129 ms");
    desk.get("0 missed deadlines");
    desk.get("0 dropouts");
    assert!(desk.find("Try a larger buffer").is_none());
    desk.room.faults(3, 1);
    desk.wait(9_600);
    desk.get("3 missed deadlines");
    desk.get("1 dropout");
    desk.get("Try a larger buffer");
    desk.click("1024 frames");
    desk.wait(10_240);
    assert!(desk.get("1024 frames").checked);
    assert_eq!(desk.get("Output").value, "1024 frames · 21 ms");
    assert!(desk.find("Try a larger buffer").is_none());
}

#[test]
fn the_panel_shows_why_the_input_is_still_busy_after_stop() {
    let mut desk = Desk::with(jam(), (1_064.0, 440.0));
    desk.click("Edit");
    desk.click("Bass input");
    desk.click("Room 1 and 2");
    desk.click("Play");
    desk.wait(24_000);
    desk.click("Stop");
    desk.wait(4_800);
    desk.click("Latency 129 ms");
    desk.get("Finishing recording");
    assert!(desk.get("32 frames").disabled);
}
