//! The named device destination must follow the chain without another search.
use super::{Desk, ECHO, Key, Mods, OPEN, Project, SEARCH, instruments, jam};
use project::{Device, Edit, Layer, Region, Track, racks::INSTRUMENT};
use studio::Command;

const INSERT: &str = "Insert at 2 · Bass";

fn gap() -> Desk {
    let mut d = instruments(jam());
    d.click("Devices of Bass");
    d.click(OPEN);
    d.click("Insert after Bass 1");
    d.letters("echo");
    d.get(INSERT);
    d
}

fn change(d: &mut Desk) {
    let region = d.screen.state.studio.project().region;
    d.screen.state.act(Command::Edit(Edit::Loop(Region {
        on: !region.on,
        ..region
    })));
    d.screen.frame(0.);
}

#[test]
fn changing_tracks_updates_the_footer_and_accepts_click_return_and_double_click() {
    for how in 0..3 {
        let mut d = gap();
        let bass = d.get("Devices of Bass").value;
        d.click("Devices of Mix");
        assert_eq!(d.get(SEARCH).value, "echo");
        d.get("Add to Mix");
        assert!(d.find(INSERT).is_none());
        match how {
            0 => d.click("Add to Mix"),
            1 => {
                d.click(SEARCH);
                d.key(Key::Enter, Mods::NONE);
            }
            _ => {
                d.click(ECHO);
                d.click(ECHO);
            }
        }
        assert_eq!(d.get("Devices of Mix").value, "Soft clipper, Echo");
        assert_eq!(d.get("Devices of Bass").value, bass);
    }
}

#[test]
fn leaving_and_returning_does_not_revive_an_old_insert() {
    let mut d = gap();
    d.click("Devices of Mix");
    d.click("Devices of Bass");
    d.get("Add to Bass");
    assert!(d.find(INSERT).is_none());
}

#[test]
fn an_edit_retires_the_insert_even_after_undo() {
    let mut d = gap();
    let bass = d.get("Devices of Bass").value;
    change(&mut d);
    d.get("Add to Bass");
    d.click("Undo");
    d.click("Add to Bass");
    assert_eq!(d.get("Devices of Bass").value, format!("{bass}, Echo"));
}

#[test]
fn deleting_the_target_offers_a_new_track_and_preserves_the_neighbour() {
    let mut d = gap();
    d.screen.state.act(Command::Edit(Edit::RemoveTrack(1)));
    d.screen.frame(0.);
    assert!(d.find("Devices of Bass").is_none());
    let before = d.screen.state.studio.project().tracks.clone();
    d.click("New track with Echo");
    let tracks = &d.screen.state.studio.project().tracks;
    assert_eq!(tracks.len(), before.len() + 1);
    for (i, track) in before.iter().enumerate() {
        assert_eq!(&tracks[i], track);
    }
    assert_eq!(tracks[before.len()].devices[0].kind, "echo");
}

#[test]
fn a_new_song_has_no_insert_even_at_the_same_undo_depth() {
    let mut d = gap();
    d.key(Key::Command('n'), Mods::CMD);
    d.wait(480);
    assert!(d.screen.state.studio.project().tracks.is_empty());
    assert!(d.find(INSERT).is_none());
    if d.find(SEARCH).is_none() {
        d.click(OPEN);
    }
    d.click("New track with Echo");
    assert_eq!(d.get("Devices of Echo").value, "Echo");
}

#[test]
fn leaving_a_layer_inserts_after_the_complete_rack() {
    let low = Layer::new("Low");
    let high = Layer::new("High");
    let rack = Device::rack(INSTRUMENT, vec![low.clone(), high.clone()]);
    let bass = jam().tracks[1].devices[0].clone();
    let track = Track {
        name: "Pair".into(),
        devices: vec![rack, bass.clone().inside(&low), bass.inside(&high)],
        ..Track::default()
    };
    let mut d = instruments(Project {
        tracks: vec![track].into(),
        ..Project::default()
    });
    d.click("Devices of Pair");
    d.click(OPEN);
    d.click("Chains of Instrument rack 1");
    d.click("Devices in chain 1 · Low");
    d.click("Insert after Bass 2");
    d.letters("echo");
    d.get("Insert at 3 · Pair");
    d.click("Back to rack");
    d.click("Close racks");
    d.click("Add to Pair");
    let devices = &d.screen.state.studio.project().tracks[0].devices;
    assert_eq!(devices.len(), 4);
    assert_eq!(devices[1].layer, Some(low.id));
    assert_eq!(devices[2].layer, Some(high.id));
    assert_eq!(devices[3].layer, None);
    assert_eq!(devices[3].kind, "echo");
}

fn centre(d: &Desk, name: &str) -> (f32, f32) {
    let [left, top, width, height] = d.get(name).bounds;
    (left + width / 2., top + height / 2.)
}

#[test]
fn changing_destination_during_a_press_cannot_load_the_effect() {
    let mut d = gap();
    let (x, y) = centre(&d, INSERT);
    let before = d.screen.state.studio.project().clone();
    d.screen.pointer_down(x, y);
    d.screen.state.show_devices(before.tracks.len());
    d.screen.frame(0.);
    d.screen.pointer_up(x, y);
    d.screen.frame(0.);
    assert_eq!(d.screen.state.studio.project(), &before);
    d.click("Add to Mix");
    assert_eq!(d.get("Devices of Mix").value, "Soft clipper, Echo");
}

#[test]
fn a_press_on_an_append_action_cannot_follow_a_change_of_chain() {
    let mut d = gap();
    d.click("Devices of Mix");
    let (x, y) = centre(&d, "Add to Mix");
    let before = d.screen.state.studio.project().clone();
    d.screen.pointer_down(x, y);
    d.screen.state.show_devices(1);
    d.screen.frame(0.);
    d.screen.pointer_up(x, y);
    d.screen.frame(0.);
    assert_eq!(d.screen.state.studio.project(), &before);
    d.get("Add to Bass");
}

#[test]
fn a_drag_started_at_an_insert_cannot_land_after_the_selection_changes() {
    let mut d = gap();
    let before = d.screen.state.studio.project().clone();
    let (x, y) = centre(&d, ECHO);
    let (tx, ty) = centre(&d, "Keys play Drums");
    d.screen.pointer_down(x, y);
    d.screen
        .pointer_move(f32::midpoint(x, tx), f32::midpoint(y, ty));
    d.screen.frame(0.);
    d.screen.state.show_devices(before.tracks.len());
    d.screen.frame(0.);
    d.screen.pointer_move(tx, ty);
    d.screen.frame(0.);
    d.screen.pointer_up(tx, ty);
    d.screen.frame(0.);
    assert_eq!(
        d.screen.state.studio.project().tracks[0].devices,
        before.tracks[0].devices
    );
    d.get("Add to Mix");
}

#[test]
fn a_result_keeps_keyboard_focus_when_an_edit_changes_its_destination() {
    let mut d = gap();
    d.key(Key::Down, Mods::NONE);
    assert!(d.get(ECHO).focused);
    let bass = d.get("Devices of Bass").value;
    change(&mut d);
    d.get("Add to Bass");
    assert!(d.get(ECHO).focused);
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.get("Devices of Bass").value, format!("{bass}, Echo"));
}

#[test]
fn a_held_chain_target_cannot_add_an_effect_to_the_next_chain() {
    let mut d = gap();
    d.click("Devices of Drums");
    let [left, top, width, height] = d.get("Add Echo to Drums").bounds;
    // Both targets cover this point, so leaving the old bounds cannot save us.
    let (x, y) = (left + 0.15 * width, top + height / 2.);
    let before = d.screen.state.studio.project().clone();
    d.screen.pointer_down(x, y);
    d.screen.state.show_devices(2);
    d.screen.frame(0.);
    let [left, top, width, height] = d.get("Add Echo to Mix").bounds;
    assert!((left..left + width).contains(&x) && (top..top + height).contains(&y));
    d.screen.pointer_up(x, y);
    d.screen.frame(0.);
    assert_eq!(d.get("Devices of Mix").value, "Soft clipper");
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn an_edit_cancels_a_press_on_the_new_track_target() {
    let mut d = gap();
    let target = "Drop device on a new track";
    let (x, y) = centre(&d, target);
    d.screen.pointer_down(x, y);
    change(&mut d);
    let before = d.screen.state.studio.project().clone();
    d.screen.pointer_up(x, y);
    d.screen.frame(0.);
    assert_eq!(d.screen.state.studio.project().tracks.len(), 2);
    assert_eq!(d.screen.state.studio.project(), &before);
    d.click(target);
    assert_eq!(d.get("Devices of Echo").value, "Echo");
}

#[test]
fn undo_keeps_return_on_the_same_footer_action() {
    for (from, to) in [
        (INSERT, "Add to Bass"),
        ("New track with Echo", "New track with Echo"),
    ] {
        let mut d = ready_to_undo();
        let bass = d.get("Devices of Bass").value;
        focus(&mut d, from);
        d.key(Key::Command('z'), Mods::CMD);
        assert!(d.get(to).focused, "{to}");
        d.key(Key::Enter, Mods::NONE);
        if from == INSERT {
            assert_eq!(d.get("Devices of Bass").value, format!("{bass}, Echo"));
        } else {
            assert_eq!(d.get("Devices of Echo").value, "Echo");
            assert_eq!(d.get("Devices of Bass").value, bass);
        }
    }
}

#[test]
fn a_change_of_chain_refreshes_the_view_without_a_click() {
    let mut d = gap();
    d.screen.state.show_devices(2);
    d.screen.frame(0.);
    assert!(d.find(INSERT).is_none());
    d.get("Add to Mix");
    assert!(!d.screen.state.look(), "one change needs only one redraw");
}

#[test]
fn an_edit_cancels_a_press_on_an_insertion_point() {
    let mut d = gap();
    let (x, y) = centre(&d, "Insert after Bass 1");
    d.screen.pointer_down(x, y);
    change(&mut d);
    d.screen.pointer_up(x, y);
    d.screen.frame(0.);
    assert_eq!(d.get(SEARCH).value, "echo");
    d.get("Add to Bass");
}

#[test]
fn new_track_keeps_focus_when_it_becomes_the_only_action() {
    let mut d = gap();
    focus(&mut d, "New track with Echo");
    d.screen.state.act(Command::Edit(Edit::RemoveTrack(1)));
    d.screen.frame(0.);
    assert!(d.get("New track with Echo").focused);
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.get("Devices of Echo").value, "Echo");
}

fn ready_to_undo() -> Desk {
    let mut d = gap();
    change(&mut d);
    d.click("Insert after Bass 1");
    d.letters("echo");
    d
}

fn focus(d: &mut Desk, name: &str) {
    use rune::a11y::Action;
    let target = d.get(name);
    assert!(
        d.screen
            .accessibility_action_by_role(&target.role, name, Action::Focus, None)
            .expect("a focusable control")
    );
    d.screen.frame(0.);
    assert!(d.get(name).focused, "before undo: {name}");
}

#[test]
fn return_directly_after_a_shortcut_still_loads_the_choice() {
    use rune::KeyEvent;
    for (from, key, mods) in [
        (INSERT, Key::Command('z'), Mods::CMD),
        (ECHO, Key::Command('z'), Mods::CMD),
        ("Add Echo to Bass", Key::Command('z'), Mods::CMD),
        ("Add Echo to Bass", Key::Text("l".into()), Mods::NONE),
    ] {
        let mut d = ready_to_undo();
        let bass = d.get("Devices of Bass").value;
        focus(&mut d, from);
        let before = d.screen.state.studio.project().region.on;
        d.screen.key(KeyEvent { key, mods });
        d.screen.key(KeyEvent {
            key: Key::Enter,
            mods: Mods::NONE,
        });
        d.screen.frame(0.);
        assert_ne!(d.screen.state.studio.project().region.on, before, "{from}");
        assert_eq!(
            d.get("Devices of Bass").value,
            format!("{bass}, Echo"),
            "{from}"
        );
    }
}

#[test]
fn undo_keeps_focus_on_the_selected_chain_or_track_target() {
    for button in [
        "Add Echo to Bass",
        "Drop device on a new track",
        "Insert after Bass 1",
    ] {
        let mut d = ready_to_undo();
        focus(&mut d, button);
        d.key(Key::Command('z'), Mods::CMD);
        assert!(d.get(button).focused, "after Undo: {button}");
    }
}

#[test]
fn replace_never_follows_focus_to_another_instrument() {
    let mut d = instruments(jam());
    d.click("Devices of Bass");
    d.click(OPEN);
    d.letters("kick");
    focus(&mut d, "Replace Bass 1");
    d.screen.state.show_devices(0);
    d.screen.frame(0.);
    assert!(!d.get("Replace Kick 1").focused);
    assert!(d.get("Kick, Built-in, Instrument").focused);
}

/// Tab moves through the results without a press or an arrow.
#[test]
fn a_result_reached_with_tab_is_the_choice_through_undo_and_return() {
    use rune::KeyEvent;
    const DRIVE: &str = "Drive, Built-in, Audio effect";
    const GATE: &str = "Gate, Built-in, Audio effect";
    let send = |d: &mut Desk, key, mods| d.screen.key(KeyEvent { key, mods });
    // How many of Tab, Undo and Return arrive in one frame.
    for together in 1..=3 {
        let mut d = instruments(jam());
        d.click("Devices of Bass");
        change(&mut d);
        d.click(OPEN);
        d.click("Insert after Bass 1");
        let bass = d.get("Devices of Bass").value;
        let looped = d.screen.state.studio.project().region.on;
        d.click(DRIVE);
        d.get("New track with Drive");
        send(&mut d, Key::Tab, Mods::NONE);
        if together < 3 {
            d.screen.frame(0.);
            let gate = d.get(GATE);
            assert!(gate.focused && gate.selected, "{gate:?}");
            assert!(!d.get(DRIVE).selected);
            d.get("New track with Gate");
            assert!(d.find("New track with Drive").is_none());
        }
        send(&mut d, Key::Command('z'), Mods::CMD);
        if together < 2 {
            d.screen.frame(0.);
            assert!(d.get(GATE).focused);
            d.get("Add to Bass");
        }
        send(&mut d, Key::Enter, Mods::NONE);
        d.screen.frame(0.);
        assert_ne!(d.screen.state.studio.project().region.on, looped);
        let after = d.get("Devices of Bass").value;
        assert_eq!(after, format!("{bass}, Gate"), "{together} together");
    }
}

#[test]
fn accessibility_focus_and_shift_tab_choose_without_loading() {
    const DRIVE: &str = "Drive, Built-in, Audio effect";
    const GATE: &str = "Gate, Built-in, Audio effect";
    let mut d = instruments(jam());
    d.click("Devices of Bass");
    change(&mut d);
    d.click(OPEN);
    d.click("Insert after Bass 1");
    let before = d.get("Devices of Bass").value;
    let step = d.screen.state.studio.undo_step();
    d.click(DRIVE);
    assert!(
        d.screen
            .accessibility_action_by_role("option", GATE, rune::a11y::Action::Focus, None)
            .unwrap()
    );
    d.screen.frame(0.);
    assert!(d.get(GATE).focused && d.get(GATE).selected);
    d.get("New track with Gate");
    d.key(Key::Tab, Mods::SHIFT);
    assert!(d.get(DRIVE).focused && d.get(DRIVE).selected);
    d.get("New track with Drive");
    assert!(d.find("New track with Gate").is_none());
    assert_eq!(d.get("Devices of Bass").value, before);
    assert_eq!(d.screen.state.studio.undo_step(), step);
    d.key(Key::Command('z'), Mods::CMD);
    assert!(d.get(DRIVE).focused);
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.get("Devices of Bass").value, format!("{before}, Drive"));
}
