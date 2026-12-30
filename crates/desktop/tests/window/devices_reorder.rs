//! Reordering a long chain keeps the moved device visible, identifiable, and focused.

use project::{Device, Format, Id, Layer, Project, Settings, Track, racks::INSTRUMENT};
use rune::{Key, Mods, a11y::Action};
use serde_json::json;

use super::{Desk, jam};

fn drive(amount: f64) -> Device {
    let mut settings = Settings::new();
    settings.insert("drive".into(), json!(amount));
    Device::new("drive", settings)
}

fn echo() -> Device {
    studio::KNOWN
        .iter()
        .find(|known| known.kind == "echo")
        .expect("echo device")
        .device()
}

fn long_chain_project() -> (Project, Vec<Id>) {
    let mut song = jam();
    let effects = [
        drive(1.5),
        Device::new("gate", Settings::new()),
        echo(),
        drive(3.0),
        Device::new("soft clipper", Settings::new()),
        drive(4.5),
        echo(),
        Device::new("gate", Settings::new()),
        drive(6.0),
        Device::new("soft clipper", Settings::new()),
        echo(),
        drive(7.5),
    ];
    let bass = Device::new("bass", Settings::new());
    let mut devices = vec![bass];
    devices.extend(effects);
    let ids = devices.iter().map(|d| d.id).collect();
    song.tracks[1].devices = devices;
    song.controls.clear();
    (song, ids)
}

fn duplicate_drives_project(count: u32) -> (Project, Vec<Id>) {
    let mut song = jam();
    let mut devices = vec![Device::new("kick", Settings::new())];
    for i in 0..count {
        devices.push(drive(1.0 + f64::from(i) * 0.5));
    }
    let ids = devices.iter().map(|d| d.id).collect();
    song.tracks[0].devices = devices;
    song.controls.clear();
    (song, ids)
}

fn nested_long_chain_project() -> (Project, Layer, Vec<Id>) {
    let low = Layer::new("Low");
    let high = Layer::new("High");
    let rack = Device::rack(INSTRUMENT, vec![low.clone(), high.clone()]);
    let mut devices = vec![rack, Device::new("bass", Settings::new()).inside(&low)];
    let mut low_ids = vec![devices[1].id];
    for i in 0_u32..10 {
        let fx = if i % 2 == 0 {
            drive(1.0 + f64::from(i) * 0.5).inside(&low)
        } else {
            echo().inside(&low)
        };
        low_ids.push(fx.id);
        devices.push(fx);
    }
    devices.push(Device::new("bass", Settings::new()).inside(&high));
    devices.push(Device::new("gate", Settings::new()).inside(&high));
    devices.push(drive(2.0));
    let track = Track {
        name: "Pair".into(),
        devices,
        ..Track::default()
    };
    let project = Project {
        tracks: vec![track].into(),
        ..Project::default()
    };
    (project, low, low_ids)
}

fn wide_plugin_chain_project() -> (Project, Vec<Id>) {
    let mut song = jam();
    let mut devices = vec![Device::new("bass", Settings::new())];
    for i in 0..5 {
        devices.push(Device::plugin(
            Format::Clap,
            &format!("eq-{i}"),
            "Pro-Q",
            false,
        ));
    }
    let ids = devices.iter().map(|d| d.id).collect();
    song.tracks[1].devices = devices;
    song.controls.clear();
    (song, ids)
}

fn chain_viewport(d: &Desk) -> [f32; 4] {
    d.screen
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some("chain"))
        .expect("chain viewport")
        .rect
}

fn chain_scroll_x(d: &Desk) -> f64 {
    d.screen
        .scroll_offset_f64("chain")
        .expect("chain scroll offset")
        .0
}

fn assert_within_x(label: &str, bounds: [f32; 4], viewport: [f32; 4]) {
    let [x, _, w, _] = bounds;
    let [vx, _, vw, _] = viewport;
    assert!(
        x >= vx - 1.0 && x + w <= vx + vw + 1.0,
        "{label} [{x}..{}] outside chain viewport [{vx}..{}]",
        x + w,
        vx + vw
    );
}

fn focus_button(d: &mut Desk, name: &str) {
    assert!(
        d.screen
            .accessibility_action_by_role("button", name, Action::Focus, None)
            .expect("single button with accessible name"),
        "{name}"
    );
    d.screen.frame(0.0);
    assert!(d.get(name).focused, "{name} did not take focus");
}

fn assert_focus_ring(d: &Desk, name: &str) {
    let el = d
        .screen
        .find_by_role("button", name)
        .expect("focused button in element tree");
    assert!(el.focused && el.focus_visible, "{name} lost focus ring");
}

fn secondary(d: &mut Desk, name: &str) {
    let [x, y, width, height] = d.get(name).bounds;
    d.screen.secondary_down(x + width / 2.0, y + height / 2.0);
    d.screen.secondary_up(x + width / 2.0, y + height / 2.0);
    d.screen.frame(0.0);
    d.screen.frame(0.0);
}

fn device_label(d: &Desk, track: usize, at: usize) -> String {
    let device = &d.screen.state.studio.project().tracks[track].devices[at];
    let title = match device.kind.as_str() {
        "bass" => "Bass",
        "kick" => "Kick",
        "drive" => "Drive",
        "gate" => "Gate",
        "echo" => "Echo",
        "soft clipper" => "Soft clipper",
        "ducker" => "Ducker",
        other => other,
    };
    format!("{title} {}", at + 1)
}

fn last_fully_visible_effect(d: &Desk, track: usize, viewport: [f32; 4]) -> usize {
    let [vx, _, vw, _] = viewport;
    let count = d.screen.state.studio.project().tracks[track].devices.len();
    let mut picked = None;
    for at in 1..count {
        let name = device_label(d, track, at);
        let [x, _, w, _] = d.get(&name).bounds;
        if x >= vx - 1.0 && x + w <= vx + vw + 1.0 {
            picked = Some(at);
        }
    }
    picked.expect("at least one fully visible effect")
}

fn device_position(d: &Desk, track: usize, id: Id) -> usize {
    d.screen.state.studio.project().tracks[track]
        .devices
        .iter()
        .position(|device| device.id == id)
        .expect("moved device present")
}

#[test]
fn keyboard_move_on_and_move_back_keep_long_chain_device_visible_and_focused() {
    let (song, ids) = long_chain_project();
    let mut d = Desk::with(song, (1250.0, 760.0));
    d.click("Devices of Bass");
    let viewport = chain_viewport(&d);
    assert_eq!(chain_scroll_x(&d), 0.0);

    let start = last_fully_visible_effect(&d, 1, viewport);
    let moved_id = ids[start];
    let expected_settings = d.screen.state.studio.project().tracks[1].devices[start]
        .settings
        .clone();
    let last_index = ids.len() - 1;
    assert!(start < last_index, "start {start} must be before end");

    let start_label = device_label(&d, 1, start);
    focus_button(&mut d, &format!("Move on {start_label}"));

    let mut snapshots = vec![d.screen.state.studio.project().clone()];
    for expected_at in (start + 1)..=last_index {
        let before_step = d.screen.state.studio.undo_step();
        d.key(Key::Enter, Mods::NONE);
        assert_ne!(d.screen.state.studio.undo_step(), before_step);
        assert_eq!(d.screen.state.studio.undo_name(), Some("Move device"));
        assert_eq!(device_position(&d, 1, moved_id), expected_at);
        assert_eq!(
            d.screen.state.studio.project().tracks[1].devices[expected_at].settings,
            expected_settings
        );

        let card_name = device_label(&d, 1, expected_at);
        assert_within_x(&card_name, d.get(&card_name).bounds, viewport);
        assert!(chain_scroll_x(&d) > 0.0, "chain must scroll right");

        let expected_focus = if expected_at < last_index {
            format!("Move on {card_name}")
        } else {
            assert!(d.get(&format!("Move on {card_name}")).disabled);
            format!("Move back {card_name}")
        };
        let focused = d.get(&expected_focus);
        assert!(focused.focused, "{expected_focus} should be focused");
        assert!(!focused.disabled, "{expected_focus} should be enabled");
        assert_focus_ring(&d, &expected_focus);
        assert_within_x(&expected_focus, focused.bounds, viewport);
        snapshots.push(d.screen.state.studio.project().clone());
    }

    // Walk back all the way to the first effect slot (index 1, after Bass 1).
    for expected_at in (1..last_index).rev() {
        let before_step = d.screen.state.studio.undo_step();
        d.key(Key::Enter, Mods::NONE);
        assert_ne!(d.screen.state.studio.undo_step(), before_step);
        assert_eq!(device_position(&d, 1, moved_id), expected_at);
        assert_eq!(
            d.screen.state.studio.project().tracks[1].devices[expected_at].settings,
            expected_settings
        );

        let card_name = device_label(&d, 1, expected_at);
        assert_within_x(&card_name, d.get(&card_name).bounds, viewport);

        let expected_focus = if expected_at > 1 {
            format!("Move back {card_name}")
        } else {
            assert!(d.get(&format!("Move back {card_name}")).disabled);
            format!("Move on {card_name}")
        };
        let focused = d.get(&expected_focus);
        assert!(focused.focused, "{expected_focus} should be focused");
        assert!(!focused.disabled, "{expected_focus} should be enabled");
        assert_focus_ring(&d, &expected_focus);
        assert_within_x(&expected_focus, focused.bounds, viewport);
        snapshots.push(d.screen.state.studio.project().clone());
    }

    // One Undo per successful move restores every intermediate order.
    snapshots.pop();
    while let Some(previous) = snapshots.pop() {
        d.key(Key::Command('z'), Mods::CMD);
        assert_eq!(d.screen.state.studio.project(), &previous);
    }
    assert_eq!(d.screen.state.studio.undo_step(), None);
}

#[test]
fn pointer_and_context_menu_reorder_duplicate_names_in_narrow_browser_view() {
    let (song, ids) = duplicate_drives_project(10);
    let mut d = Desk::with(song, (1064.0, 520.0));
    d.click("Devices of Drums");
    d.click("Device browser");
    let viewport = chain_viewport(&d);
    assert!(viewport[2] < 800.0, "browser should narrow the chain");

    let start = last_fully_visible_effect(&d, 0, viewport);
    let moved_id = ids[start];
    let expected_settings = d.screen.state.studio.project().tracks[0].devices[start]
        .settings
        .clone();
    let last_index = ids.len() - 1;
    assert!(start < last_index);

    // Pointer clicks move the exact duplicate Drive to the right edge and back.
    let mut moves = 0;
    for expected_at in (start + 1)..=last_index {
        let from_label = format!("Drive {expected_at}");
        let btn = format!("Move on {from_label}");
        assert_within_x(&btn, d.get(&btn).bounds, viewport);
        d.click(&btn);
        moves += 1;

        assert_eq!(device_position(&d, 0, moved_id), expected_at);
        assert_eq!(
            d.screen.state.studio.project().tracks[0].devices[expected_at].settings,
            expected_settings
        );
        let card_name = format!("Drive {}", expected_at + 1);
        assert_within_x(&card_name, d.get(&card_name).bounds, viewport);
        assert!(chain_scroll_x(&d) > 0.0);

        let next_focus = if expected_at < last_index {
            format!("Move on {card_name}")
        } else {
            format!("Move back {card_name}")
        };
        let focused = d.get(&next_focus);
        assert!(focused.focused, "{next_focus} should hold focus");
        assert_within_x(&next_focus, focused.bounds, viewport);
    }

    // Pointer click Move back all the way to slot 1 (left edge after Kick 1).
    for expected_at in (1..last_index).rev() {
        let from_label = format!("Drive {}", expected_at + 2);
        let btn = format!("Move back {from_label}");
        assert_within_x(&btn, d.get(&btn).bounds, viewport);
        d.click(&btn);
        moves += 1;

        assert_eq!(device_position(&d, 0, moved_id), expected_at);
        let card_name = format!("Drive {}", expected_at + 1);
        assert_within_x(&card_name, d.get(&card_name).bounds, viewport);
        let next_focus = if expected_at > 1 {
            format!("Move back {card_name}")
        } else {
            format!("Move on {card_name}")
        };
        assert!(d.get(&next_focus).focused, "{next_focus} should hold focus");
    }

    // Context menu Move on keeps focus on the moved device card and scrolls it.
    let ctx_start = last_fully_visible_effect(&d, 0, viewport);
    let ctx_id = d.screen.state.studio.project().tracks[0].devices[ctx_start].id;
    secondary(&mut d, &format!("Drive {}", ctx_start + 1));
    d.click("Move on");
    moves += 1;
    let moved_at = ctx_start + 1;
    assert_eq!(device_position(&d, 0, ctx_id), moved_at);
    let moved_card = format!("Drive {}", moved_at + 1);
    assert!(d.get(&moved_card).focused, "{moved_card} should be focused");
    assert_within_x(&moved_card, d.get(&moved_card).bounds, viewport);

    // Shift+F10 on the focused card acts on the same moved device.
    d.key(
        Key::Function(10),
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    d.click("Move back");
    moves += 1;
    assert_eq!(device_position(&d, 0, ctx_id), ctx_start);
    let back_card = format!("Drive {}", ctx_start + 1);
    assert!(d.get(&back_card).focused);
    assert_within_x(&back_card, d.get(&back_card).bounds, viewport);

    for _ in 0..moves {
        d.key(Key::Command('z'), Mods::CMD);
    }
    assert_eq!(d.screen.state.studio.undo_step(), None);
}

#[test]
fn nested_rack_chain_reorder_keeps_moved_device_visible_and_focused() {
    let (project, low, low_ids) = nested_long_chain_project();
    let mut d = Desk::with(project, (1064.0, 620.0));
    d.click("Devices of Pair");
    d.click("Chains of Instrument rack 1");
    d.click("Devices in chain 1 · Low");

    let viewport = chain_viewport(&d);
    let start_in_low = (1..low_ids.len())
        .rev()
        .find(|&k| {
            let at = device_position(&d, 0, low_ids[k]);
            let name = device_label(&d, 0, at);
            let [x, _, w, _] = d.get(&name).bounds;
            x >= viewport[0] - 1.0 && x + w <= viewport[0] + viewport[2] + 1.0
        })
        .expect("visible nested effect");
    let moved_id = low_ids[start_in_low];
    let last_in_low = low_ids.len() - 1;
    assert!(start_in_low < last_in_low);

    let before_tail =
        d.screen.state.studio.project().tracks[0].devices[1 + low_ids.len()..].to_vec();
    let start_at = device_position(&d, 0, moved_id);
    let start_btn = format!("Move on {}", device_label(&d, 0, start_at));
    focus_button(&mut d, &start_btn);

    let mut moves = 0;
    for step in (start_in_low + 1)..=last_in_low {
        d.key(Key::Enter, Mods::NONE);
        moves += 1;
        let expected_at = 1 + step;
        assert_eq!(device_position(&d, 0, moved_id), expected_at);
        assert_eq!(
            d.screen.state.studio.project().tracks[0].devices[expected_at].layer,
            Some(low.id)
        );
        let card = device_label(&d, 0, expected_at);
        assert_within_x(&card, d.get(&card).bounds, viewport);
        assert!(chain_scroll_x(&d) > 0.0);
        let next_btn = if step < last_in_low {
            format!("Move on {card}")
        } else {
            assert!(d.get(&format!("Move on {card}")).disabled);
            format!("Move back {card}")
        };
        assert!(d.get(&next_btn).focused, "{next_btn} should be focused");
        assert_within_x(&next_btn, d.get(&next_btn).bounds, viewport);
    }

    // Move back to first effect slot inside Low (index 2, after Bass 2).
    for step in (1..last_in_low).rev() {
        d.key(Key::Enter, Mods::NONE);
        moves += 1;
        let expected_at = 1 + step;
        assert_eq!(device_position(&d, 0, moved_id), expected_at);
        let card = device_label(&d, 0, expected_at);
        assert_within_x(&card, d.get(&card).bounds, viewport);
        let next_btn = if step > 1 {
            format!("Move back {card}")
        } else {
            assert!(d.get(&format!("Move back {card}")).disabled);
            format!("Move on {card}")
        };
        assert!(d.get(&next_btn).focused, "{next_btn} should be focused");
    }

    assert_eq!(
        d.screen.state.studio.project().tracks[0].devices[1 + low_ids.len()..],
        before_tail
    );
    for _ in 0..moves {
        d.key(Key::Command('z'), Mods::CMD);
    }
    assert_eq!(d.screen.state.studio.undo_step(), None);
}

#[test]
fn card_wider_than_viewport_stays_visible_and_reachable_for_next_move() {
    let (song, ids) = wide_plugin_chain_project();
    let mut d = Desk::with(song, (660.0, 560.0));
    d.click("Devices of Bass");
    d.key(Key::Command('2'), Mods::CMD);
    d.click("Device browser");
    d.click("Inputs and sends of Bass");

    let viewport = chain_viewport(&d);
    let [vx, _, vw, _] = viewport;
    let first_card = d.get("Pro-Q 2").bounds;
    assert!(
        first_card[2] > vw,
        "card width {} must exceed chain viewport width {vw}",
        first_card[2]
    );

    // Move Pro-Q 2 right across all positions by keyboard, then back by pointer.
    let moved_id = ids[1];
    let last_index = ids.len() - 1;
    focus_button(&mut d, "Move on Pro-Q 2");
    for expected_at in 2..=last_index {
        let before = d.screen.state.studio.project().clone();
        d.key(Key::Enter, Mods::NONE);
        assert_eq!(device_position(&d, 1, moved_id), expected_at);
        let card_name = format!("Pro-Q {}", expected_at + 1);
        let [cx, _, cw, _] = d.get(&card_name).bounds;
        assert!(
            cx <= vx + 1.0 && cx + cw >= vx + vw - 1.0,
            "oversized {card_name} [{cx}..{}] should fill viewport [{vx}..{}]",
            cx + cw,
            vx + vw
        );
        let expected_focus = if expected_at < last_index {
            format!("Move on {card_name}")
        } else {
            format!("Move back {card_name}")
        };
        let btn = d.get(&expected_focus);
        assert!(btn.focused, "{expected_focus} should be focused");
        assert_within_x(&expected_focus, btn.bounds, viewport);

        // Verify one Undo restores previous order, then Redo to continue.
        d.key(Key::Command('z'), Mods::CMD);
        assert_eq!(d.screen.state.studio.project(), &before);
        d.key(
            Key::Command('z'),
            Mods {
                cmd: true,
                shift: true,
                ..Mods::NONE
            },
        );
        assert_eq!(device_position(&d, 1, moved_id), expected_at);
    }

    // Move all the way back left via pointer clicks on the visible Move back button.
    for expected_at in (1..last_index).rev() {
        let from_name = format!("Pro-Q {}", expected_at + 2);
        let click_btn = format!("Move back {from_name}");
        assert_within_x(&click_btn, d.get(&click_btn).bounds, viewport);
        d.click(&click_btn);
        assert_eq!(device_position(&d, 1, moved_id), expected_at);

        let card_name = format!("Pro-Q {}", expected_at + 1);
        let [cx, _, cw, _] = d.get(&card_name).bounds;
        assert!(
            cx <= vx + 1.0 && cx + cw >= vx + vw - 1.0,
            "oversized {card_name} [{cx}..{}] should fill viewport [{vx}..{}]",
            cx + cw,
            vx + vw
        );
        let expected_focus = if expected_at > 1 {
            format!("Move back {card_name}")
        } else {
            format!("Move on {card_name}")
        };
        let btn = d.get(&expected_focus);
        assert!(btn.focused, "{expected_focus} should be focused");
        assert_within_x(&expected_focus, btn.bounds, viewport);
    }
}

#[test]
fn refused_and_cancelled_moves_leave_chain_playback_selection_and_scroll_unchanged() {
    let (song, _ids) = long_chain_project();
    let mut d = Desk::with(song, (1250.0, 760.0));
    d.click("Select Bass, Reese");
    d.click("Devices of Bass");
    d.click("Play");
    d.wait(12_288);
    assert!(d.screen.state.studio.is_playing());
    assert!(d.get("Select Bass, Reese").checked);

    let viewport = chain_viewport(&d);
    let check_unchanged =
        |d: &Desk, expected_project: &Project, expected_scroll: f64, expected_undo: Option<Id>| {
            assert_eq!(d.screen.state.studio.project(), expected_project);
            assert_eq!(d.screen.state.studio.undo_step(), expected_undo);
            assert!(d.screen.state.studio.is_playing());
            assert!(d.get("Select Bass, Reese").checked);
            assert!(
                (chain_scroll_x(d) - expected_scroll).abs() < 0.5,
                "scroll moved from {expected_scroll} to {}",
                chain_scroll_x(d)
            );
        };

    // 1. Disabled Move back at left edge (after instrument).
    let before = d.screen.state.studio.project().clone();
    let scroll0 = chain_scroll_x(&d);
    let undo0 = d.screen.state.studio.undo_step();
    assert!(d.get("Move back Drive 2").disabled);
    d.click("Move back Drive 2");
    check_unchanged(&d, &before, scroll0, undo0);

    // 2. Context menu Escape cancellation leaves everything untouched.
    secondary(&mut d, "Drive 2");
    d.key(Key::Down, Mods::NONE);
    d.key(Key::Escape, Mods::NONE);
    check_unchanged(&d, &before, scroll0, undo0);

    // 3. Context menu disabled Move back at left edge.
    secondary(&mut d, "Drive 2");
    assert!(d.get("Move back").disabled);
    d.click("Move back");
    d.key(Key::Escape, Mods::NONE);
    check_unchanged(&d, &before, scroll0, undo0);

    // 4. Drag cancelled with Escape and drag dropped before instrument.
    let [dx, dy, _, _] = d.get("Gate 3").bounds;
    let from = (dx + 24.0, dy + 16.0);
    let [ix, iy, _, ih] = d.get("Bass 1").bounds;
    let before_inst = (ix + 12.0, iy + ih / 2.0);
    d.screen.pointer_down(from.0, from.1);
    d.screen.pointer_move(before_inst.0, before_inst.1);
    d.screen.frame(0.0);
    d.key(Key::Escape, Mods::NONE);
    d.screen.pointer_up(before_inst.0, before_inst.1);
    d.screen.frame(0.0);
    check_unchanged(&d, &before, scroll0, undo0);

    d.screen.pointer_down(from.0, from.1);
    d.screen.pointer_move(before_inst.0, before_inst.1);
    d.screen.frame(0.0);
    d.screen.pointer_up(before_inst.0, before_inst.1);
    d.screen.frame(0.0);
    check_unchanged(&d, &before, scroll0, undo0);

    // 5. Scroll to the right edge via a real keyboard move while playing, then
    // verify playback + selection stayed intact and disabled Move on at the
    // right edge leaves chain, playback, selection, and non-zero scroll intact.
    let start = last_fully_visible_effect(&d, 1, viewport);
    let last_index = d.screen.state.studio.project().tracks[1].devices.len() - 1;
    let label = device_label(&d, 1, start);
    focus_button(&mut d, &format!("Move on {label}"));
    for _ in start..last_index {
        d.key(Key::Enter, Mods::NONE);
    }
    assert!(d.screen.state.studio.is_playing());
    assert!(d.get("Select Bass, Reese").checked);
    let at_end_project = d.screen.state.studio.project().clone();
    let at_end_scroll = chain_scroll_x(&d);
    let at_end_undo = d.screen.state.studio.undo_step();
    assert!(at_end_scroll > 0.0);

    let last_label = device_label(&d, 1, last_index);
    let disabled_on = format!("Move on {last_label}");
    assert!(d.get(&disabled_on).disabled);
    d.click(&disabled_on);
    check_unchanged(&d, &at_end_project, at_end_scroll, at_end_undo);

    secondary(&mut d, &last_label);
    assert!(d.get("Move on").disabled);
    d.click("Move on");
    d.key(Key::Escape, Mods::NONE);
    check_unchanged(&d, &at_end_project, at_end_scroll, at_end_undo);
}

mod drop_position;
