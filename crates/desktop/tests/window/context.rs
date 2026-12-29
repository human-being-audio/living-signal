use super::{Desk, Key, Mods, jam};
const BODY: &str = "Select Drums, Rolling";
const FIRE: &str = "Drums, Rolling";

pub(crate) fn secondary(d: &mut Desk, name: &str) {
    let [x, y, width, height] = d.get(name).bounds;
    d.screen.secondary_down(x + width / 2., y + height / 2.);
    d.screen.secondary_up(x + width / 2., y + height / 2.);
    d.screen.frame(0.);
    d.screen.frame(0.);
}

#[test]
fn only_the_triangle_launches_until_live_is_on() {
    let mut d = Desk::with(jam(), (1100., 640.));
    d.click(BODY);
    assert!(d.get(BODY).checked);
    assert!(!d.screen.state.studio.is_playing());
    assert!(d.get(FIRE).bounds[2] >= 22.);
    d.click(FIRE);
    d.wait(24_000);
    assert!(d.screen.state.studio.is_playing());
    d.click("Stop");
    d.click("Live");
    assert!(d.get("Live").checked);
    assert!(d.get(FIRE).bounds[2] > 100.);
    d.click(FIRE);
    d.wait(24_000);
    assert!(d.screen.state.studio.is_playing());
}

#[test]
fn a_menu_targets_the_clip_and_escape_returns_focus_without_firing_it() {
    let mut d = Desk::with(jam(), (1064., 320.));
    secondary(&mut d, BODY);
    let item = d.get("Edit clip");
    assert!(item.focused);
    assert_eq!(item.role, "menu-item");
    d.key(Key::Down, Mods::NONE);
    assert!(d.get("Launch clip").focused);
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get(BODY).focused);
    d.key(
        Key::Function(10),
        Mods {
            shift: true,
            ..Mods::NONE
        },
    );
    assert!(d.get("Edit clip").focused);
    d.key(Key::Enter, Mods::NONE);
    d.get("Notes of Rolling");
    assert!(!d.screen.state.studio.is_playing());
    assert!(d.screen.state.studio.undo_step().is_none());
}

#[test]
fn double_click_edits_and_an_outside_press_never_launches_through_a_menu() {
    let mut d = Desk::with(jam(), (1100., 640.));
    let [x, y, _, _] = d.get("Launch Drop").bounds;
    secondary(&mut d, "Select Bass, Reese");
    d.screen.pointer_down(x + 4., y + 4.);
    d.screen.pointer_up(x + 4., y + 4.);
    d.screen.frame(0.);
    assert!(d.find("Edit clip").is_none());
    d.click(BODY);
    d.click(BODY);
    d.get("Notes of Rolling");
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn track_actions_open_the_right_chain_and_transport_actions_leave_it_in_place() {
    let mut d = Desk::with(jam(), (1100., 640.));
    secondary(&mut d, "Keys play Bass");
    d.click("Show devices");
    assert!(d.get("Devices of Bass").checked);
    secondary(&mut d, "Play");
    d.click("Metronome");
    assert!(d.screen.state.studio.has_metronome());
    assert!(d.get("Devices of Bass").checked);
    assert!(!d.screen.state.studio.is_playing());
}

/// Track names and scene buttons stay in sight, and nothing is drawn over
/// anything else.
#[test]
fn nothing_overlaps_on_a_big_song() {
    let mut desk = Desk::with(super::crowd(), (1_400.0, 900.0));
    desk.click("Launch Scene 2");
    desk.wait(40_000);
    desk.click("Launch Scene 4");
    desk.wait(480);
    let all = desk.all();
    let mut pairs = 0;
    for (name, body) in &all {
        if let Some(launch) = name.strip_prefix("Select ")
            && launch.contains(", ")
        {
            let fire = all
                .iter()
                .find(|(n, _)| n == launch)
                .expect("each body has a launch target")
                .1
                .bounds;
            assert_eq!(fire[2..], [24., 24.], "{name}");
            assert_eq!(body.bounds[3], 24., "{name}");
            assert_eq!(body.bounds[1], fire[1], "{name}");
            assert!(
                fire[0] + fire[2] <= body.bounds[0]
                    && body.bounds[2] >= 60.
                    && body.bounds[0] + body.bounds[2] <= fire[0] + 118.,
                "{name}"
            );
            pairs += 1;
        }
    }
    assert!(pairs > 500, "{pairs}");
    desk.click("Live");
    let slots: Vec<_> = desk
        .all()
        .into_iter()
        .filter(|(name, on)| on.role == "button" && name.contains(", "))
        .collect();
    assert!(slots.len() > 500, "{}", slots.len());
    for (name, slot) in slots {
        assert_eq!(slot.bounds[2..], [118.0, 24.0], "{name}");
    }
}

#[test]
fn right_click_on_a_note_uses_the_selection_and_undo_keeps_the_others() {
    let mut d = Desk::with(jam(), (1100., 640.));
    secondary(&mut d, "Select Drums, Fours");
    d.click("Edit clip");
    let before = d.notes();
    assert_eq!(before.len(), 4);
    secondary(&mut d, "C1 at 1.2, 1/4 beat");
    d.click("Delete notes");
    assert_eq!(
        d.notes(),
        [&before[0], &before[2], &before[3]].map(String::as_str)
    );
    d.click("Undo");
    assert_eq!(d.notes(), before);
    d.key(
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::NONE
        },
    );
    secondary(&mut d, "C1 at 1.3, 1/4 beat");
    d.click("Delete notes");
    assert_eq!(d.notes(), [] as [String; 0]);
    d.click("Undo");
    assert_eq!(d.notes(), before);
}

#[test]
fn menus_follow_a_phrase_from_its_slot_to_a_short_arrangement() {
    let mut d = Desk::with(jam(), (1064., 320.));
    d.screen
        .state
        .act(studio::Command::StartAt(timing::Quarters::whole(4)));
    d.screen.frame(0.);
    secondary(&mut d, BODY);
    d.click("Place at Start");
    let placed = "Drums, Rolling at 2, 1 bar";
    assert!(d.get(placed).selected);
    secondary(&mut d, placed);
    d.key(Key::End, Mods::NONE);
    d.screen.frame(1.0);
    let last = d.get("Delete clips");
    assert!(
        last.focused && last.bounds[1] >= 0. && last.bounds[1] + last.bounds[3] <= 320.,
        "{last:?}"
    );
    d.key(Key::Enter, Mods::NONE);
    assert!(d.find(placed).is_none());
    d.click("Undo");
    d.get(placed);
}

#[test]
fn resetting_a_fader_and_moving_a_device_each_use_one_undo() {
    let mut d = Desk::with(jam(), (1200., 740.));
    let spot = d.spot("Bass pan", 30.);
    d.pull(spot, (15.5, 0.));
    assert_eq!(d.get("Bass pan").value, "50 R");
    secondary(&mut d, "Bass pan");
    d.click("Reset to default");
    assert_eq!(d.get("Bass pan").value, "C");
    d.click("Undo");
    assert_eq!(d.get("Bass pan").value, "50 R");
    d.click("Devices of Mix");
    d.click("New device");
    d.click("Drive");
    secondary(&mut d, "Move back Drive 2");
    assert!(d.get("Move on").disabled);
    d.click("Move back");
    assert_eq!(d.get("Devices of Mix").value, "Drive, Soft clipper");
    d.click("Undo");
    assert_eq!(d.get("Devices of Mix").value, "Soft clipper, Drive");
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn a_waveform_offers_the_same_beat_editor_as_the_toolbar() {
    let (_folder, mut d) = super::sounds::with_sound("context-anchors", 3);
    d.key(Key::Enter, Mods::NONE);
    secondary(&mut d, "Sound One");
    d.click("Beat anchors…");
    assert_eq!(d.get("Beat anchors").role, "dialog");
}

#[test]
fn escape_from_a_control_menu_keeps_the_device_open_and_automation_uses_that_knob() {
    let mut d = Desk::with(jam(), (1180., 590.));
    d.click("Devices of Bass");
    d.click("Controls on Bass 1");
    secondary(&mut d, "Bass 1 Cutoff");
    d.get("Automate");
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get("Bass 1 Cutoff").focused);
    secondary(&mut d, "Bass 1 Cutoff");
    d.click("Automate");
    assert_eq!(d.get("Bass 1 Cutoff, automated").value, "700 Hz");
}

#[test]
fn a_menu_kept_open_by_space_must_not_act_on_a_replacement_track() {
    let mut d = Desk::with(jam(), (1064., 450.));
    secondary(&mut d, BODY);
    d.letter(" ");
    d.wait(12_288);
    assert!(d.get("Edit clip").focused);
    d.screen
        .state
        .act(studio::Command::Edit(project::Edit::RemoveTrack(0)));
    d.screen.frame(0.);
    assert!(d.find("Edit clip").is_none());
}

#[test]
fn space_in_an_action_menu_controls_transport_without_choosing_the_item() {
    let mut d = Desk::with(jam(), (1064., 450.));
    d.click("Play");
    d.wait(12_288);
    assert!(d.screen.state.studio.is_playing());
    secondary(&mut d, BODY);
    d.key(Key::Down, Mods::NONE);
    assert!(d.get("Launch clip").focused);
    d.letter(" ");
    d.wait(12_288);
    assert!(
        !d.screen.state.studio.is_playing(),
        "Space still stops the song"
    );
    assert!(d.get("Launch clip").focused);
    d.letter(" ");
    d.wait(12_288);
    assert!(d.screen.state.studio.is_playing());
    assert!(d.get("Launch clip").focused);
    assert_ne!(d.get(FIRE).value, "playing");
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get(BODY).focused);
}
