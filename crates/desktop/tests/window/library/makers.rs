//! Makers have an identity separate from their spelling and format.
use crate::Desk;
use project::{Format, Project};
use rune::{Key, Mods};
use studio::{Command, Listed, Rehearsal, Studio, Understudies};

const SEARCH: &str = "Search devices";

fn vst(name: &str, vendor: &str, id: &str) -> Listed {
    Listed {
        name: name.into(),
        vendor: vendor.into(),
        id: id.into(),
        format: Format::Vst3,
        is_instrument: true,
    }
}

fn browse(list: Vec<Listed>) -> (Desk, Understudies) {
    let room = Rehearsal::default();
    let rack = Understudies::having(list, vec![]);
    let studio =
        Studio::new(Project::default(), Box::new(room.clone())).with(Box::new(rack.clone()));
    let mut desk = Desk::around(studio, room, (1250., 900.));
    desk.click("Choose an instrument");
    (desk, rack)
}

fn rescan(d: &mut Desk, rack: &Understudies, list: Vec<Listed>) {
    rack.next_scan(list);
    d.screen.state.act(Command::FindPlugins);
    d.wait(480);
}

#[test]
fn one_maker_gets_one_control_even_when_the_display_spellings_interleave() {
    let (mut d, _) = browse(vec![
        vst("A", "ACME", "a"),
        vst("C", " ACME ", "c"),
        vst("B", "acme", "b"),
        vst("D", "acme", "d"),
    ]);
    d.click("Plugins");
    let headings: Vec<_> = d
        .all()
        .into_iter()
        .filter(|(_, f)| f.role == "button")
        .map(|(name, _)| name)
        .filter(|name| name.to_lowercase() == "acme devices")
        .collect();
    assert_eq!(headings, ["ACME devices"]);
    d.click("ACME devices");
    for label in [
        "A, ACME, VST3, Instrument",
        "B, acme, VST3, Instrument",
        "C, ACME, VST3, Instrument",
        "D, acme, VST3, Instrument",
    ] {
        assert!(d.find(label).is_none(), "{label}");
    }
    d.click("ACME devices");
    d.click(SEARCH);
    for (label, key) in [
        ("A, ACME", Key::Down),
        ("B, acme", Key::Down),
        ("C, ACME", Key::Down),
        ("D, acme", Key::Down),
        ("A, ACME", Key::Home),
        ("D, acme", Key::End),
    ] {
        d.key(key, Mods::NONE);
        assert!(
            d.get(&format!("{label}, VST3, Instrument")).focused,
            "{label}"
        );
    }
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().plugins()[0].id, "d");
}

#[test]
fn reserved_names_do_not_share_controls_with_built_in_or_missing_makers() {
    let (mut d, _) = browse(vec![
        vst("Saw", "Built-in", "saw"),
        vst("Dust", " ", "dust"),
        vst("Many", "Unknown maker", "many"),
    ]);
    for label in [
        "Built-in devices",
        "Unknown maker devices",
        "Plugins by Built-in",
        "Plugins by Unknown maker",
    ] {
        assert_eq!(
            d.all().iter().filter(|(n, _)| n == label).count(),
            1,
            "{label}"
        );
    }
    d.click("Built-in devices");
    d.get("Saw, Built-in, VST3, Instrument");
    d.click("Unknown maker devices");
    assert!(d.find("Dust, Unknown maker, VST3, Instrument").is_none());
    d.get("Many, Unknown maker, VST3, Instrument");
    d.click("Plugins by Unknown maker");
    assert!(d.find("Many, Unknown maker, VST3, Instrument").is_none());
    d.click("Plugins by Built-in");
    assert!(d.find("Saw, Built-in, VST3, Instrument").is_none());
    d.click("Unknown maker devices");
    d.get("Dust, Unknown maker, VST3, Instrument");
}

#[test]
fn a_rescan_preserves_the_selected_installation_across_spelling_and_order_changes() {
    let selected = vst("Before", "NORTH", "same");
    let mut twin = selected.clone();
    twin.format = Format::Clap;
    let (mut d, rack) = browse(vec![selected, twin.clone()]);
    d.click("Plugins");
    d.click("Before, NORTH, VST3, Instrument");
    rescan(
        &mut d,
        &rack,
        vec![
            vst("Ahead", "A", "other"),
            vst("Renamed", " North ", "same"),
            twin,
        ],
    );
    assert!(d.get("Renamed, North, VST3, Instrument").focused);
    d.key(Key::Enter, Mods::NONE);
    let p = d.screen.state.studio.project().plugins();
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].format, Format::Vst3);
    assert_eq!(p[0].id, "same");
}

#[test]
fn a_vanished_plugin_never_redirects_return_to_its_namesake() {
    let (mut d, rack) = browse(vec![vst("One", "North", "old")]);
    d.click("Plugins");
    d.click("One, North, VST3, Instrument");
    rescan(&mut d, &rack, vec![vst("One", "North", "new")]);
    assert!(d.get(SEARCH).focused);
    assert!(d.find("New track with One").is_none());
    d.key(Key::Enter, Mods::NONE);
    assert!(d.screen.state.studio.project().tracks.is_empty());
    d.key(Key::Down, Mods::NONE);
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().plugins()[0].id, "new");
}

#[test]
fn a_fold_survives_a_rescan_and_a_new_query_reveals_the_matches() {
    let (mut d, rack) = browse(vec![vst("Mist", "North", "mist")]);
    d.click("Plugins");
    d.click("North devices");
    let mut clap = vst("Mist", "NORTH", "mist");
    clap.format = Format::Clap;
    rescan(&mut d, &rack, vec![clap, vst("Mist", "NORTH", "mist")]);
    assert!(d.find("Mist, NORTH, VST3, Instrument").is_none());
    assert!(d.find("Mist, NORTH, CLAP, Instrument").is_none());
    d.click(SEARCH);
    d.letters("north mist");
    d.get("Mist, NORTH, CLAP, Instrument");
    d.get("Mist, NORTH, VST3, Instrument");
    d.click("VST3");
    assert!(d.find("Mist, NORTH, CLAP, Instrument").is_none());
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(
        d.screen.state.studio.project().plugins()[0].format,
        Format::Vst3
    );
}

#[test]
fn pressing_a_result_before_a_rescan_cannot_load_a_new_installation() {
    let (mut d, rack) = browse(vec![vst("Mist", "North", "old")]);
    d.click("Plugins");
    let row = "Mist, North, VST3, Instrument";
    d.click(row);
    let [left, top, width, height] = d.get("New track with Mist").bounds;
    let (x, y) = (left + width / 2., top + height / 2.);
    d.screen.pointer_down(x, y);
    rescan(&mut d, &rack, vec![vst("Mist", "North", "another")]);
    d.screen.pointer_up(x, y);
    d.screen.frame(0.);
    assert!(d.screen.state.studio.project().tracks.is_empty());
    assert!(d.find("New track with Mist").is_none());
}

#[test]
fn a_folded_large_group_leaves_the_next_maker_reachable() {
    let mut list: Vec<_> = (0..230)
        .map(|i| {
            let maker = if i % 2 == 0 { "First" } else { "first " };
            vst(&format!("Device {i:03}"), maker, &format!("first.{i}"))
        })
        .collect();
    list.push(vst("Last", "West", "west"));
    let (mut d, _) = browse(list);
    d.click("Plugins");
    assert!(d.find("Last, West, VST3, Instrument").is_none());
    d.click("First devices");
    d.get("West devices");
    d.click(SEARCH);
    d.key(Key::Down, Mods::NONE);
    assert!(d.get("Last, West, VST3, Instrument").focused);
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().plugins()[0].id, "west");
    assert!(!d.get(SEARCH).focused);
    assert!(d.get("Last 1").focused);
}

#[test]
fn a_result_reached_with_tab_follows_its_plugin_or_gives_way_to_search() {
    let list = || vec![vst("Mist", "North", "mist"), vst("Zap", "South", "zap")];
    for survives in [true, false] {
        let (mut d, rack) = browse(list());
        d.click("Plugins");
        d.click("Mist, North, VST3, Instrument");
        // The heading of South comes first.
        d.key(Key::Tab, Mods::NONE);
        assert!(d.get("South devices").focused);
        d.get("New track with Mist");
        d.key(Key::Tab, Mods::NONE);
        assert!(d.get("Zap, South, VST3, Instrument").focused);
        d.get("New track with Zap");
        let mut next = vec![vst("Ahead", "A", "ahead"), vst("Mist", "North", "mist")];
        if survives {
            next.push(vst("Zap 2", "SOUTH", "zap"));
        }
        rescan(&mut d, &rack, next);
        if survives {
            assert!(d.get("Zap 2, SOUTH, VST3, Instrument").focused);
        } else {
            assert!(d.get(SEARCH).focused);
        }
        d.key(Key::Enter, Mods::NONE);
        let loaded = d.screen.state.studio.project().plugins();
        let ids: Vec<_> = loaded.iter().map(|p| p.id.to_string()).collect();
        assert_eq!(ids.join(" "), if survives { "zap" } else { "" });
    }
}

#[test]
fn focus_follows_the_second_of_identical_results_even_when_it_becomes_the_third() {
    let voice = |id| vst("Keys", "North", id);
    let (mut d, rack) = browse(vec![voice("b"), voice("c")]);
    d.click("Plugins");
    d.click("Keys, North, VST3, Instrument, 1");
    d.key(Key::Tab, Mods::NONE);
    let second = d.get("Keys, North, VST3, Instrument, 2");
    assert!(second.focused && second.selected);
    rescan(&mut d, &rack, vec![voice("a"), voice("b"), voice("c")]);
    let third = d.get("Keys, North, VST3, Instrument, 3");
    assert!(third.focused && third.selected);
    assert!(d.screen.state.studio.project().tracks.is_empty());
    d.key(Key::Enter, Mods::NONE);
    let installed = d.screen.state.studio.project().plugins();
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].id, "c");
}
