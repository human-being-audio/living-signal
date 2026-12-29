//! A session choice. The same clip commands still work without it.
use crate::{Desk, clips::BEAT};
use project::{Project, Step};
use rune::{Key, Mods};
use timing::Quarters;

const CMD: Mods = Mods {
    cmd: true,
    ..Mods::NONE
};
const FOLLOW: &str = "Automation follows clips";
const ACTIONS: &str = "Clip actions";
const BASS: &str = "Bass, Long at 1, 4 bars";

fn q(beat: u32) -> Quarters {
    Quarters::whole(beat)
}
fn on(at: u32) -> Step {
    Step::new(q(at), 1.0)
}
fn off(at: u32) -> Step {
    Step::new(q(at), 0.0)
}
fn song() -> Project {
    let mut song = desktop::jam();
    for t in song.tracks.iter_mut() {
        t.placements[0].at = q(0);
        t.placements[0].length = q(16);
    }
    song.controls[0].steps = vec![on(4), off(8)];
    song
}

fn desk() -> Desk {
    let mut desk = Desk::with(song(), (1200.0, 800.0));
    desk.click("Show Arrangement");
    desk.key(Key::Command('a'), CMD);
    desk
}

fn follow(desk: &mut Desk) {
    desk.click(ACTIONS);
    desk.click(FOLLOW);
}
fn steps(desk: &Desk) -> &[Step] {
    &desk.screen.state.studio.project().controls[0].steps
}

#[test]
fn a_keyboard_switch_has_a_name_a_state_and_no_undo_step() {
    let mut desk = Desk::with(song(), (840.0, 280.0));
    desk.click("Show Arrangement");
    desk.click("Arrangement grid");
    desk.click("1/32 triplet");
    desk.key(Key::Command('a'), CMD);
    desk.click(ACTIONS);
    let choice = desk.get(FOLLOW);
    assert_eq!(choice.role, "menu-item-check-box");
    assert!(!choice.checked);
    assert_eq!(choice.value, "Off");
    desk.key(Key::Home, Mods::NONE);
    assert!(desk.get("Loop selection").focused);
    desk.key(Key::Down, Mods::NONE);
    desk.screen.frame(1.0);
    let choice = desk.get(FOLLOW);
    let [_, y, _, h] = choice.bounds;
    assert!(choice.focused && y >= 0.0 && y + h <= 280.0);
    desk.key(Key::Enter, Mods::NONE);
    let button = desk.get(ACTIONS);
    assert!(button.focused);
    assert!(button.value.contains(FOLLOW));
    assert!(
        desk.get("Bass, Oversampling points")
            .description
            .contains("1 selected clip")
    );
    let [x, _, w, _] = button.bounds;
    assert!(x + w <= desk.get("Start").bounds[0]);
    assert!(desk.screen.state.studio.undo_step().is_none());
    desk.click(ACTIONS);
    assert!(desk.get(FOLLOW).checked);
    assert_eq!(desk.get(FOLLOW).value, "On");
    desk.click(FOLLOW);
    desk.click(ACTIONS);
    assert!(!desk.get(FOLLOW).checked);
}

#[test]
fn with_follow_off_duplicate_leaves_the_lane_where_it_was() {
    let mut desk = desk();
    desk.key(Key::Command('d'), CMD);
    assert_eq!(desk.clips().len(), 4);
    assert_eq!(desk.get("Bass, Oversampling points").description, "");
    assert_eq!(steps(&desk), [on(4), off(8)]);
}

#[test]
fn duplicate_and_undo_keep_the_selection_and_the_lane_together() {
    let mut desk = desk();
    follow(&mut desk);
    desk.key(Key::Command('d'), CMD);
    assert_eq!(steps(&desk), [on(4), off(8), on(20), off(24)]);
    assert!(desk.get("Bass, Long at 5, 4 bars").selected);
    desk.key(Key::Command('z'), CMD);
    assert_eq!(steps(&desk), [on(4), off(8)]);
    assert!(desk.get(BASS).selected);
    assert!(desk.screen.state.studio.undo_step().is_none());
    desk.key(Key::Command('z'), Mods { shift: true, ..CMD });
    assert_eq!(steps(&desk), [on(4), off(8), on(20), off(24)]);
    assert!(desk.get("Bass, Long at 5, 4 bars").selected);
}

#[test]
fn cut_then_paste_uses_the_original_points_and_can_drop_the_lanes() {
    let mut desk = desk();
    follow(&mut desk);
    desk.key(Key::Command('x'), CMD);
    assert_eq!(steps(&desk), &[]);
    assert_eq!(desk.clips(), Vec::<String>::new());
    desk.press("Start", BEAT * 32.0, 1);
    desk.key(Key::Command('v'), CMD);
    assert_eq!(steps(&desk), [on(36), off(40)]);
    assert!(desk.get("Bass, Long at 9, 4 bars").selected);
    follow(&mut desk);
    desk.press("Start", BEAT * 8.0, 1);
    desk.key(Key::Command('v'), CMD);
    assert_eq!(steps(&desk), [on(36), off(40)]);
    assert_eq!(desk.clips().len(), 4);
}

#[test]
fn a_drag_moves_the_lane_but_a_resize_does_not() {
    let mut desk = desk();
    follow(&mut desk);
    desk.pull(desk.spot(BASS, 20.0), (8.3 * BEAT, 0.0));
    assert_eq!(steps(&desk), [on(12), off(16)]);
    desk.key(
        Key::Left,
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    assert_eq!(
        desk.screen.state.studio.project().tracks[1].placements[0].length,
        q(15)
    );
    assert_eq!(steps(&desk), [on(12), off(16)]);
    desk.key(Key::Left, Mods::NONE);
    assert_eq!(steps(&desk), [on(11), off(15)]);
    desk.key(Key::Delete, Mods::NONE);
    assert_eq!(steps(&desk), &[]);
}

#[test]
fn moving_an_automated_clip_to_another_track_requires_an_explicit_choice() {
    let mut desk = desk();
    follow(&mut desk);
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Escape, Mods::NONE);
    desk.press(BASS, 12.0, 1);
    desk.key(Key::Up, Mods::NONE);
    assert_eq!(desk.screen.state.studio.project(), &before);
    assert!(
        desk.screen
            .state
            .studio
            .problem()
            .is_some_and(|text| text.contains(FOLLOW))
    );
    assert!(desk.screen.state.studio.undo_step().is_none());
    assert!(desk.get(BASS).selected);
    follow(&mut desk);
    desk.key(Key::Up, Mods::NONE);
    assert!(desk.get("Drums, Long at 1, 4 bars").selected);
    assert_eq!(steps(&desk), [on(4), off(8)]);
}
