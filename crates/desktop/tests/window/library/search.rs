//! One query from the compact chooser through the full browser.

use super::{
    Desk, EFFECT, Format, GivenUp, Key, Listed, Mods, OPEN, Rehearsal, SEARCH, Studio,
    Understudies, VST, instruments, jam,
};

const BROWSE: &str = "Browse instruments and effects";

fn effect(name: &str, vendor: &str, format: Format, id: &str) -> Listed {
    Listed {
        name: name.into(),
        vendor: vendor.into(),
        format,
        id: id.into(),
        is_instrument: false,
    }
}

fn desk(plugins: Vec<Listed>, failed: Vec<GivenUp>) -> Desk {
    let room = Rehearsal::default();
    let rack = Understudies::having(plugins, failed);
    let studio = Studio::new(jam(), Box::new(room.clone())).with(Box::new(rack));
    Desk::around(studio, room, (1250., 760.))
}

fn add(d: &mut Desk) {
    d.click("Devices of Bass");
    d.click("New device");
}

#[test]
fn browse_keeps_the_effect_destination_through_return_and_undo() {
    let mut d = instruments(jam());
    let before = d.screen.state.studio.project().clone();
    add(&mut d);
    d.letters("north");
    assert_eq!(d.choices(), ["Mist, North"]);
    d.click(BROWSE);
    assert_eq!(d.get(SEARCH).value, "north");
    assert!(d.get(SEARCH).focused);
    assert!(d.get("Audio effects").checked);
    assert!(d.get(EFFECT).selected);
    assert!(d.find(VST).is_none());
    d.key(Key::Enter, Mods::NONE);
    let project = d.screen.state.studio.project();
    assert_eq!(project.tracks.len(), 2);
    assert_eq!(project.plugins()[0].track, 1);
    assert_eq!(project.plugins()[0].id, "test.Mist");
    assert_eq!(project.clips, before.clips);
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn browse_from_change_instrument_keeps_the_replacement_explicit() {
    let mut d = instruments(jam());
    let before = d.screen.state.studio.project().clone();
    d.click("Devices of Bass");
    d.click("Change Bass 1");
    d.letters("vst3 north day inst");
    assert_eq!(d.choices(), ["Daybreak, North, VST3"]);
    d.click(BROWSE);
    assert!(d.get("Instruments").checked);
    assert!(d.get(VST).selected);
    d.key(Key::Enter, Mods::NONE);
    let p = d.screen.state.studio.project();
    assert_eq!(p.tracks.len(), 2);
    let plugin = &p.plugins()[0];
    assert_eq!(
        (plugin.track, plugin.device, plugin.format),
        (1, 0, Format::Vst3)
    );
    assert_eq!(p.clips, before.clips);
    d.click("Undo");
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn a_literal_name_survives_more_than_two_hundred_matches_on_the_format_alone() {
    let mut plugins: Vec<_> = (0..205)
        .map(|i| {
            let name = format!("Alpha {i:03}");
            effect(&name, "Aardvark", Format::Clap, &name)
        })
        .collect();
    plugins.push(effect("HandClap", "West", Format::Vst3, "literal"));
    let mut d = desk(plugins, vec![]);
    add(&mut d);
    d.letters("clap");
    let choices = d.choices();
    assert_eq!(choices.len(), 200);
    assert_eq!(choices[0], "HandClap, West");
    d.click(BROWSE);
    assert!(d.get("HandClap, West, VST3, Audio effect").selected);
    d.get("6 more · Refine search");
    d.click("CLAP");
    assert!(d.find("HandClap, West, VST3, Audio effect").is_none());
    assert!(d.get("Alpha 000, Aardvark, CLAP, Audio effect").selected);
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().plugins()[0].id, "Alpha 000");
}

#[test]
fn short_searches_match_real_names_before_role_words_or_aliases() {
    for (term, label, short) in [
        ("ec", super::ECHO, "Echo"),
        ("at", "Gate, Built-in, Audio effect", "Gate"),
    ] {
        let mut d = instruments(jam());
        add(&mut d);
        d.letters(term);
        assert_eq!(d.choices(), [short]);
        d.click(BROWSE);
        assert!(d.get(label).selected);
        assert!(d.find(super::DRIVE).is_none());
        assert!(d.find(EFFECT).is_none());
    }
}

#[test]
fn an_unknown_maker_cannot_be_mistaken_for_a_builtin_or_a_namesake() {
    let list = vec![
        effect("Drive", "  ", Format::Vst3, "blank"),
        effect("Drive", "Unknown maker", Format::Vst3, "real"),
    ];
    let mut d = desk(list, vec![]);
    add(&mut d);
    d.letters("unknown");
    let choices = d.choices();
    assert_eq!(choices.len(), 2);
    assert!(choices.contains(&"Drive, Unknown maker".into()));
    assert!(choices.contains(&"Drive, Plugins by Unknown maker".into()));
    d.click(BROWSE);
    assert!(d.find(super::DRIVE).is_none());
    d.get("Unknown maker devices");
    d.get("Plugins by Unknown maker");
    d.click("Plugins by Unknown maker");
    d.get("Drive, Unknown maker, VST3, Audio effect, 1");
}

#[test]
fn the_same_maker_with_extra_spaces_keeps_both_formats_and_numbers_namesakes() {
    let list = vec![
        effect("Room", " North  Works ", Format::Clap, "a"),
        effect("Room", "NORTH Works", Format::Vst3, "b"),
        effect("Room", "North Works", Format::Vst3, "c"),
    ];
    let mut d = desk(list, vec![]);
    add(&mut d);
    d.letters("room north works");
    let choices = d.choices();
    assert_eq!(
        choices,
        [
            "Room, North Works, CLAP",
            "Room, NORTH Works, VST3",
            "Room, North Works, VST3, 2"
        ]
    );
    d.click(BROWSE);
    d.get("North Works devices");
    assert!(d.find("North  Works devices").is_none());
    d.get("Room, NORTH Works, VST3, Audio effect, 1");
    d.click("Room, North Works, VST3, Audio effect, 2");
    d.key(Key::Enter, Mods::NONE);
    assert_eq!(d.screen.state.studio.project().plugins()[0].id, "c");
}

#[test]
fn a_folder_timeout_is_visible_under_its_own_format() {
    for (which, other) in [("VST3", "CLAP"), ("CLAP", "VST3")] {
        let mut d = desk(
            vec![],
            vec![GivenUp {
                name: which.into(),
                why: "it stopped responding".into(),
            }],
        );
        d.click(OPEN);
        d.click(which);
        d.get("Could not load");
        let label = format!("{which}, it stopped responding");
        d.get(&label);
        assert!(d.find("No matching devices").is_none());
        d.click(other);
        assert!(d.find(&label).is_none());
        d.get("No matching devices");
    }
}

#[test]
fn a_rehearsal_does_not_blame_its_missing_host_for_an_empty_builtin_search() {
    let mut d = Desk::new();
    d.click(OPEN);
    d.click("Built-in");
    d.letters("zzz");
    d.get("No matching devices");
    assert!(d.find("No plugin host in this rehearsal").is_none());
    assert!(d.find("Rescan plugins").is_none());
}

#[test]
fn a_format_hint_can_coexist_with_a_literal_name_and_a_scan_failure() {
    let list = vec![effect("Aural", "Echo House", Format::Vst3, "a")];
    let mut d = desk(
        list,
        vec![GivenUp {
            name: "Missing.vst3".into(),
            why: "Failed because it moved".into(),
        }],
    );
    add(&mut d);
    d.letters("au");
    assert_eq!(d.choices(), ["Aural, Echo House"]);
    let hint = "Supported formats · VST3 and CLAP";
    d.get(hint);
    d.click(BROWSE);
    d.get(hint);
    assert!(d.get("Aural, Echo House, VST3, Audio effect").selected);
    assert!(d.find(super::ECHO).is_none());
}

#[test]
fn reasons_and_roles_work_in_both_searches() {
    for (term, name) in [
        ("start", "Absent.vst3, Could not start"),
        ("native audio echo", "Echo"),
    ] {
        let mut d = instruments(jam());
        add(&mut d);
        d.letters(term);
        if name == "Echo" {
            assert_eq!(d.choices(), ["Echo"]);
        } else {
            d.get(name);
        }
        d.click(BROWSE);
        if name == "Echo" {
            assert!(d.get(super::ECHO).selected);
        } else {
            d.get(name);
        }
    }
}

#[test]
fn the_two_editions_keep_their_format_and_destination_after_reopen() {
    let (mut d, _) = super::hosted(super::Project::default());
    d.click("Choose an instrument");
    d.letters("north day vst3 inst");
    assert!(d.get(VST).selected);
    d.key(Key::Enter, Mods::NONE);
    d.click("New device");
    d.letters("north clap fx");
    assert_eq!(d.choices(), ["Mist, North"]);
    d.click(BROWSE);
    assert!(d.get(EFFECT).selected);
    d.key(Key::Enter, Mods::NONE);
    let song = d.screen.state.studio.project();
    let saved = song.to_text();
    let (mut again, rack) = super::hosted(super::Project::from_text(&saved).expect("song"));
    let p = again.screen.state.studio.project();
    assert_eq!(p.tracks.len(), 1);
    let devices: Vec<_> = p
        .plugins()
        .into_iter()
        .map(|p| (p.track, p.device, p.format, p.id))
        .collect();
    assert_eq!(
        devices,
        [
            (0, 0, Format::Vst3, "test.Daybreak"),
            (0, 1, Format::Clap, "test.Mist")
        ]
    );
    again.click("Devices of Daybreak");
    again.click("Open Daybreak 1");
    again.click("Open Mist 2");
    assert_eq!(rack.shown(), ["Daybreak, Daybreak", "Daybreak, Mist"]);
    assert!(!again.screen.state.studio.is_playing());
}

#[test]
fn a_typed_role_can_narrow_both_lists_without_flooding_short_name_queries() {
    let mut d = desk(
        vec![
            effect("Handbuilt", "North", Format::Vst3, "a"),
            effect("Ring", "House", Format::Clap, "b"),
        ],
        vec![],
    );
    add(&mut d);
    d.letters("built in");
    assert_eq!(
        d.choices(),
        ["Drive", "Gate", "Echo", "Ducker", "Soft clipper"]
    );
    d.click(BROWSE);
    d.get(super::ECHO);
    assert!(d.find("Handbuilt, North, VST3, Audio effect").is_none());
    d.click("Clear device search");
    d.letters("in");
    assert!(d.get("Ring, House, CLAP, Audio effect").selected);
    assert!(d.find(super::ECHO).is_none());
}

#[test]
fn a_role_or_format_filter_cannot_redirect_an_explicit_replacement() {
    let mut d = instruments(jam());
    d.click("Devices of Bass");
    d.click("Change Bass 1");
    d.letters("north");
    d.click(BROWSE);
    d.click("Instruments");
    d.click("VST3");
    assert!(d.get(VST).selected);
    d.key(Key::Enter, Mods::NONE);
    let song = d.screen.state.studio.project();
    assert_eq!(song.tracks.len(), 2);
    assert_eq!(song.plugins()[0].track, 1);
    assert_eq!(song.plugins()[0].format, Format::Vst3);
}

#[test]
fn the_compact_field_and_the_browser_take_the_same_amount_of_text() {
    let mut d = instruments(jam());
    add(&mut d);
    d.letter(&"ä".repeat(125));
    assert_eq!(d.get("Search").value, "ä".repeat(120));
    d.get("No matching devices");
    d.click(BROWSE);
    assert_eq!(d.get(SEARCH).value, "ä".repeat(120));
    d.letter("z");
    assert_eq!(d.get(SEARCH).value, "ä".repeat(120));
}

#[test]
fn a_compact_rehearsal_explains_why_it_cannot_scan() {
    let mut d = Desk::new();
    add(&mut d);
    d.letters("vst3");
    d.get("No plugin host in this rehearsal");
    assert!(d.find("Find plugins again").is_none());
    d.click(BROWSE);
    d.get("No plugin host in this rehearsal");
    assert!(d.find("Rescan plugins").is_none());
}

#[test]
fn plural_plug_ins_finds_effects_and_instruments_in_both_searches() {
    let mut d = instruments(jam());
    add(&mut d);
    d.letters("plug ins");
    assert_eq!(d.choices(), ["Mist, North"]);
    d.click(BROWSE);
    d.get(EFFECT);
    d.click("All");
    d.get(EFFECT);
    d.get(VST);
}

#[test]
fn spaced_type_words_also_find_a_literal_name() {
    let mut d = desk(
        vec![effect("Built In Reverb", "North", Format::Clap, "rev")],
        vec![],
    );
    add(&mut d);
    d.letters("built in");
    assert_eq!(
        d.choices().first().map(String::as_str),
        Some("Built In Reverb, North")
    );
    d.click(BROWSE);
    assert!(d.get("Built In Reverb, North, CLAP, Audio effect").selected);
    d.get(super::ECHO);
}

#[test]
fn compact_add_reveals_the_inserted_card_beside_the_open_browser() {
    let mut d = instruments(jam());
    d.click(OPEN);
    add(&mut d);
    d.letters("mist");
    d.key(Key::Enter, Mods::NONE);
    d.wait(480);
    let [left, _, viewport, _] = d.get("Bass chain").bounds;
    let card = d.get("Mist 7");
    assert!(card.focused);
    let [x, _, width, _] = card.bounds;
    assert!(
        x >= left && x + width <= left + viewport,
        "{x} {width} in {left} {viewport}"
    );
}

#[test]
fn compact_replacement_focuses_the_new_instrument() {
    let mut d = instruments(jam());
    d.click("Devices of Bass");
    d.click("Change Bass 1");
    d.letters("day vst3");
    d.key(Key::Enter, Mods::NONE);
    d.wait(480);
    assert!(d.get("Daybreak 1").focused);
}
