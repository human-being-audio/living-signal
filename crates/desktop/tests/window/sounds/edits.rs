//! The same source settings are reachable from either editor.

use super::{CMD, Desk, Exact, Folder, ONE, Reading, SHIFT, is_unchanged, lasts, with_sound};
use rune::{Key, Mods, a11y::Action};
use studio::Command;

#[test]
fn another_revision_or_song_makes_a_draft_stale() {
    let (folder, mut desk) = with_sound("stale-sound", 2);
    let name = folder.0.join("First.song");
    desk.screen.state.act(Command::SaveAs(name.clone()));
    desk.read();
    desk.key(Key::Command('d'), CMD);
    desk.key(Key::Command('r'), SHIFT);
    desk.letters("10");
    assert!(!desk.get("Apply sound edits").disabled);
    desk.screen.state.act(Command::Undo);
    desk.screen.frame(0.0);
    assert!(desk.find("Sound edits").is_none());
    assert!(is_unchanged(
        &desk.screen.state.studio.project().clips[0].sounds[0].reading
    ));
    desk.click(ONE);
    desk.key(Key::Command('r'), SHIFT);
    desk.click("Reverse");
    desk.screen.state.act(Command::Open(name));
    desk.read();
    assert!(desk.find("Sound edits").is_none());
    assert!(is_unchanged(
        &desk.screen.state.studio.project().clips[0].sounds[0].reading
    ));
}

#[test]
fn leaving_the_arrangement_does_not_apply_an_orphaned_draft() {
    let (_folder, mut desk) = with_sound("orphan-sound", 2);
    desk.key(Key::Command('r'), SHIFT);
    desk.letters("50");
    desk.screen.state.show_launcher();
    desk.screen.invalidate();
    desk.screen.frame(0.0);
    assert!(desk.find("Sound edits").is_none());
    desk.key(Key::Command('2'), CMD);
    assert!(!desk.get(ONE).selected);
    assert!(is_unchanged(
        &desk.screen.state.studio.project().clips[0].sounds[0].reading
    ));
}

#[test]
fn the_reader_can_change_a_fade_and_undo_cancels_the_panel_first() {
    let (_folder, mut desk) = with_sound("speak-fades", 2);
    desk.key(Key::Command('r'), SHIFT);
    for _ in 0..3 {
        assert!(
            desk.screen
                .accessibility_action_by_role("slider", "Fade out", Action::Increment, None)
                .unwrap()
        );
        desk.screen.frame(0.0);
    }
    assert_eq!(desk.get("Fade out").value, "3 ms · 144 frames");
    desk.key(Key::Command('d'), CMD);
    desk.key(Key::Command('1'), CMD);
    assert_eq!(desk.get("Fade out").value, "3 ms · 144 frames");
    desk.key(Key::Command('z'), CMD);
    assert!(desk.find("Sound edits").is_none());
    assert!(desk.get("Clip actions").focused);
    assert_eq!(
        desk.screen.state.studio.project().tracks[1]
            .placements
            .len(),
        1
    );
}

#[test]
fn drag_the_two_ends_of_the_envelope_and_apply_once() {
    let (_folder, mut desk) = with_sound("wave-handles", 2);
    desk.click("Clip actions");
    desk.click("Edit sound");
    let [x, y, width, _] = desk.get("Fade in").bounds;
    let top = y - 84.0;
    desk.pull((x + 5.0, top + 4.0), (width / 4.0, 0.0));
    assert_eq!(desk.get("Fade in").value, "250 ms · 12000 frames");
    desk.pull((x + width - 5.0, top + 4.0), (-width / 8.0, 0.0));
    assert_eq!(desk.get("Fade out").value, "125 ms · 6000 frames");
    desk.click("Apply sound edits");
    let song = desk.screen.state.studio.project();
    let w = &song.clips[0].sounds[0].reading;
    assert_eq!((w.fade_in, w.fade_out), (lasts(12_000), lasts(6_000)));
    desk.key(Key::Command('z'), CMD);
    assert!(is_unchanged(
        &desk.screen.state.studio.project().clips[0].sounds[0].reading
    ));
}

pub(super) fn two_sounds(name: &str) -> (Folder, Desk) {
    let (folder, mut desk) = with_sound(name, 2);
    desk.key(Key::Command('r'), SHIFT);
    desk.letters("10");
    desk.click("Reverse");
    desk.click("Apply sound edits");
    desk.screen.state.act(Command::AddSound {
        path: folder.sound("Two.wav", 4),
        onto: project::Onto::At {
            track: 0,
            at: timing::Quarters::ZERO,
        },
    });
    desk.read();
    desk.key(Key::Command('a'), CMD);
    (folder, desk)
}

#[test]
fn change_just_one_field_across_tracks_or_just_one_cut() {
    let (_folder, mut desk) = two_sounds("sound-mixed");
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Command('r'), SHIFT);
    assert_eq!(desk.get("Fade in").value, "Mixed");
    assert_eq!(desk.get("Reverse").description, "Mixed");
    assert!(desk.get("All cuts").checked);
    desk.key(Key::Tab, Mods::NONE);
    desk.letters("20");
    desk.click("Apply sound edits");
    let project = desk.screen.state.studio.project();
    let one = &project.clips[0].sounds[0].reading;
    let two = &project.clips[1].sounds[0].reading;
    let said = |of: &Reading| (of.fade_in, of.fade_out, of.backwards);
    assert_eq!(said(one), (lasts(480), lasts(960), true));
    assert_eq!(said(two), (Exact::ZERO, lasts(960), false));
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.key(Key::Command('r'), SHIFT);
    desk.click("All cuts");
    assert_eq!(desk.get("Fade in").value, "10 ms · 480 frames");
    desk.click("Later sound");
    assert_eq!(desk.get("Fade in").value, "0 ms · 0 frames");
    desk.click("Reverse");
    desk.click("Apply sound edits");
    let project = desk.screen.state.studio.project();
    assert_eq!(project.clips[0], before.clips[0]);
    assert!(project.clips[1].sounds[0].reading.backwards);
}

#[test]
fn bad_entry_stays_visible_until_corrected() {
    let (_folder, mut desk) = with_sound("bad-frames", 2);
    desk.key(Key::Command('r'), SHIFT);
    desk.letters("5.1234");
    assert!(desk.get("Apply sound edits").disabled);
    desk.click("Reverse");
    assert!(desk.get("Apply sound edits").disabled);
    desk.click("Remove fades");
    assert!(!desk.get("Apply sound edits").disabled);
}

#[test]
fn both_anchors_keep_the_controls_in_the_smallest_window() {
    let folder = Folder::new("room-for-fades");
    let mut desk = Desk::for_sounds((840.0, 320.0));
    desk.click("Show Arrangement");
    desk.screen.state.act(Command::AddSound {
        path: folder.sound("One.wav", 1),
        onto: project::Onto::At {
            track: 0,
            at: timing::Quarters::ZERO,
        },
    });
    desk.read();
    desk.key(Key::Command('a'), CMD);
    for clip in [false, true] {
        if clip {
            desk.click("Drums, One at 1, 1 bar");
            desk.key(Key::Enter, Mods::NONE);
            desk.click("Edit sound of One");
        } else {
            desk.key(Key::Command('r'), SHIFT);
        }
        for name in [
            "Sound edits",
            "Fade in",
            "Fade out",
            "Speed",
            "Half speed",
            "Original speed",
            "Double speed",
            "Gain",
            "Silence this sound",
            "Set gain to minus 6 dB",
            "Reset gain",
            "Reverse",
            "Frames",
            "Apply sound edits",
            "Cancel",
        ] {
            let [x, y, w, h] = desk.get(name).bounds;
            assert!(
                x >= 0.0 && y >= 0.0 && x + w <= 840.0 && y + h <= 320.0,
                "{name} in clip {clip} at {x},{y} size {w},{h}"
            );
        }
        desk.click("Cancel");
        assert!(desk.find("Sound edits").is_none());
    }
}
