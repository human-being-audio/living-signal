//! Focus and selection across scanning -> ready transitions.
use super::{Desk, Key, Mods, OPEN, Project, SEARCH, VST, hosted, jam};
use project::Format;
use rune::a11y::Action;
use studio::{GivenUp, Listed, Rehearsal, Studio, Understudies};

fn plugin(name: &str, format: Format, instrument: bool, id: &str) -> Listed {
    Listed {
        name: name.into(),
        vendor: "North".into(),
        format,
        is_instrument: instrument,
        id: id.into(),
    }
}

fn desk(project: Project, listed: Vec<Listed>, given_up: Vec<GivenUp>) -> (Desk, Understudies) {
    let room = Rehearsal::default();
    let rack = Understudies::having(listed, given_up);
    let studio = Studio::new(project, Box::new(room.clone())).with(Box::new(rack.clone()));
    (Desk::around(studio, room, (1_250., 760.)), rack)
}

fn focus_button(d: &mut Desk, label: &str) {
    assert!(
        d.screen
            .accessibility_action_by_role("button", label, Action::Focus, None)
            .unwrap_or(false),
        "could not focus {label}"
    );
    d.screen.frame(0.);
    assert!(d.get(label).focused, "expected {label} focused");
}

#[test]
fn rescan_keeps_focus_and_ignores_repeated_return_until_ready() {
    let (mut d, rack) = hosted(jam());
    let song = d.screen.state.studio.project().clone();
    d.click("Devices of Bass");
    d.click(OPEN);
    rack.hold_scans();
    focus_button(&mut d, "Rescan plugins");

    d.key(Key::Enter, Mods::NONE);
    d.wait(480);
    assert_eq!(rack.scans(), 1);
    assert!(d.find("Finding plugins…").is_some());
    assert!(d.get("Rescan plugins").focused);
    assert!(d.get("Rescan plugins").disabled);

    // Repeated Return while scanning must neither start another scan nor edit the song.
    for _ in 0..2 {
        d.key(Key::Enter, Mods::NONE);
        d.wait(480);
        assert_eq!(rack.scans(), 1);
        assert!(d.get("Rescan plugins").focused);
        assert_eq!(d.screen.state.studio.project(), &song);
    }

    rack.finish_scan(
        vec![
            plugin("Daybreak", Format::Vst3, true, "test.Daybreak"),
            plugin("Daybreak", Format::Clap, true, "test.Daybreak"),
            plugin("Mist", Format::Clap, false, "test.Mist"),
        ],
        vec![],
    );
    d.wait(480);
    assert!(d.find("Finding plugins…").is_none());
    assert!(d.find("Absent.vst3, Could not start").is_none());
    assert!(d.get("Rescan plugins").focused);
    assert!(!d.get("Rescan plugins").disabled);
    assert_eq!(d.screen.state.studio.project(), &song);

    // Pressing Return again after ready rescans instead of loading a device.
    d.key(Key::Enter, Mods::NONE);
    d.wait(480);
    assert_eq!(rack.scans(), 2);
    assert!(d.get("Rescan plugins").focused);
    assert!(d.get("Rescan plugins").disabled);
    assert_eq!(d.screen.state.studio.project(), &song);

    // Escape closes just the browser while scanning and leaves Devices open.
    d.key(Key::Escape, Mods::NONE);
    assert!(d.find(SEARCH).is_none());
    assert!(d.get(OPEN).focused);
    assert!(d.get("Devices of Bass").checked);
    assert_eq!(d.screen.state.studio.project(), &song);
}

#[test]
fn rescan_in_empty_plugins_view_stays_focused_through_ready() {
    let failed = vec![GivenUp {
        name: "Absent.vst3".into(),
        why: "Could not start".into(),
    }];
    let (mut d, rack) = desk(jam(), vec![], failed);
    d.click(OPEN);
    d.click("Plugins");
    rack.hold_scans();
    focus_button(&mut d, "Rescan plugins");

    d.key(Key::Enter, Mods::NONE);
    d.wait(480);
    assert_eq!(rack.scans(), 1);
    assert!(d.get("Rescan plugins").focused);
    assert!(d.get("Rescan plugins").disabled);

    rack.finish_scan(vec![], vec![]);
    d.wait(480);
    assert!(d.get("Rescan plugins").focused);
    assert!(!d.get("Rescan plugins").disabled);
    assert!(d.find("Absent.vst3, Could not start").is_none());
    assert!(d.find("No matching devices").is_some());
}

#[test]
fn compact_chooser_find_plugins_keeps_focus_on_repeated_return() {
    let (mut d, rack) = hosted(jam());
    let song = d.screen.state.studio.project().clone();
    d.click("Devices of Bass");
    d.click("New device");
    rack.hold_scans();
    focus_button(&mut d, "Find plugins again");

    d.key(Key::Enter, Mods::NONE);
    d.wait(480);
    assert_eq!(rack.scans(), 1);
    assert!(d.get("Finding plugins…").focused);
    assert!(d.get("Finding plugins…").disabled);

    // Repeated Return must stay on the busy button instead of submitting Search.
    d.key(Key::Enter, Mods::NONE);
    d.wait(480);
    assert_eq!(rack.scans(), 1);
    assert!(d.get("Finding plugins…").focused);
    assert_eq!(d.screen.state.studio.project(), &song);

    rack.finish_scan(
        vec![
            plugin("Mist", Format::Clap, false, "test.Mist"),
            plugin("Zeta", Format::Vst3, false, "test.Zeta"),
        ],
        vec![],
    );
    d.wait(480);
    assert!(d.find("Zeta, North").is_some());
    assert!(d.get("Find plugins again").focused);
    assert!(!d.get("Find plugins again").disabled);

    d.key(Key::Enter, Mods::NONE);
    d.wait(480);
    assert_eq!(rack.scans(), 2);
    assert!(d.get("Finding plugins…").focused);
    assert_eq!(d.screen.state.studio.project(), &song);

    d.key(Key::Escape, Mods::NONE);
    assert!(d.find("Finding plugins…").is_none());
    assert!(d.get("New device").focused);
}

#[test]
fn empty_search_during_scan_selects_the_first_match_when_ready_and_keeps_caret() {
    let (mut d, rack) = desk(Project::default(), vec![], vec![]);
    rack.start_scan();
    d.click("Choose an instrument");
    d.letters("north");
    for _ in 0..3 {
        d.key(Key::Left, Mods::NONE);
    }
    assert!(d.get(SEARCH).focused);
    assert!(d.find("Finding plugins…").is_some());
    assert!(d.find("No matching devices").is_none());

    // First scan delivers Daybreak matching "north".
    rack.finish_scan(
        vec![plugin("Daybreak", Format::Vst3, true, "test.Daybreak")],
        vec![],
    );
    d.wait(480);
    assert!(d.get(SEARCH).focused);
    assert!(d.get(VST).selected);
    assert!(d.find("New track with Daybreak").is_some());

    // A second scan adding an earlier item follows Daybreak rather than substituting.
    rack.finish_scan(
        vec![
            plugin("Ahead", Format::Vst3, true, "test.Ahead"),
            plugin("Daybreak", Format::Vst3, true, "test.Daybreak"),
        ],
        vec![],
    );
    d.wait(480);
    assert!(d.get(SEARCH).focused);
    assert!(d.get(VST).selected);
    assert!(d.find("New track with Daybreak").is_some());

    // Pressing Return right away loads Daybreak without losing the selection.
    d.key(Key::Enter, Mods::NONE);
    let plugins = d.screen.state.studio.project().plugins();
    assert_eq!(plugins.len(), 1);
    assert_eq!(plugins[0].id, "test.Daybreak");
    assert!(!d.screen.state.studio.is_playing());

    // Caret in Search also survives scanning -> ready unchanged ("no|rth").
    let (mut d, rack) = desk(Project::default(), vec![], vec![]);
    rack.start_scan();
    d.click("Choose an instrument");
    d.letters("north");
    for _ in 0..3 {
        d.key(Key::Left, Mods::NONE);
    }
    rack.finish_scan(
        vec![plugin("Daybreak", Format::Vst3, true, "test.Daybreak")],
        vec![],
    );
    d.wait(480);
    assert!(d.get(SEARCH).focused);
    d.letters(" ");
    assert_eq!(d.get(SEARCH).value, "no rth");
}

#[test]
fn a_vanished_selection_never_substitutes_across_a_second_scan() {
    for first_scan_empty in [true, false] {
        let (mut d, rack) = desk(
            Project::default(),
            vec![plugin("One", Format::Vst3, true, "old")],
            vec![],
        );
        d.click("Choose an instrument");
        d.click("Plugins");
        d.click("One, North, VST3, Instrument");
        assert!(d.get("One, North, VST3, Instrument").focused);

        // Scan 1 removes "old" (either leaving an empty list or directly showing "new").
        let first = if first_scan_empty {
            vec![]
        } else {
            vec![plugin("One", Format::Vst3, true, "new")]
        };
        rack.finish_scan(first, vec![]);
        d.wait(480);
        assert!(d.get(SEARCH).focused);
        assert!(d.find("New track with One").is_none());
        d.key(Key::Enter, Mods::NONE);
        assert!(d.screen.state.studio.project().tracks.is_empty());

        // Scan 2 delivers a namesake (or more plugins): must still not substitute.
        rack.finish_scan(
            vec![
                plugin("One", Format::Vst3, true, "new"),
                plugin("Two", Format::Vst3, true, "two"),
            ],
            vec![],
        );
        d.wait(480);
        assert!(d.get(SEARCH).focused);
        assert!(d.find("New track with One").is_none());
        d.key(Key::Enter, Mods::NONE);
        assert!(d.screen.state.studio.project().tracks.is_empty());

        // Explicit navigation picks the replacement intentionally.
        d.key(Key::Down, Mods::NONE);
        d.key(Key::Enter, Mods::NONE);
        assert_eq!(d.screen.state.studio.project().plugins()[0].id, "new");
    }
}

#[test]
fn loading_a_device_does_not_rearm_auto_selection_on_a_later_scan() {
    let (mut d, rack) = desk(
        Project::default(),
        vec![plugin("Daybreak", Format::Vst3, true, "test.Daybreak")],
        vec![],
    );
    d.click("Choose an instrument");
    d.click("Plugins");
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().tracks.len(), 1);
    assert!(d.find("New track with Daybreak").is_none());

    // A later background scan updating the catalog leaves selection cleared.
    rack.finish_scan(
        vec![
            plugin("Ahead", Format::Vst3, true, "test.Ahead"),
            plugin("Daybreak", Format::Vst3, true, "test.Daybreak"),
        ],
        vec![],
    );
    d.wait(480);
    assert!(d.find("New track with Ahead").is_none());
    assert!(d.find("New track with Daybreak").is_none());
}

#[test]
fn choose_a_device_placeholder_returns_to_search_when_scan_populates_results() {
    let (mut d, rack) = desk(Project::default(), vec![], vec![]);
    rack.start_scan();
    d.click("Choose an instrument");
    d.click("Plugins");
    focus_button(&mut d, "Drop device on a new track");
    rack.finish_scan(
        vec![plugin("Daybreak", Format::Vst3, true, "test.Daybreak")],
        vec![],
    );
    d.wait(480);
    assert!(d.get(SEARCH).focused);
    assert!(d.get(VST).selected);
    d.key(Key::Enter, Mods::NONE);
    assert!(d.screen.state.studio.project().tracks.is_empty());
    d.key(Key::Down, Mods::NONE);
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().tracks.len(), 1);
}

#[test]
fn a_second_click_at_rescan_cannot_create_a_track_or_insert_an_effect() {
    for (compact, size) in [
        (true, (1064., 320.)),
        (false, (1064., 320.)),
        (true, (1250., 760.)),
        (false, (1250., 760.)),
    ] {
        let room = Rehearsal::default();
        let rack = Understudies::having(vec![], vec![]);
        let studio = Studio::new(jam(), Box::new(room.clone())).with(Box::new(rack.clone()));
        let mut d = Desk::around(studio, room, size);
        let song = d.screen.state.studio.project().clone();
        let label = if compact {
            d.click("Devices of Bass");
            d.click("New device");
            d.letters("north");
            "Find plugins again"
        } else {
            d.click(OPEN);
            d.click("Plugins");
            "Rescan plugins"
        };
        rack.hold_scans();
        let [x, y, width, height] = d.get(label).bounds;
        let (x, y) = (x + width / 2., y + height / 2.);
        d.click(label);
        d.wait(480);
        assert_eq!(rack.scans(), 1);

        let results = (0..205).map(|i| {
            plugin(
                &format!("Device {i:03}"),
                Format::Clap,
                false,
                &format!("id-{i}"),
            )
        });
        rack.finish_scan(results.collect(), vec![]);
        d.wait(480);
        for scans in [2, 3] {
            assert!(d.get(label).focused, "{label} at {size:?}");
            // Use the original point even after a short list fills or empties.
            d.screen.pointer_down(x, y);
            d.screen.pointer_up(x, y);
            d.screen.frame(0.);
            d.wait(480);
            assert_eq!(rack.scans(), scans, "compact chooser {compact}");
            assert_eq!(d.screen.state.studio.project(), &song);
            rack.finish_scan(vec![], vec![]);
            d.wait(480);
        }
    }
}

fn compact_with_fog() -> (Desk, Understudies) {
    let choices = vec![
        plugin("Fog One", Format::Vst3, false, "a"),
        plugin("Fog Two", Format::Vst3, false, "b"),
    ];
    let (mut d, rack) = desk(jam(), choices, vec![]);
    d.click("Devices of Bass");
    d.click("New device");
    d.letters("fog");
    assert_eq!(d.choices(), ["Fog One, North", "Fog Two, North"]);
    (d, rack)
}

fn compact_focus(d: &mut Desk, label: &str) {
    assert!(
        d.screen
            .accessibility_action_by_role("menuitemradio", label, Action::Focus, None)
            .unwrap_or(false)
    );
    d.screen.frame(0.);
    assert!(d.get(label).focused);
}

fn again(d: &mut Desk, rack: &Understudies, list: Vec<Listed>) {
    rack.next_scan(list);
    d.screen.state.act(studio::Command::FindPlugins);
    d.wait(480);
}

#[test]
fn compact_focus_follows_the_installation_as_a_scan_inserts_and_renames() {
    let (mut d, rack) = compact_with_fog();
    compact_focus(&mut d, "Fog One, North");
    again(
        &mut d,
        &rack,
        vec![
            plugin("Fog Ahead", Format::Vst3, false, "z"),
            plugin("Fog Two", Format::Vst3, false, "b"),
            plugin("Fog West", Format::Vst3, false, "a"),
        ],
    );
    assert!(d.get("Fog West, North").focused);
    d.key(Key::Enter, Mods::NONE);
    let song = d.screen.state.studio.project();
    assert_eq!(song.plugins()[0].id, "a");
    assert_eq!(song.plugins()[0].track, 1);
}

#[test]
fn compact_return_cannot_substitute_a_new_installation_under_the_same_name() {
    for focus in [None, Some("Fog One, North"), Some("Fog Two, North")] {
        let (mut d, rack) = compact_with_fog();
        if let Some(item) = focus {
            compact_focus(&mut d, item);
        }
        let before = d.screen.state.studio.project().clone();
        for _ in 0..2 {
            again(
                &mut d,
                &rack,
                vec![
                    plugin(
                        "Fog One",
                        Format::Vst3,
                        false,
                        if focus == Some("Fog Two, North") {
                            "a"
                        } else {
                            "different"
                        },
                    ),
                    plugin("Fog Two", Format::Clap, false, "b"),
                ],
            );
            d.key(Key::Enter, Mods::NONE);
            assert_eq!(d.screen.state.studio.project(), &before, "focus {focus:?}");
            assert!(d.get("Search").focused);
            d.get("Results changed · Choose a device");
        }
        d.letters(" two");
        assert!(d.find("Results changed · Choose a device").is_none());
        d.key(Key::Enter, Mods::NONE);
        let plugin = &d.screen.state.studio.project().plugins()[0];
        assert_eq!((plugin.id, plugin.format), ("b", Format::Clap));
    }
}

#[test]
fn a_different_effect_cannot_steal_return_when_the_first_still_exists() {
    let (mut d, rack) = compact_with_fog();
    let before = d.screen.state.studio.project().clone();
    again(
        &mut d,
        &rack,
        vec![
            plugin("Fog Ahead", Format::Vst3, false, "new"),
            plugin("Fog One", Format::Vst3, false, "a"),
        ],
    );
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project(), &before);
    d.click("Fog One, North");
    assert_eq!(d.screen.state.studio.project().plugins()[0].id, "a");
}

#[test]
fn compact_pointer_press_cannot_land_on_a_row_that_takes_its_place() {
    let (mut d, rack) = compact_with_fog();
    let before = d.screen.state.studio.project().clone();
    let [x, y, width, height] = d.get("Fog One, North").bounds;
    let (x, y) = (x + width / 2., y + height / 2.);
    d.screen.pointer_down(x, y);
    d.screen.frame(0.);
    again(
        &mut d,
        &rack,
        vec![plugin("Fog One", Format::Vst3, false, "b")],
    );
    d.screen.pointer_up(x, y);
    d.screen.frame(0.);
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn a_compact_result_can_be_chosen_with_the_arrow_keys_after_a_scan() {
    let (mut d, rack) = compact_with_fog();
    again(
        &mut d,
        &rack,
        vec![
            plugin("Fog Ahead", Format::Vst3, false, "new"),
            plugin("Fog One", Format::Vst3, false, "a"),
        ],
    );
    d.key(Key::Down, Mods::NONE);
    assert!(d.get("Fog Ahead, North").focused);
    d.key(Key::Down, Mods::NONE);
    assert!(d.get("Fog One, North").focused);
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().plugins()[0].id, "a");
}

#[test]
fn first_arrival_to_an_empty_compact_search_keeps_the_caret_and_accepts_return() {
    let (mut d, rack) = desk(jam(), vec![], vec![]);
    rack.hold_scans();
    d.screen.state.act(studio::Command::FindPlugins);
    d.click("Devices of Bass");
    d.click("New device");
    d.letters("fog");
    d.get("Finding plugins…");
    assert!(d.find("No matching devices").is_none());
    rack.finish_scan(vec![plugin("Fog One", Format::Vst3, false, "a")], vec![]);
    d.wait(480);
    assert!(d.get("Search").focused);
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().plugins()[0].id, "a");
}

#[test]
fn a_scan_cannot_turn_browse_into_add_under_return() {
    let (mut d, rack) = desk(jam(), vec![], vec![]);
    let song = d.screen.state.studio.project().clone();
    d.click("Devices of Bass");
    d.click(OPEN);
    d.click("Plugins");
    focus_button(&mut d, "Browse effects for Bass");
    for _ in 0..2 {
        again(
            &mut d,
            &rack,
            vec![plugin("Mist", Format::Clap, false, "mist")],
        );
        assert!(d.get(SEARCH).focused);
        d.key(Key::Enter, Mods::NONE);
        assert_eq!(d.screen.state.studio.project(), &song);
    }
    d.key(Key::Down, Mods::NONE);
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().plugins()[0].id, "mist");
}

#[test]
fn a_vanishing_maker_cannot_hand_return_to_rescan() {
    let (mut d, rack) = hosted(jam());
    let song = d.screen.state.studio.project().clone();
    d.click(OPEN);
    d.click("Plugins");
    focus_button(&mut d, "North devices");
    again(&mut d, &rack, vec![]);
    let scans = rack.scans();
    assert!(d.get(SEARCH).focused);
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(rack.scans(), scans);
    assert_eq!(d.screen.state.studio.project(), &song);
}

#[test]
fn a_scan_cancels_a_press_even_if_the_installation_survives_elsewhere() {
    let (mut d, rack) = compact_with_fog();
    let before = d.screen.state.studio.project().clone();
    let [x, y, width, height] = d.get("Fog One, North").bounds;
    let (x, y) = (x + width / 2., y + height / 2.);
    d.screen.pointer_down(x, y);
    d.screen.frame(0.);
    again(
        &mut d,
        &rack,
        vec![
            plugin("Fog Ahead", Format::Vst3, false, "z"),
            plugin("Fog West", Format::Vst3, false, "a"),
        ],
    );
    assert!(d.get("Fog West, North").bounds[1] > y);
    d.screen.pointer_up(x, y);
    d.screen.frame(0.);
    assert_eq!(d.screen.state.studio.project(), &before);
    d.click("Fog West, North");
    assert_eq!(d.screen.state.studio.project().plugins()[0].id, "a");
}
