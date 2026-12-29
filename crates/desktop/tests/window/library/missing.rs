//! Getting back to the right device matters even when it has no file.
use super::{
    Desk, Format, GivenUp, Key, Listed, Mods, OPEN, Project, Rehearsal, SEARCH, Studio,
    Understudies, jam,
};
use project::Device;
use rune::a11y::Action;
use studio::Condition;

const INST: &str = "Scan details for Ghost 1";
const EFFECT: &str = "Scan details for Ghost 2";
const SCAN: &str = "Rescan plugins";
const BACK: &str = "Back to Ghost 1";

fn song() -> Project {
    let mut p = jam();
    let mut ghost = Device::plugin(Format::Vst3, "same", "Ghost", true);
    ghost.settings.insert("state".into(), "AQID".into());
    p.tracks[1].devices = vec![ghost, Device::plugin(Format::Clap, "same", "Ghost", false)];
    Project::from_text(&p.to_text()).expect("the saved song should reopen")
}

fn listed(format: Format, id: &str) -> Listed {
    Listed {
        name: "Ghost".into(),
        vendor: "North".into(),
        format,
        id: id.into(),
        is_instrument: format == Format::Vst3,
    }
}

fn failure(name: &str) -> GivenUp {
    GivenUp {
        name: name.into(),
        why: "Timed out".into(),
    }
}

fn playroom() -> (Desk, Understudies) {
    let room = Rehearsal::default();
    let list = vec![listed(Format::Vst3, "same"), listed(Format::Clap, "same")];
    let rack = Understudies::having(list, vec![]);
    for format in [Format::Vst3, Format::Clap] {
        rack.set(format, "Ghost", &Condition::Missing);
    }
    rack.finish_scan(
        vec![listed(Format::Vst3, "else")],
        vec![
            failure("Keys.VST3"),
            failure("Keys.clap"),
            failure("Offline folder"),
        ],
    );
    let studio = Studio::new(song(), Box::new(room.clone())).with(Box::new(rack.clone()));
    let mut d = Desk::around(studio, room, (1_250., 760.));
    d.click("Devices of Bass");
    (d, rack)
}

fn focus(d: &mut Desk, label: &str) {
    assert!(
        d.screen
            .accessibility_action_by_role("button", label, Action::Focus, None)
            .unwrap_or(false)
    );
    d.screen.frame(0.);
    assert!(d.get(label).focused);
}

#[test]
fn scan_failures_are_scoped_to_the_format_and_do_not_identify_the_file() {
    let (mut d, rack) = playroom();
    let song = d.screen.state.studio.project().clone();
    let before = d.screen.state.studio.undo_step();
    d.click(OPEN);
    d.letters("ghost");
    d.click(INST);
    d.get("VST3 scan details");
    d.get("Bass · Instrument");
    d.get("No matching installation");
    d.get("VST3 files that failed");
    d.get("Keys.VST3, Timed out");
    d.get("Other scan failures");
    d.get("Offline folder, Timed out");
    assert!(d.find("Keys.clap, Timed out").is_none());
    assert!(d.find("New track with Ghost").is_none());
    assert!(d.find("Drop device on a new track").is_none());
    assert!(d.get(BACK).focused);
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get("Ghost 1").focused);
    assert_eq!(d.get(SEARCH).value, "ghost");
    focus(&mut d, EFFECT);
    d.key(Key::Enter, Mods::NONE);
    d.get("CLAP scan details");
    d.get("Bass · Audio effect");
    d.get("CLAP files that failed");
    d.get("Keys.clap, Timed out");
    assert!(d.find("Keys.VST3, Timed out").is_none());
    d.click("Back to Ghost 2");
    assert!(d.get("Ghost 2").focused);
    assert_eq!(d.screen.state.studio.project(), &song);
    assert_eq!(d.screen.state.studio.undo_step(), before);
    assert_eq!(rack.scans(), 0);
    assert_eq!(rack.shown(), Vec::<String>::new());
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn a_retry_and_a_scan_finishing_keep_return_away_from_the_song() {
    let (mut d, rack) = playroom();
    let song = d.screen.state.studio.project().clone();
    d.click(INST);
    rack.hold_scans();
    focus(&mut d, SCAN);
    for attempt in 1..=2 {
        d.key(Key::Enter, Mods::NONE);
        d.wait(480);
        d.get("Finding plugins…");
        assert!(d.get(SCAN).focused && d.get(SCAN).disabled);
        d.key(Key::Enter, Mods::NONE);
        assert_eq!(rack.scans(), attempt);
        if attempt == 1 {
            rack.finish_scan(vec![listed(Format::Clap, "same")], vec![]);
            d.wait(480);
            d.get("No matching installation");
            assert!(d.find("Keys.VST3, Timed out").is_none());
        } else {
            rack.finish_scan(vec![listed(Format::Vst3, "same")], vec![]);
            rack.set(Format::Vst3, "Ghost", &Condition::Running);
            d.wait(480);
            d.get("Found in catalog");
            assert!(d.find(INST).is_none());
        }
        assert!(d.get(SCAN).focused && !d.get(SCAN).disabled);
        assert_eq!(d.screen.state.studio.project(), &song);
    }
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get("Ghost 1").focused);
    assert!(d.find(SEARCH).is_none());
    assert_eq!(rack.shown(), Vec::<String>::new());
}

#[test]
fn a_missing_plugin_in_a_rehearsal_offers_no_scan() {
    let mut d = Desk::with(song(), (1100., 640.));
    d.click("Devices of Bass");
    d.click(INST);
    d.get("No plugin host in this rehearsal");
    assert!(d.find(SCAN).is_none());
    assert!(d.find("No matching installation").is_none());
    d.key(Key::Enter, Mods::NONE);
    assert!(d.get("Ghost 1").focused);
}

#[test]
fn changing_chain_retires_scan_details_without_moving_the_new_focus_back() {
    let (mut d, rack) = playroom();
    d.click(INST);
    d.click("Devices of Drums");
    assert!(d.find(BACK).is_none());
    assert!(d.find("VST3 scan details").is_none());
    assert!(d.find(SEARCH).is_none());
    d.click("Devices of Bass");
    assert!(d.find(BACK).is_none());
    assert_eq!(rack.scans(), 0);
}

#[test]
fn undo_retires_the_report_without_removing_the_original_state() {
    let (mut d, rack) = playroom();
    let before = d.screen.state.studio.project().to_text();
    d.click("New device");
    d.letters("drive");
    d.key(Key::Enter, Mods::NONE);
    d.wait(480);
    d.get("Drive 3");
    d.click(INST);
    d.click("Undo");
    d.wait(480);
    assert!(d.find("VST3 scan details").is_none());
    assert!(d.find("Drive 3").is_none());
    d.get(INST);
    assert_eq!(d.screen.state.studio.project().to_text(), before);
    assert_eq!(rack.scans(), 0);
}

#[test]
fn find_returns_to_the_previous_search_and_never_starts_a_scan() {
    let (mut d, rack) = playroom();
    d.click(OPEN);
    d.letters("ghost");
    d.click(EFFECT);
    assert!(d.find(SEARCH).is_none());
    d.key(
        Key::Command('f'),
        Mods {
            cmd: true,
            ..Mods::NONE
        },
    );
    assert!(d.get(SEARCH).focused);
    assert_eq!(d.get(SEARCH).value, "ghost");
    assert!(d.find("CLAP scan details").is_none());
    assert_eq!(rack.scans(), 0);
}

#[test]
fn a_scan_returning_while_its_button_has_focus_leaves_a_safe_destination() {
    let (mut d, rack) = playroom();
    let song = d.screen.state.studio.project().clone();
    focus(&mut d, INST);
    rack.finish_scan(vec![listed(Format::Vst3, "same")], vec![]);
    rack.set(Format::Vst3, "Ghost", &Condition::Running);
    d.wait(480);
    assert!(d.find(INST).is_none());
    assert!(d.get("Ghost 1").focused);
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(rack.shown(), Vec::<String>::new());
    assert_eq!(d.screen.state.studio.project(), &song);
}

#[test]
fn the_scan_stays_reachable_in_a_crowded_small_window() {
    let mut p = desktop::crowd();
    p.tracks[1].devices = song().tracks[1].devices.clone();
    let room = Rehearsal::default();
    let rack = Understudies::having(vec![listed(Format::Vst3, "same")], vec![]);
    rack.set(Format::Vst3, "Ghost", &Condition::Missing);
    let studio = Studio::new(p, Box::new(room.clone())).with(Box::new(rack.clone()));
    let mut d = Desk::around(studio, room, (900., 400.));
    d.click("Devices of Snare 1");
    d.click(INST);
    for name in [
        BACK,
        "Snare 1 · Instrument",
        SCAN,
        "VST3 scan details",
        INST,
    ] {
        let [x, y, width, height] = d.get(name).bounds;
        assert!(x >= 0. && width > 0. && x + width <= 900., "{name}");
        assert!(y >= 0. && height > 0. && y + height <= 400., "{name}");
    }
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get("Ghost 1").focused);
}

#[test]
fn the_keyboard_can_read_past_the_first_page_of_scan_failures() {
    let (mut d, rack) = playroom();
    let failures = (0..50)
        .map(|i| failure(&format!("File {i}.vst3")))
        .collect();
    rack.finish_scan(vec![], failures);
    d.wait(480);
    d.click(INST);
    d.get("File 49.vst3, Timed out");
    let top = |d: &Desk| {
        d.screen
            .scroll_offset_f64("scan-files")
            .expect("scan report")
            .1
    };
    assert_eq!(top(&d), 0.);
    d.key(Key::Tab, Mods::NONE);
    assert!(d.get("Plugin scan results").focused);
    d.key(Key::Down, Mods::NONE);
    let step = top(&d);
    assert!(step > 0.);
    d.key(Key::Up, Mods::NONE);
    assert_eq!(top(&d), 0.);
    d.key(Key::PageDown, Mods::NONE);
    d.wait(480);
    let page = top(&d);
    assert!(page > step);
    d.key(Key::End, Mods::NONE);
    let last = top(&d);
    assert!(last > page);
    d.key(Key::PageUp, Mods::NONE);
    assert!(top(&d) < last);
    d.key(Key::Home, Mods::NONE);
    d.wait(480);
    assert_eq!(top(&d), 0.);
    d.key(Key::Escape, Mods::NONE);
    assert!(d.get("Ghost 1").focused);
    assert_eq!(rack.scans(), 0);
}

#[test]
fn undo_from_the_report_returns_to_the_device_after_a_chain_edit() {
    for previously_open in [false, true] {
        for control in [BACK, SCAN, "Plugin scan results"] {
            let (mut d, rack) = playroom();
            d.click("New device");
            d.letters("drive");
            d.key(Key::Enter, Mods::NONE);
            d.wait(480);
            d.get("Drive 3");
            if previously_open {
                d.click(OPEN);
                d.letters("ghost");
            }
            d.click(INST);
            match control {
                SCAN => focus(&mut d, SCAN),
                BACK => {}
                _ => d.key(Key::Tab, Mods::NONE),
            }
            assert!(d.get(control).focused);
            d.key(Key::Command('z'), Mods::CMD);
            d.wait(480);
            assert!(d.find(BACK).is_none());
            assert!(d.find("Drive 3").is_none());
            if previously_open {
                assert_eq!(d.get(SEARCH).value, "ghost");
            } else {
                assert!(d.find(SEARCH).is_none());
            }
            assert!(d.get("Ghost 1").focused);
            assert_eq!(rack.scans(), 0);
            assert_eq!(rack.shown(), Vec::<String>::new());
        }
    }
}

#[test]
fn deleting_the_focused_scan_button_cannot_pass_return_to_its_neighbour() {
    for report in [false, true] {
        let (mut d, rack) = playroom();
        d.screen
            .state
            .act(studio::Command::Edit(project::Edit::Chain {
                track: 1,
                change: project::Chain::Remove(1),
            }));
        d.wait(480);
        d.key(Key::Command('z'), Mods::CMD);
        d.wait(480);
        if report {
            d.click(EFFECT);
        } else {
            focus(&mut d, EFFECT);
        }
        d.key(
            Key::Command('z'),
            Mods {
                cmd: true,
                shift: true,
                ..Mods::NONE
            },
        );
        d.wait(480);
        assert!(d.find(EFFECT).is_none());
        assert!(d.get(OPEN).focused);
        assert_eq!(rack.scans(), 0);
    }
}

#[test]
fn an_effect_cannot_stand_in_for_the_missing_instrument() {
    let (mut d, rack) = playroom();
    d.click(INST);
    let mut wrong = listed(Format::Vst3, "same");
    wrong.is_instrument = false;
    rack.finish_scan(vec![wrong], vec![]);
    d.wait(480);
    d.get("No matching installation");
    assert!(d.find("Found in catalog").is_none());
    assert!(d.get(BACK).focused);
    assert_eq!(rack.shown(), Vec::<String>::new());
}

#[test]
fn finding_a_file_and_starting_its_plugin_are_separate_results() {
    let (mut d, rack) = playroom();
    d.click(INST);
    rack.finish_scan(vec![listed(Format::Vst3, "same")], vec![]);
    rack.set(Format::Vst3, "Ghost", &Condition::Stopped("Crashed".into()));
    d.wait(480);
    d.get("Found in catalog");
    d.get("Plugin stopped. Crashed");
    d.get("Start Ghost 1 again");
    assert!(d.get(BACK).focused);
    assert_eq!(rack.shown(), Vec::<String>::new());
}
