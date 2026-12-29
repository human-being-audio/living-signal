//! Editing pieces of a phrase without replacing their source clips.

use rune::{Key, Mods, a11y::Action};
use timing::Quarters;

use crate::{Desk, clips::BEAT};

const DRUMS: &str = "Drums, Two step at 1, 4 bars";
const BASS: &str = "Bass, Long at 5, 4 bars";
const CMD: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};
const ALT: Mods = Mods {
    alt: true,
    ..Mods::NONE
};

fn cut(desk: &mut Desk) {
    desk.key(Key::Command('e'), CMD);
}

fn first(desk: &Desk) -> project::Placement {
    desk.screen.state.studio.project().tracks[0].placements[0]
}

#[test]
fn the_mark_can_split_on_an_exact_triplet_without_moving_the_source() {
    let mut desk = Desk::arrangement();
    let before = desk.screen.state.studio.project().clone();
    desk.click("Arrangement grid");
    desk.click("1/8 triplet");
    desk.click(DRUMS);
    desk.press("Start", BEAT * 3.33, 1);
    let at = Quarters::new(10, 3).unwrap();
    assert_eq!(desk.screen.state.studio.start(), at);
    cut(&mut desk);
    let song = desk.screen.state.studio.project();
    assert_eq!(song.clips, before.clips);
    assert_eq!(song.tracks[1], before.tracks[1]);
    let pieces = &song.tracks[0].placements;
    assert_eq!(pieces.len(), 2);
    assert_eq!(pieces[0].length, at);
    assert_eq!(pieces[1].at, at);
    assert_eq!(pieces[1].offset, at);
    assert_eq!(pieces[1].length, Quarters::new(38, 3).unwrap());
    assert_eq!(pieces[0].id, before.tracks[0].placements[0].id);
    assert_ne!(pieces[1].id, pieces[0].id);
    let second = pieces[1].id;
    let step = desk.screen.state.studio.undo_step();
    cut(&mut desk);
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert!(desk.get(DRUMS).selected);
    desk.key(Key::Command('z'), Mods { shift: true, ..CMD });
    assert_eq!(
        desk.screen.state.studio.project().tracks[0].placements[1].id,
        second
    );
    assert_eq!(
        desk.clips()
            .iter()
            .filter(|label| desk.get(label).selected)
            .count(),
        2
    );
}

#[test]
fn pulling_the_left_edge_reveals_or_hides_the_same_phrase() {
    let mut desk = Desk::arrangement();
    let before = first(&desk);
    let start = desk.spot(DRUMS, 2.0);
    desk.pull(start, (2.0 * BEAT, 0.0));
    let after = first(&desk);
    assert_eq!(after.at, Quarters::whole(2));
    assert_eq!(after.offset, Quarters::whole(2));
    assert_eq!(after.length, Quarters::whole(14));
    assert_eq!(after.id, before.id);
    desk.key(Key::Left, Mods { shift: true, ..ALT });
    assert_eq!(first(&desk).at, Quarters::whole(1));
    assert_eq!(first(&desk).offset, Quarters::whole(1));
    assert_eq!(first(&desk).length, Quarters::whole(15));
    desk.key(Key::Command('z'), CMD);
    assert_eq!(first(&desk), after);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(first(&desk), before);
}

#[test]
fn slip_moves_the_contents_by_pointer_or_key_and_cancel_keeps_the_source() {
    let mut desk = Desk::arrangement();
    desk.click(DRUMS);
    let before = first(&desk);
    let expected = project::Placement {
        offset: Quarters::whole(1),
        ..before
    };
    desk.key(Key::Left, ALT);
    assert_eq!(first(&desk), expected);
    desk.key(Key::Right, ALT);
    assert_eq!(first(&desk), before);
    desk.hold(CMD);
    let start = desk.spot(DRUMS, 20.0);
    desk.pull(start, (-BEAT, 0.0));
    desk.hold(Mods::NONE);
    assert_eq!(first(&desk), expected);
    let step = desk.screen.state.studio.undo_step();
    let (x, y) = desk.spot(DRUMS, 2.0);
    desk.screen.pointer_down(x, y);
    desk.screen.pointer_move(x + 2.0 * BEAT, y);
    desk.screen.frame(0.0);
    assert_eq!(first(&desk), expected);
    desk.screen.cancel_pointer();
    desk.screen.frame(0.0);
    assert_eq!(desk.screen.state.studio.undo_step(), step);
    assert_eq!(first(&desk), expected);
}

#[test]
fn the_empty_track_at_the_mark_has_a_keyboard_and_screen_reader_action() {
    for reader in [false, true] {
        let mut desk = Desk::arrangement();
        let action = "New clip on Bass at 1";
        let before = desk.screen.state.studio.project().clone();
        assert!(desk.find("New clip on Drums at 1").is_none());
        assert_eq!(desk.get(action).role, "button");
        let how = if reader { Action::Click } else { Action::Focus };
        assert!(
            desk.screen
                .accessibility_action_by_role("button", action, how, None)
                .unwrap()
        );
        desk.screen.frame(0.0);
        if !reader {
            desk.key(Key::Enter, Mods::NONE);
        }
        assert_eq!(
            desk.screen.state.studio.project().tracks[1]
                .placements
                .len(),
            2
        );
        assert!(desk.find("Notes of Clip 1").is_some());
        assert!(desk.find(BASS).is_some());
        desk.key(Key::Command('z'), CMD);
        assert_eq!(desk.screen.state.studio.project(), &before);
    }
}

#[test]
fn clip_actions_are_available_by_name_and_loop_the_whole_selection() {
    let mut desk = Desk::arrangement();
    assert!(desk.get("Clip actions").disabled);
    desk.key(Key::Command('a'), CMD);
    desk.press("Start", BEAT * 8.0, 1);
    desk.click("Clip actions");
    let split = desk.get("Split at start");
    assert_eq!(split.role, "menu-item");
    assert!(!split.disabled);
    assert!(split.focused);
    desk.key(Key::Enter, Mods::NONE);
    assert_eq!(desk.clips().len(), 3);
    desk.click("Clip actions");
    assert!(desk.get("Split at start").disabled);
    desk.click("Loop selection");
    assert_eq!(desk.get("Loop region").value, "1, 8 bars");
    assert!(desk.get("Loop").checked);
    desk.key(Key::Command('z'), CMD);
    assert!(!desk.get("Loop").checked);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(desk.clips(), [DRUMS, BASS]);
    assert!(desk.get(DRUMS).selected && desk.get(BASS).selected);
}

#[test]
fn the_ruler_moves_by_the_chosen_step_and_can_ignore_it_for_a_pointer() {
    let mut desk = Desk::arrangement();
    desk.click("Arrangement grid");
    desk.click("1/8 triplet");
    desk.press("Start", 2.0 * BEAT, 1);
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(
        desk.screen.state.studio.start(),
        Quarters::new(7, 3).unwrap()
    );
    desk.key(Key::Left, Mods::NONE);
    assert_eq!(desk.screen.state.studio.start(), Quarters::whole(2));
    desk.hold(ALT);
    desk.press("Start", 3.125 * BEAT, 1);
    desk.hold(Mods::NONE);
    assert_eq!(
        desk.screen.state.studio.start(),
        Quarters::new(25, 8).unwrap()
    );
}

#[test]
fn the_last_action_is_reachable_in_a_short_window_even_on_the_finest_grid() {
    let mut desk = Desk::with(desktop::jam(), (840.0, 280.0));
    desk.click("Show Arrangement");
    desk.click("Arrangement grid");
    desk.click("1/32 triplet");
    desk.key(Key::Command('a'), CMD);
    let [left, _, width, _] = desk.get("Clip actions").bounds;
    assert!(left + width <= desk.get("Start").bounds[0]);
    desk.click("Clip actions");
    desk.key(Key::End, Mods::NONE);
    desk.screen.frame(1.0);
    let last = desk.get("Delete clips");
    let [_, y, _, h] = last.bounds;
    assert!(last.focused && y >= 0.0 && y + h <= 280.0, "{last:?}");
    desk.key(Key::Escape, Mods::NONE);
    assert!(desk.get("Clip actions").focused);
    assert!(desk.screen.state.studio.undo_step().is_none());
}

#[test]
fn a_bar_that_would_cover_part_of_a_clip_is_never_offered_as_empty() {
    let mut desk = Desk::arrangement();
    desk.click("Arrangement grid");
    desk.click("1/4");
    desk.press("Start", 12.0 * BEAT, 1);
    assert!(desk.find("New clip on Bass at 4").is_some());
    desk.key(Key::Right, Mods::NONE);
    assert_eq!(desk.screen.state.studio.start(), Quarters::whole(13));
    assert!(desk.find("New clip on Bass at 4.2").is_none());
    assert!(desk.get(BASS).bounds[2] > 120.0);
}

#[test]
fn a_track_stored_out_of_time_order_keeps_its_occupied_bar() {
    let mut song = desktop::jam();
    song.tracks[0].placements = [0, 16, 8]
        .map(|at| project::Placement {
            at: Quarters::whole(at),
            length: Quarters::whole(4),
            id: project::Id::new(),
            ..project::Placement::default()
        })
        .to_vec();
    let mut desk = Desk::with(song, (1000.0, 600.0));
    desk.click("Show Arrangement");
    desk.press("Start", BEAT * 8.0, 1);
    assert!(desk.find("New clip on Drums at 3").is_none());
    desk.press("Start", BEAT * 4.0, 1);
    assert_eq!(desk.get("New clip on Drums at 2").role, "button");
}
