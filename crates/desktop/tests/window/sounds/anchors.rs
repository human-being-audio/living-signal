//! Use the window the way a keyboard, a pointer and a screen reader do.
use super::{CMD, Desk, Folder, ONE, SHIFT, with_sound};
use rune::{
    Key, Mods,
    a11y::{Action, ActionData},
};
use studio::Command;
use timing::Quarters;

const MARK: &str = "Anchor frame";

fn open(desk: &mut Desk) {
    desk.key(Key::Command('b'), CMD);
    assert_eq!(desk.get("Beat anchors").role, "dialog");
    let slider = desk.get(MARK);
    assert_eq!(slider.role, "slider");
    assert!(slider.focused);
    assert!(slider.description.contains("one frame"));
}

fn enter(desk: &mut Desk, label: &str, number: &str) {
    desk.click(label);
    desk.key(Key::Command('a'), CMD);
    desk.letters(number);
    desk.key(Key::Enter, Mods::NONE);
}

#[test]
fn exact_beat_and_frame_are_one_edit_in_the_song_and_the_roll() {
    let (_folder, mut desk) = with_sound("anchored-key", 4);
    let before = desk.screen.state.studio.project().clone();
    open(&mut desk);
    assert_eq!(desk.get(MARK).value, "Anchor 1 of 2, beat 0, frame 0");
    desk.letter("a");
    assert_eq!(desk.get(MARK).value, "Anchor 2 of 3, beat 2, frame 48000");
    enter(&mut desk, "Beat", "3/2");
    assert_eq!(desk.get(MARK).value, "Anchor 2 of 3, beat 3/2, frame 48000");
    enter(&mut desk, "Frame", "36025");
    assert!(desk.get(MARK).focused);
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(desk.get(MARK).value, "Anchor 2 of 3, beat 3/2, frame 36026");
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.find("Beat anchors").is_none());
    assert!(desk.get("Clip actions").focused);
    assert!(desk.get(ONE).selected);
    assert!(desk.get(ONE).description.contains("Follows the beat"));
    let after = desk.screen.state.studio.project().clone();
    let p = &after.maps[0].points[1];
    assert_eq!((p.beat, p.frame), (Quarters::new(3, 2).unwrap(), 36_026));
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.key(Key::Command('z'), SHIFT);
    assert_eq!(desk.screen.state.studio.project(), &after);
    desk.click(ONE);
    desk.key(Key::Enter, Mods::NONE);
    desk.click("Beat anchors for One");
    desk.click("Next anchor");
    assert_eq!(desk.get(MARK).value, "Anchor 2 of 3, beat 3/2, frame 36026");
    desk.click("Stop following");
    assert!(desk.get("Beat anchors for One").focused);
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn a_screen_reader_can_move_an_anchor_and_cancel_without_changing_the_song() {
    let (_folder, mut desk) = with_sound("anchored-reader", 4);
    let before = desk.screen.state.studio.project().clone();
    desk.click("Clip actions");
    desk.click("Beat anchors");
    desk.click("Add anchor");
    for (action, number) in [
        (Action::SetValue, Some(50_001.0)),
        (Action::Decrement, None),
    ] {
        let data = number.map(ActionData::NumericValue);
        assert!(
            desk.screen
                .accessibility_action_by_role("slider", MARK, action, data)
                .unwrap()
        );
        desk.screen.frame(0.0);
    }
    assert_eq!(desk.get(MARK).value, "Anchor 2 of 3, beat 2, frame 50000");
    desk.click("Zoom in");
    desk.click("Remove anchor");
    assert!(desk.get("Remove anchor").disabled);
    desk.key(Key::Escape, Mods::NONE);
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert!(desk.get("Clip actions").focused);
    open(&mut desk);
    desk.letter("a");
    desk.key(Key::Command('z'), CMD);
    assert!(desk.find(MARK).is_none());
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn a_drag_can_be_cancelled_and_the_hit_can_move_on_the_next_one() {
    let (_folder, mut desk) = with_sound("anchored-drag", 4);
    open(&mut desk);
    desk.click("Add anchor");
    let [x, y, w, h] = desk.get(MARK).bounds;
    let y = y + h / 2.0;
    let first = x + w / 2.0;
    for cancel in [true, false] {
        desk.screen.pointer_down(first, y);
        desk.screen.pointer_move(first + w / 4.0, y);
        desk.screen.frame(0.0);
        assert_eq!(desk.get(MARK).value, "Anchor 2 of 3, beat 2, frame 72000");
        if cancel {
            desk.screen.cancel_pointer();
            desk.screen.frame(0.0);
            assert_eq!(desk.get(MARK).value, "Anchor 2 of 3, beat 2, frame 48000");
        } else {
            desk.screen.pointer_up(first + w / 4.0, y);
            desk.screen.frame(0.0);
        }
    }
    desk.click("Apply");
    assert_eq!(
        desk.screen.state.studio.project().maps[0].points[1].frame,
        72_000
    );
}

#[test]
fn crossed_or_incomplete_numbers_cannot_be_applied() {
    let (_folder, mut desk) = with_sound("anchored-invalid", 4);
    open(&mut desk);
    desk.letter("a");
    enter(&mut desk, "Beat", "5");
    assert!(desk.get("Apply").disabled);
    desk.click("Apply");
    assert!(desk.screen.state.studio.project().maps.is_empty());
    enter(&mut desk, "Beat", "2/");
    assert!(desk.get("Apply").disabled);
    enter(&mut desk, "Beat", "2.25");
    assert!(!desk.get("Apply").disabled);
    desk.click("Apply");
    let beat = desk.screen.state.studio.project().maps[0].points[1].beat;
    assert_eq!(beat, Quarters::new(9, 4).unwrap());
    desk.key(Key::Command('r'), SHIFT);
    assert!(desk.find("Speed").is_none());
    assert!(desk.find("Follows beat · Pitch follows speed").is_some());
    desk.click("Reverse");
    desk.click("Apply sound edits");
    assert!(
        desk.screen.state.studio.project().clips[0].sounds[0]
            .reading
            .backwards
    );
}

#[test]
fn a_compact_editor_uses_the_original_rate_and_keeps_its_actions_visible() {
    let folder = Folder::new("anchors-96");
    let mut desk = Desk::for_sounds((840.0, 320.0));
    desk.click("Show Arrangement");
    let path = folder.0.join("Mic.wav");
    let mut pcm = vec![[0.0; 2]; 192_000];
    pcm[115_000] = [0.9, -0.9];
    std::fs::write(&path, sound::write(96_000, &pcm)).unwrap();
    desk.screen.state.act(Command::AddSound {
        path,
        onto: project::Onto::At {
            track: 0,
            at: Quarters::ZERO,
        },
    });
    desk.read();
    desk.key(Key::Command('a'), CMD);
    open(&mut desk);
    desk.read();
    desk.click("Add anchor");
    assert_eq!(desk.get(MARK).value, "Anchor 2 of 3, beat 2, frame 96000");
    desk.click("Move to next transient");
    assert_eq!(desk.get(MARK).value, "Anchor 2 of 3, beat 2, frame 115000");
    desk.click("Keep pitch");
    ready(&mut desk);
    for name in [
        "Keep pitch",
        "Tune in cents",
        "Raise by one cent",
        "Lower by one cent",
        "Beat anchors",
        MARK,
        "Frame",
        "Beat",
        "Add anchor",
        "Cancel",
        "Apply",
    ] {
        let [x, y, w, h] = desk.get(name).bounds;
        assert!(
            x >= 0.0 && y >= 0.0 && w > 0.0 && h > 0.0 && x + w <= 840.0 && y + h <= 320.0,
            "{name} at {x} {y} {w} {h}"
        );
    }
    desk.click("Apply");
    let p = desk.screen.state.studio.project();
    assert_eq!(p.maps[0].rate, 96_000);
    assert_eq!(p.maps[0].points[1].frame, 115_000);
}

#[test]
fn a_change_of_song_or_view_never_commits_an_old_draft() {
    let (folder, mut desk) = with_sound("anchor-stale", 4);
    let path = folder.0.join("old.song");
    desk.screen.state.act(Command::SaveAs(path.clone()));
    desk.read();
    open(&mut desk);
    desk.letter("a");
    desk.screen.state.act(Command::Open(path));
    desk.read();
    assert!(desk.find(MARK).is_none());
    assert!(desk.screen.state.studio.project().maps.is_empty());
    desk.click(ONE);
    open(&mut desk);
    desk.screen.state.show_launcher();
    desk.screen.invalidate();
    desk.screen.frame(0.0);
    assert!(desk.find(MARK).is_none());
    assert!(desk.screen.state.studio.project().maps.is_empty());
}

fn pair(name: &str) -> (Folder, Desk) {
    let (folder, mut desk) = with_sound(name, 4);
    let path = folder.0.join("Two.wav");
    std::fs::write(&path, sound::write(48_000, &vec![[0.25, -0.25]; 96_000])).expect("sound");
    desk.screen.state.act(Command::AddSound {
        path,
        onto: project::Onto::At {
            track: 0,
            at: Quarters::ZERO,
        },
    });
    desk.read();
    desk.key(Key::Command('a'), CMD);
    (folder, desk)
}

#[test]
fn a_click_between_anchors_can_put_two_microphones_on_one_clock_then_move_only_one() {
    let (_folder, mut desk) = pair("anchors-pair");
    open(&mut desk);
    let width = desk.get(MARK).bounds[2];
    desk.press(MARK, width * 0.25, 2);
    // The pointer is in logical points. Name the exact frame by hand.
    assert!(
        desk.get(MARK)
            .value
            .starts_with("Anchor 2 of 3, beat 1, frame ")
    );
    enter(&mut desk, "Frame", "24000");
    assert_eq!(desk.get(MARK).value, "Anchor 2 of 3, beat 1, frame 24000");
    desk.click("Link selected");
    desk.click("Apply");
    let together = desk.screen.state.studio.project().clone();
    assert_eq!(together.maps.len(), 1);
    for clip in &together.clips {
        assert_eq!(clip.sounds[0].reading.map, Some(together.maps[0].id));
    }
    open(&mut desk);
    assert!(desk.find("Cut 1 of 2").is_some());
    desk.click("Next cut");
    assert!(desk.find("Cut 2 of 2").is_some());
    assert!(desk.find("One").is_some());
    desk.click("Next anchor");
    desk.click("Make independent");
    enter(&mut desk, "Frame", "25500");
    desk.click("Apply");
    let p = desk.screen.state.studio.project();
    assert_eq!(p.maps.len(), 2);
    assert_eq!(p.maps[1].points[1].frame, 25_500);
    assert_eq!(p.maps[0].points[1].frame, 24_000);
    assert_eq!(p.clips[0].sounds[0].reading.map, Some(p.maps[1].id));
    assert_eq!(p.clips[1].sounds[0].reading.map, Some(p.maps[0].id));
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &together);
}

#[test]
fn changing_the_selection_of_files_cannot_clear_an_incomplete_number() {
    let (_folder, mut desk) = pair("anchors-invalid-link");
    open(&mut desk);
    desk.letter("a");
    enter(&mut desk, "Beat", "3/");
    assert!(desk.get("Apply").disabled);
    desk.click("Link selected");
    assert!(desk.get("Apply").disabled);
    desk.click("Apply");
    assert!(desk.screen.state.studio.project().maps.is_empty());
    desk.click("Beat");
    desk.key(Key::Command('a'), CMD);
    desk.letters("3/2");
    desk.click("Apply");
    let p = desk.screen.state.studio.project();
    assert_eq!(p.maps[0].points[1].beat, Quarters::new(3, 2).unwrap());
    assert_eq!(
        p.clips[0].sounds[0].reading.map,
        p.clips[1].sounds[0].reading.map
    );
    desk.key(Key::Command('a'), CMD);
    open(&mut desk);
    assert!(desk.find("Link selected").is_none());
    enter(&mut desk, "Frame", "-");
    desk.click("Make independent");
    assert!(desk.get("Apply").disabled);
    assert!(desk.find("Stop following").is_none_or(|n| n.disabled));
}

#[test]
fn a_missing_original_reports_the_file_and_keeps_the_earlier_song() {
    let folder = Folder::new("anchors-gone");
    let mut desk = Desk::for_sounds((840.0, 320.0));
    desk.click("Show Arrangement");
    let path = folder.0.join("Mic.wav");
    std::fs::write(&path, sound::write(96_000, &vec![[0.25, -0.25]; 96_000])).unwrap();
    desk.screen.state.act(Command::AddSound {
        path: path.clone(),
        onto: project::Onto::At {
            track: 1,
            at: Quarters::ZERO,
        },
    });
    desk.read();
    let before = desk.screen.state.studio.project().clone();
    std::fs::remove_file(path).unwrap();
    desk.key(Key::Command('a'), CMD);
    open(&mut desk);
    desk.read();
    assert!(desk.get("Apply").disabled);
    assert!(desk.all().iter().any(|(name, found)| found.role == "status"
        && name.contains("Mic")
        && name.contains("isn't there")));
    desk.click("Apply");
    assert_eq!(desk.screen.state.studio.project(), &before);
}

fn ready(desk: &mut Desk) {
    let began = std::time::Instant::now();
    while desk.get("Apply").disabled {
        assert!(
            began.elapsed() < std::time::Duration::from_secs(20),
            "analysis did not finish"
        );
        desk.screen.frame(0.02);
        std::thread::yield_now();
    }
}

#[test]
fn tune_from_the_waveform_and_keep_an_incomplete_number_out_of_the_song() {
    let (_folder, mut desk) = with_sound("pitch-key", 4);
    let original = desk.screen.state.studio.project().clone();
    open(&mut desk);
    assert!(!desk.get("Keep pitch").checked);
    assert!(desk.get(MARK).description.contains("Keep pitch"));
    desk.letter("p");
    assert!(desk.get("Keep pitch").checked);
    assert!(desk.get("Tune in cents").focused);
    desk.letters("-600");
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.get(MARK).focused);
    ready(&mut desk);
    desk.click("Raise by one cent");
    enter(&mut desk, "Tune in cents", "-1201");
    assert!(desk.get("Apply").disabled);
    desk.click("Apply");
    assert_eq!(desk.screen.state.studio.project(), &original);
    enter(&mut desk, "Tune in cents", "-1200");
    assert!(desk.get("Lower by one cent").disabled);
    desk.click("Raise by one cent");
    desk.click("Apply");
    let after = desk.screen.state.studio.project().clone();
    assert_eq!(after.maps[0].stretch.as_ref().unwrap().cents, -1199);
    open(&mut desk);
    assert!(desk.get("Keep pitch").checked);
    desk.letter("p");
    assert!(!desk.get("Keep pitch").checked);
    assert!(desk.find("Tune in cents").is_none());
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.screen.state.studio.project().maps[0].stretch.is_none());
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &after);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &original);
}

#[test]
fn a_reader_can_keep_pitch_on_a_pair_or_cancel_the_search() {
    let (_folder, mut desk) = pair("pitch-reader");
    let original = desk.screen.state.studio.project().clone();
    let activate = |desk: &mut Desk, name: &str| {
        assert!(
            desk.screen
                .accessibility_action_by_role("button", name, Action::Click, None)
                .expect("button")
        );
        desk.screen.frame(0.02);
    };
    open(&mut desk);
    activate(&mut desk, "Keep pitch");
    activate(&mut desk, "Cancel");
    assert_eq!(desk.screen.state.studio.project(), &original);
    open(&mut desk);
    activate(&mut desk, "Keep pitch");
    assert!(desk.get("Keep pitch").checked);
    assert!(desk.get("Keep pitch").description.contains("Linked"));
    enter(&mut desk, "Tune in cents", "-");
    activate(&mut desk, "Link selected");
    assert!(desk.get("Apply").disabled);
    enter(&mut desk, "Tune in cents", "1200");
    assert!(desk.get("Raise by one cent").disabled);
    activate(&mut desk, "Lower by one cent");
    ready(&mut desk);
    activate(&mut desk, "Apply");
    let project = desk.screen.state.studio.project();
    assert_eq!(project.maps.len(), 1);
    assert_eq!(project.maps[0].stretch.as_ref().unwrap().cents, 1199);
    for clip in &project.clips {
        assert_eq!(clip.sounds[0].reading.map, Some(project.maps[0].id));
    }
}
