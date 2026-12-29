//! Pointer drags use the same gaps as keyboard moves, even when the line is off screen.
use super::{Desk, Key, Mods, chain_scroll_x, chain_viewport, device_position, long_chain_project};

const CUE: &str = "Drop position";

fn chain(io: bool) -> Desk {
    let (song, _) = long_chain_project();
    let mut d = Desk::with(song, (1250., 760.));
    if io {
        d.click("Show Arrangement");
        d.click("Inputs and sends of Bass");
    } else {
        d.click("Devices of Bass");
    }
    d.click("Device browser");
    d
}

fn start(d: &mut Desk) {
    let [x, y, _, _] = d.get("Drive 2").bounds;
    d.screen.pointer_down(x + 24., y + 16.);
    d.screen.pointer_move(x + 40., y + 16.);
    d.screen.frame(0.);
}

fn point(d: &mut Desk, at: (f32, f32)) {
    d.screen.pointer_move(at.0, at.1);
    d.screen.frame(0.);
}

fn release(d: &mut Desk, at: (f32, f32)) {
    d.screen.pointer_up(at.0, at.1);
    d.screen.frame(0.);
    assert!(d.find(CUE).is_none());
}

fn cue(d: &Desk, expected: &str) {
    let status = d.get(CUE);
    assert_eq!(status.value, expected);
    let [x, y, wide, high] = status.bounds;
    let [left, _, width, _] = chain_viewport(d);
    assert!(x >= left && wide >= 160. && x + wide <= left + width);
    assert!(high > 0. && y + high <= chain_viewport(d)[1]);
}

fn right(d: &Desk, io: bool) -> (f32, f32) {
    let [left, top, width, height] = d.get(if io { "Echo 4" } else { "Drive 5" }).bounds;
    let [x, _, wide, _] = chain_viewport(d);
    let px = x + wide - 2.;
    assert!(left + width / 2. < px && left + width > x + wide);
    (px, top + height / 2.)
}

#[test]
fn the_last_visible_half_names_the_position_that_actually_receives_the_move() {
    for io in [false, true] {
        let mut d = chain(io);
        let before = d.screen.state.studio.project().clone();
        let moving = before.tracks[1].devices[1].id;
        let at = right(&d, io);
        start(&mut d);
        point(&mut d, at);
        let position = if io { 4 } else { 5 };
        cue(
            &d,
            &format!("Move Drive 2 on Bass, position {position} of 13"),
        );
        assert_eq!(d.screen.state.studio.project(), &before);
        release(&mut d, at);
        assert_eq!(device_position(&d, 1, moving), position - 1);
        d.click("Undo");
        assert_eq!(d.screen.state.studio.project(), &before);
    }
}

#[test]
fn scroll_retargets_the_marker_and_escape_leaves_the_chain_alone_at_either_edge() {
    for left in [false, true] {
        let mut d = chain(true);
        let before = d.screen.state.studio.project().clone();
        let mut at = right(&d, true);
        start(&mut d);
        point(&mut d, at);
        if left {
            let x = chain_viewport(&d)[0];
            // Let the edge scroll until the start of Echo is just out of sight.
            for _ in 0..90 {
                if d.get("Echo 4").bounds[0] < x {
                    break;
                }
                d.screen.frame(1. / 60.);
            }
            let [edge, _, width, _] = d.get("Echo 4").bounds;
            assert!(edge < x && edge + width / 2. > x + 2.);
            assert!(chain_scroll_x(&d) > 0.);
            assert_ne!(d.get(CUE).value, "Move Drive 2 on Bass, position 4 of 13");
            at.0 = x + 2.;
            point(&mut d, at);
            cue(&d, "Move Drive 2 on Bass, position 3 of 13");
        } else {
            cue(&d, "Move Drive 2 on Bass, position 4 of 13");
        }
        d.key(Key::Escape, Mods::NONE);
        assert!(d.find(CUE).is_none());
        release(&mut d, at);
        assert_eq!(d.screen.state.studio.project(), &before);
    }
}

#[test]
fn only_a_new_position_is_announced_or_committed_and_a_refused_edge_stays_silent_on_release() {
    let mut d = chain(false);
    let before = d.screen.state.studio.project().clone();
    let [x, y, wide, high] = d.get("Gate 3").bounds;
    let at = (x + wide * 0.75, y + high / 2.);
    start(&mut d);
    d.screen.take_announcements();
    point(&mut d, at);
    let expected = "Move Drive 2 on Bass, position 3 of 13";
    let first = d.screen.take_announcements();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].0, expected);
    cue(&d, expected);
    // Rune counts the debug self-check of live_only as a view commit.
    d.screen.check_live_only(false);
    let commits = d.screen.stats.commits;
    for _ in 0..12 {
        point(&mut d, at);
    }
    assert_eq!(d.screen.stats.commits, commits);
    assert_eq!(d.screen.take_announcements(), []);
    d.screen.check_live_only(true);
    let [x, y, _, high] = d.get("Echo 4").bounds;
    point(&mut d, (x + 18., y + high / 2.));
    cue(&d, expected);
    assert_eq!(d.screen.take_announcements(), []);
    let [x, y, _, high] = d.get("Bass 1").bounds;
    let forbidden = (x + 15., y + high / 2.);
    point(&mut d, forbidden);
    let refused = "Cannot move Drive 2 on Bass before Bass 1";
    cue(&d, refused);
    assert_eq!(d.screen.take_announcements()[0].0, refused);
    point(&mut d, forbidden);
    assert_eq!(d.screen.take_announcements(), []);
    release(&mut d, forbidden);
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn changing_the_song_after_hovering_clears_the_cue_and_cancels_the_drop() {
    let mut d = chain(true);
    let at = right(&d, true);
    start(&mut d);
    point(&mut d, at);
    cue(&d, "Move Drive 2 on Bass, position 4 of 13");
    let region = d.screen.state.studio.project().region;
    d.screen
        .state
        .act(studio::Command::Edit(project::Edit::Loop(
            project::Region {
                on: !region.on,
                ..region
            },
        )));
    d.screen.frame(0.);
    let edited = d.screen.state.studio.project().clone();
    let step = d.screen.state.studio.undo_step();
    assert!(d.find(CUE).is_none());
    release(&mut d, at);
    assert_eq!(d.screen.state.studio.project(), &edited);
    assert_eq!(d.screen.state.studio.undo_step(), step);
}
#[test]
fn lifting_a_device_over_its_own_position_has_no_refusal_or_edit() {
    let mut d = chain(false);
    let step = d.screen.state.studio.undo_step();
    let [x, y, width, height] = d.get("Drive 2").bounds;
    start(&mut d);
    point(&mut d, (x + 25., y + height / 2.));
    cue(&d, "Drive 2 on Bass, current position 2 of 13");
    d.screen.take_announcements();
    let next = (x + width - 20., y + height / 2.);
    point(&mut d, next);
    cue(&d, "Drive 2 on Bass, current position 2 of 13");
    assert_eq!(d.screen.take_announcements(), []);
    release(&mut d, next);
    assert_eq!(d.screen.state.studio.undo_step(), step);
}

#[test]
fn the_button_after_the_last_card_is_the_same_gap_when_scrolling_or_dropping() {
    for io in [false, true] {
        let mut d = chain(io);
        let before = d.screen.state.studio.project().clone();
        let moving = before.tracks[1].devices[1].id;
        let at = right(&d, io);
        start(&mut d);
        point(&mut d, at);
        let mut words = d.screen.take_announcements();
        for _ in 0..240 {
            let old = chain_scroll_x(&d);
            d.screen.frame(1. / 60.);
            words.extend(d.screen.take_announcements());
            if old > 0. && chain_scroll_x(&d) <= old {
                break;
            }
        }
        let last = "Move Drive 2 on Bass, position 13 of 13";
        assert_eq!(words.last().unwrap().0, last, "{words:?}");
        assert_eq!(words.iter().filter(|(s, _)| s == last).count(), 1);
        assert!(words.iter().all(|(s, _)| !s.starts_with("Cannot move")));
        let [x, y, width, height] = d.get("Browse effects for Bass").bounds;
        let end = (x + width / 2., y + height / 2.);
        point(&mut d, end);
        cue(&d, last);
        assert_eq!(d.screen.state.studio.project(), &before);
        release(&mut d, end);
        assert_eq!(device_position(&d, 1, moving), 12);
        d.click("Undo");
        assert_eq!(d.screen.state.studio.project(), &before);
    }
}

// A short chain shares the panel with the spectrum. The header
// spans both, even when all the cards fit on the left.
fn over_short_chain(d: &Desk, expected: &str) {
    let status = d.get(CUE);
    assert_eq!(status.value, expected);
    let [left, _, width, _] = d
        .screen
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("devices"))
        .expect("device panel")
        .rect;
    let [x, y, wide, height] = status.bounds;
    assert!(x >= left && wide >= 160. && x + wide <= left + width);
    assert!(height > 0. && y + height <= chain_viewport(d)[1]);
}

#[test]
fn the_last_device_stays_put_over_the_add_button() {
    let (mut song, _) = long_chain_project();
    song.tracks[1].devices.truncate(2);
    let mut d = Desk::with(song, (1250., 760.));
    d.click("Devices of Bass");
    d.click("Device browser");
    d.click("Audio effects");
    d.click("Echo, Built-in, Audio effect");
    let step = d.screen.state.studio.undo_step();
    let [x, y, width, height] = d.get("Add Echo to Bass").bounds;
    let at = (x + width / 2., y + height / 2.);
    start(&mut d);
    point(&mut d, at);
    over_short_chain(&d, "Drive 2 on Bass, current position 2 of 2");
    release(&mut d, at);
    assert_eq!(d.screen.state.studio.undo_step(), step);
}

#[test]
fn entering_a_layer_on_the_same_track_removes_the_outer_cue() {
    let (song, low, _) = super::nested_long_chain_project();
    let mut d = Desk::with(song, (1250., 760.));
    d.click("Devices of Pair");
    let step = d.screen.state.studio.undo_step();
    let [x, y, _, _] = d.get("Drive 15").bounds;
    let [rack, top, _, height] = d.get("Instrument rack 1").bounds;
    let at = (rack + 18., top + height / 2.);
    d.screen.pointer_down(x + 24., y + 16.);
    point(&mut d, (x + 40., y + 16.));
    point(&mut d, at);
    over_short_chain(&d, "Cannot move Drive 15 on Pair before Instrument rack 1");
    d.screen.update(|w, _| w.show_rack(0, low.id, true));
    d.screen.frame(0.);
    assert!(d.find("Drive 3").is_some());
    assert!(d.find(CUE).is_none());
    release(&mut d, at);
    assert_eq!(d.screen.state.studio.undo_step(), step);
}
