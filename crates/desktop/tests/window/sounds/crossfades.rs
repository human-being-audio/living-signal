//! Both placements, one duration and a single step back.
use super::{CMD, Desk, Folder, ONE, SHIFT, lasts, with_sound};
use project::{Edit, Exact, Id};
use rune::{Key, Mods, a11y::Action};
use studio::Command;
use timing::Quarters;

fn joined_desk(name: &str) -> (Folder, Desk) {
    let (folder, mut desk) = with_sound(name, 3);
    split(&mut desk);
    (folder, desk)
}

fn split(desk: &mut Desk) {
    let p = desk.screen.state.studio.project().tracks[1].placements[0];
    let a = project::Placement {
        length: Quarters::whole(2),
        ..p
    };
    let b = project::Placement {
        at: Quarters::whole(2),
        id: Id::new(),
        ..a
    };
    desk.screen.state.act(Command::Edit(Edit::Place {
        remove: vec![(1, p)],
        add: vec![(1, a), (1, b)],
    }));
    desk.screen.frame(0.0);
    desk.key(Key::Command('a'), CMD);
}

fn fade(desk: &Desk) -> Option<Exact> {
    let song = desk.screen.state.studio.project();
    let clip = song.tracks[1].placements[1].clip as usize;
    let b = song.clips[clip].sounds.last()?;
    b.crossfade.as_ref()?;
    Some(b.reading.fade_in)
}

#[test]
fn type_a_duration_from_the_menu_then_change_frames_by_keyboard_and_undo() {
    let (_folder, mut desk) = joined_desk("join-type");
    let before = desk.screen.state.studio.project().clone();
    desk.click("Clip actions");
    assert_eq!(desk.get("Crossfade").role, "menu-item");
    desk.click("Crossfade");
    let slider = desk.get("Crossfade length");
    assert_eq!(slider.role, "slider");
    assert!(slider.focused);
    assert_eq!(slider.value, "10 ms · 480 frames");
    desk.letters("15.125");
    assert_eq!(desk.get("Crossfade length").value, "15.125 ms · 726 frames");
    assert_eq!(fade(&desk), None);
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(fade(&desk), Some(lasts(726)));
    assert!(desk.find("Crossfade length").is_none());
    desk.key(Key::Command('f'), SHIFT);
    desk.key(
        Key::Right,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(fade(&desk), Some(lasts(727)));
    desk.key(Key::Command('z'), CMD);
    assert_eq!(fade(&desk), Some(lasts(726)));
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.key(Key::Command('z'), SHIFT);
    assert_eq!(fade(&desk), Some(lasts(726)));
}

#[test]
fn a_reader_can_step_the_length_and_a_cancel_or_another_edit_clears_the_preview() {
    let (_folder, mut desk) = joined_desk("join-action");
    desk.key(Key::Command('f'), SHIFT);
    assert!(
        desk.screen
            .accessibility_action_by_role("slider", "Crossfade length", Action::Increment, None)
            .unwrap()
    );
    desk.screen.frame(0.0);
    assert_eq!(desk.get("Crossfade length").value, "11 ms · 528 frames");
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.get("Clip actions").focused);
    assert_eq!(fade(&desk), None);
    desk.key(Key::Command('f'), SHIFT);
    desk.key(Key::Command('z'), CMD);
    assert!(desk.find("Crossfade length").is_none());
    assert_eq!(fade(&desk), None);
    desk.key(Key::Command('f'), SHIFT);
    desk.screen.state.act(Command::Undo);
    desk.screen.frame(0.0);
    assert!(desk.find("Crossfade length").is_none());
    assert!(desk.find(ONE).is_some());
}

#[test]
fn a_short_handle_limits_drag_and_typing_and_crossfades_can_be_removed() {
    let (_folder, mut desk) = joined_desk("join-pull");
    desk.key(Key::Command('f'), SHIFT);
    let [x, y, w, _] = desk.get("Crossfade length").bounds;
    desk.pull((x + 2.0, y + 12.0), (w / 2.0 - 2.0, 0.0));
    assert_eq!(desk.get("Crossfade length").value, "250 ms · 12000 frames");
    desk.letters("501");
    assert!(desk.get("Apply crossfade").disabled);
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(fade(&desk), None);
    desk.key(Key::Escape, Mods::NONE);
    desk.key(Key::Command('f'), SHIFT);
    desk.click("Frames");
    desk.letters("24000");
    desk.click("Apply crossfade");
    assert_eq!(fade(&desk), Some(lasts(24_000)));
    desk.key(Key::Command('f'), SHIFT);
    desk.click("Remove crossfade");
    assert_eq!(fade(&desk), None);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(fade(&desk), Some(lasts(24_000)));
    desk.click("Clip actions");
    desk.click("Remove crossfades");
    assert_eq!(fade(&desk), None);
}

#[test]
fn the_clip_editor_can_remove_a_join_even_after_the_phrase_moves_to_the_launcher() {
    let (_folder, mut desk) = joined_desk("join-scene");
    desk.key(Key::Command('f'), SHIFT);
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(fade(&desk), Some(lasts(480)));
    assert!(
        desk.all()
            .iter()
            .any(|(_, e)| e.selected && e.description.contains("Crossfade"))
    );
    desk.key(Key::Command('c'), SHIFT);
    assert!(
        desk.all()
            .iter()
            .any(|(name, e)| name.starts_with("Voice, ") && e.description.contains("Crossfade"))
    );
    let song = desk.screen.state.studio.project();
    let Some(project::Slot::Clip(clip)) = song.scenes.last().and_then(|r| r.slots.get(1)) else {
        panic!("expected the new scene")
    };
    let index = *clip as usize;
    let name = song.clips[index].name.clone();
    desk.screen.state.show_notes(index, false);
    desk.screen.invalidate();
    desk.screen.frame(0.0);
    desk.click(&format!("Remove crossfades from {name}"));
    assert!(desk.find(&format!("Edit sound of {name}")).is_some());
    desk.key(Key::Command('z'), CMD);
    assert!(
        desk.find(&format!("Remove crossfades from {name}"))
            .is_some()
    );
}

#[test]
fn a_short_window_keeps_the_menu_command_and_every_dialog_button_in_reach() {
    let folder = Folder::new("small-crossfade");
    let mut desk = Desk::for_sounds((840.0, 320.0));
    desk.click("Show Arrangement");
    desk.screen.state.act(Command::AddSound {
        path: folder.sound("One.wav", 3),
        onto: project::Onto::At {
            track: 1,
            at: Quarters::ZERO,
        },
    });
    desk.read();
    split(&mut desk);
    desk.click("Clip actions");
    desk.click("Crossfade");
    for name in [
        "Crossfade",
        "Crossfade length",
        "Frames",
        "ms",
        "Cancel",
        "Apply crossfade",
    ] {
        let [x, y, w, h] = desk.get(name).bounds;
        assert!(
            x >= 0.0 && y >= 0.0 && x + w <= 840.0 && y + h <= 320.0,
            "{name} is out of bounds"
        );
    }
    desk.click("Apply crossfade");
    assert_eq!(fade(&desk), Some(lasts(480)));
    desk.click("Clip actions");
    desk.click("Remove crossfades");
    assert_eq!(fade(&desk), None);
}

#[test]
fn a_long_phrase_name_cannot_push_the_editor_controls_out_of_a_short_window() {
    let folder = Folder::new("long-crossfade");
    let mut desk = Desk::for_sounds((840.0, 320.0));
    desk.click("Show Arrangement");
    desk.screen.state.act(Command::AddSound {
        path: folder.sound(
            "Electric piano through the old echo on the far side of the stage.wav",
            3,
        ),
        onto: project::Onto::At {
            track: 1,
            at: Quarters::ZERO,
        },
    });
    desk.read();
    split(&mut desk);
    desk.key(Key::Command('f'), SHIFT);
    desk.key(Key::Enter, Mods::NONE);
    let song = desk.screen.state.studio.project();
    let index = song.tracks[1].placements[1].clip as usize;
    let name = song.clips[index].name.clone();
    desk.screen.state.show_notes(index, false);
    desk.screen.invalidate();
    desk.screen.frame(0.0);
    for button in [
        "Close notes",
        "Zoom out of clip",
        &format!("Remove crossfades from {name}"),
        &format!("Rename {name}"),
    ] {
        let [x, y, w, h] = desk.get(button).bounds;
        assert!(
            x >= 0.0 && y >= 0.0 && w >= 20.0 && x + w <= 840.0 && y + h <= 320.0,
            "{button} out of bounds at {x}, {y} with size {w} × {h}"
        );
    }
    desk.click("Close notes");
    assert!(desk.find("Close notes").is_none());
}
