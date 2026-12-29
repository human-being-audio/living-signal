//! Focusing the docked device browser must leave the editor underneath it alone.
use super::{Desk, Key, Mods, OPEN, Project, SEARCH, VST, instruments, jam};
use rune::a11y::Action;

fn with_note() -> Desk {
    let mut d = instruments(Project::default());
    d.click("Choose an instrument");
    d.click("VST3");
    d.click("New track with Daybreak");
    d.click("New clip on Daybreak");
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().clips[0].notes.len(), 1);
    d.key(Key::Command('f'), Mods::CMD);
    assert!(d.get(SEARCH).focused);
    d
}

#[test]
fn a_shortcut_in_search_does_not_duplicate_or_quantize_the_selected_note() {
    let mut d = with_note();
    let step = d.screen.state.studio.undo_step();
    d.key(Key::Command('d'), Mods::CMD);
    assert_eq!(d.screen.state.studio.project().clips[0].notes.len(), 1);
    for cmd in ['r', 'b', 'u', 'a'] {
        d.key(Key::Command(cmd), Mods::CMD);
        assert!(d.get(SEARCH).focused, "{cmd}");
        assert_eq!(d.screen.state.studio.undo_step(), step, "{cmd}");
    }
    d.letters("north da");
    d.key(Key::Backspace, Mods::NONE);
    assert_eq!(d.get(SEARCH).value, "north d");
    assert!(!d.screen.state.studio.is_playing());
    assert_eq!(d.screen.state.studio.undo_step(), step);
}

#[test]
fn arrows_and_delete_at_a_result_never_reach_the_notes() {
    let mut d = with_note();
    d.key(Key::Down, Mods::NONE);
    assert!(d.get(VST).focused);
    let original = d.screen.state.studio.project().clips[0].notes.clone();
    d.key(Key::Backspace, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().clips[0].notes, original);
    for key in [Key::Left, Key::Right, Key::Delete] {
        d.key(key, Mods::NONE);
        assert_eq!(d.screen.state.studio.project().clips[0].notes, original);
    }
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get(SEARCH).focused);
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get(OPEN).focused);
    d.get("Notes of Clip 1");
}

#[test]
fn escape_from_a_maker_or_filter_closes_only_the_browser() {
    for who in ["North devices", "VST3", "New track with Daybreak"] {
        let mut d = instruments(jam());
        d.click("Devices of Bass");
        d.click(OPEN);
        if who == "North devices" {
            d.click(who);
        } else {
            // A pointer press on a filter deliberately returns to search.
            d.click("VST3");
            assert!(d.get(SEARCH).focused);
            assert!(
                d.screen
                    .accessibility_action_by_role("button", who, Action::Focus, None)
                    .unwrap()
            );
            d.screen.frame(0.);
        }
        assert!(d.get(who).focused, "{who}");
        d.key(Key::Escape, Mods::NONE);
        assert!(d.get("Devices of Bass").checked, "{who}");
        assert!(d.find(SEARCH).is_none(), "{who}");
        assert!(d.get(OPEN).focused);
    }
}

#[test]
fn a_selected_placement_stays_put_while_searching() {
    let mut d = Desk::arrangement();
    d.click("Drums, Two step at 1, 4 bars");
    let before = d.screen.state.studio.project().tracks[0].placements.clone();
    d.click(OPEN);
    d.key(Key::Command('d'), Mods::CMD);
    assert_eq!(d.screen.state.studio.project().tracks[0].placements, before);
    d.key(Key::Down, Mods::NONE);
    d.key(Key::Delete, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().tracks[0].placements, before);
}

#[test]
fn shortcuts_return_to_the_roll_with_the_browser_still_open() {
    let mut d = with_note();
    d.key(
        Key::Command('e'),
        Mods {
            alt: true,
            ..Mods::CMD
        },
    );
    assert!(d.get(SEARCH).focused);
    d.click("VST3");
    d.key(Key::Command('d'), Mods::CMD);
    assert_eq!(d.screen.state.studio.project().clips[0].notes.len(), 1);
    d.click("C3 at 1, 1/4 beat");
    d.key(Key::Command('d'), Mods::CMD);
    assert_eq!(d.screen.state.studio.project().clips[0].notes.len(), 2);
    d.get(SEARCH);
}

#[test]
fn a_space_belongs_to_transport_except_in_the_search_box() {
    let mut d = instruments(jam());
    d.click(OPEN);
    d.letters("north ");
    assert!(!d.screen.state.studio.is_playing());
    d.key(Key::Down, Mods::NONE);
    d.letter(" ");
    d.wait(480);
    assert!(d.screen.state.studio.is_playing());
    d.letter(" ");
    d.wait(480);
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn tab_moves_between_browser_controls_and_leaves_the_edit_grid_alone() {
    let mut d = with_note();
    d.key(Key::Tab, Mods::NONE);
    assert!(d.get("All").focused);
    let snap = d.get("Clip grid").value;
    d.key(Key::Command('4'), Mods::CMD);
    assert_eq!(d.get("Clip grid").value, snap);
    d.key(Key::Tab, Mods::SHIFT);
    assert!(d.get(SEARCH).focused);
}
