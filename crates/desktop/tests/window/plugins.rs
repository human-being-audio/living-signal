//! Plugins that are looked for, chosen, opened and that fail.

mod return_key;

use desktop::jam;
use project::Format;
use rune::{Key, Mods};
use studio::{Condition, Listed, Rehearsal, Studio, Understudies};

use crate::Desk;

mod returned;

/// A window on the jam, with some plugins that stand in for real ones.
fn plugged() -> (Desk, Understudies) {
    let plugins = [
        ("Echo", false),
        ("Silk", false),
        ("Silver Room", false),
        ("Voice", true),
    ];
    let rack = Understudies::of(&plugins, &[("Broken", "it crashed")]);
    (racked(&rack), rack)
}

/// A window on the jam with these plugins.
fn racked(rack: &Understudies) -> Desk {
    let room = Rehearsal::default();
    let studio = Studio::new(jam(), Box::new(room.clone())).with(Box::new(rack.clone()));
    Desk::around(studio, room, (1_200.0, 600.0))
}

#[test]
fn a_plugin_is_found_by_typing_and_put_on_a_track() {
    let (mut desk, rack) = plugged();
    desk.click("Devices of Drums");
    desk.click("New device");
    let all = [
        "Drive",
        "Gate",
        "Echo",
        "Ducker",
        "Soft clipper",
        "Echo, Tests",
        "Silk, Tests",
        "Silver Room, Tests",
    ];
    assert_eq!(desk.choices(), all, "an instrument is no effect");
    desk.letters("test sil");
    assert_eq!(desk.choices(), ["Silk, Tests", "Silver Room, Tests"]);
    desk.letter("v");
    assert_eq!(desk.choices(), ["Silver Room, Tests"]);
    desk.key(Key::Enter, Mods::default());
    assert_eq!(desk.choices(), [""; 0], "it has been chosen");
    assert_eq!(desk.get("Devices of Drums").value, "Kick, Silver Room");
    assert!(!desk.screen.state.studio.is_playing(), "a space is a space");

    desk.click("Change Kick 1");
    desk.click("Voice, Tests");
    assert_eq!(desk.get("Devices of Drums").value, "Voice, Silver Room");
    desk.click("Change Voice 1");
    assert!(desk.get("Voice, Tests").checked);
    desk.key(Key::Escape, Mods::default());
    assert_eq!(desk.choices(), [""; 0]);
    drop(rack);
}

/// A plugin that is an effect. Its ID is another one in each format, as usual.
fn effect(format: Format, name: &str, vendor: &str) -> Listed {
    Listed {
        format,
        id: format!("{format:?} {name} {vendor}"),
        name: name.into(),
        vendor: vendor.into(),
        is_instrument: false,
    }
}

/// The formats of the plugins on the drums, in order.
fn formats(desk: &Desk) -> Vec<Format> {
    let plugins = desk.screen.state.studio.project().plugins().into_iter();
    let drums = plugins.filter(|plugin| plugin.track == 0);
    drums.map(|plugin| plugin.format).collect()
}

#[test]
fn a_plugin_says_its_format_only_if_it_is_there_in_both() {
    let (clap, vst3) = (Format::Clap, Format::Vst3);
    let mut listed = vec![
        effect(vst3, "Pro-Q 4", "FabFilter"),
        effect(clap, "Room", "Someone"),
        effect(clap, "Pro-Q 4", "FabFilter"),
        effect(vst3, "Room", "Someone Else"),
        effect(vst3, "Alone", "FabFilter"),
        effect(clap, "Nameless", ""),
        effect(vst3, "Nameless", ""),
        // Makers don't always write themselves the same.
        effect(clap, "Zebra", "u-he"),
        effect(vst3, "Zebra", "U-he"),
    ];
    // This one is in the other list, so it is no reason to say more here.
    listed.push(Listed {
        is_instrument: true,
        ..effect(clap, "Alone", "FabFilter")
    });
    let mut desk = racked(&Understudies::having(listed, vec![]));
    desk.click("Devices of Drums");
    desk.click("New device");
    let all = [
        "Drive",
        "Gate",
        "Echo",
        "Ducker",
        "Soft clipper",
        "Alone, FabFilter",
        "Nameless, Unknown maker, CLAP",
        "Nameless, Unknown maker, VST3",
        "Pro-Q 4, FabFilter, CLAP",
        "Pro-Q 4, FabFilter, VST3",
        "Room, Someone",
        "Room, Someone Else",
        "Zebra, u-he, CLAP",
        "Zebra, U-he, VST3",
    ];
    assert_eq!(desk.choices(), all);
    let shown = |desk: &Desk, words: &str| desk.find(words).is_some();
    assert!(shown(&desk, "FabFilter VST3") && shown(&desk, "FabFilter CLAP"));

    desk.letters("pro-q vst3");
    assert_eq!(
        desk.choices(),
        ["Pro-Q 4, FabFilter, VST3"],
        "it is called the same, however few are left"
    );
    desk.key(Key::Enter, Mods::default());
    assert_eq!(formats(&desk), [vst3]);
    desk.click("New device");
    desk.letters("CLAP");
    let claps = [
        "Nameless, Unknown maker, CLAP",
        "Pro-Q 4, FabFilter, CLAP",
        "Room, Someone",
        "Zebra, u-he, CLAP",
    ];
    assert_eq!(desk.choices(), claps);
    desk.click("Pro-Q 4, FabFilter, CLAP");
    assert_eq!(formats(&desk), [vst3, clap]);
}

#[test]
fn a_file_that_is_no_plugin_has_to_fit_the_search_too() {
    let broken = [
        ("Silk.vst3", "it crashed"),
        ("Iris 2.vst3", "it took too long"),
    ];
    let mut desk = racked(&Understudies::of(&[("Silk", false)], &broken));
    desk.click("Devices of Drums");
    desk.click("New device");
    let (silk, iris) = ("Silk.vst3, it crashed", "Iris 2.vst3, it took too long");
    assert!(desk.find(silk).is_some() && desk.find(iris).is_some());
    desk.letters("silk");
    assert!(desk.find(silk).is_some(), "it says why it isn't there");
    assert!(desk.find(iris).is_none(), "nobody asked");
    assert!(desk.find("Find plugins again").is_some());
}

#[test]
fn a_plugin_is_chosen_without_a_mouse() {
    let both = [Format::Clap, Format::Vst3].map(|format| effect(format, "Silk", "Tests"));
    let mut desk = racked(&Understudies::having(both.to_vec(), vec![]));
    desk.click("Devices of Drums");
    desk.click("New device");
    desk.letters("silk");
    for key in [Key::Tab, Key::Down, Key::Enter] {
        desk.key(key, Mods::default());
    }
    assert_eq!(desk.choices(), [""; 0], "it has been chosen");
    assert_eq!(formats(&desk), [Format::Vst3]);
}

#[test]
fn an_instrument_is_marked_in_the_format_that_is_playing() {
    let both = [Format::Clap, Format::Vst3].map(|format| Listed {
        id: "the same in both".into(),
        is_instrument: true,
        ..effect(format, "Voice", "Tests")
    });
    let mut desk = racked(&Understudies::having(both.to_vec(), vec![]));
    desk.click("Devices of Drums");
    desk.click("Change Kick 1");
    desk.click("Voice, Tests, VST3");
    assert_eq!(formats(&desk), [Format::Vst3]);
    desk.click("Change Voice 1");
    assert!(desk.get("Voice, Tests, VST3").checked);
    assert!(!desk.get("Voice, Tests, CLAP").checked);
}

/// Nobody could tell them apart by ear otherwise.
#[test]
fn plugins_that_say_the_same_about_themselves_are_counted() {
    let listed = ["one", "two", "three"].map(|id| Listed {
        id: id.into(),
        ..effect(Format::Vst3, "Twin", "Tests")
    });
    let mut desk = racked(&Understudies::having(listed.to_vec(), vec![]));
    desk.click("Devices of Drums");
    desk.click("New device");
    desk.letters("twin");
    let all = ["Twin, Tests", "Twin, Tests, 2", "Twin, Tests, 3"];
    assert_eq!(desk.choices(), all);
}

/// One file of some makers has hundreds.
#[test]
fn only_the_first_of_thousands_are_drawn() {
    let effects = (0..2_000).map(|number| {
        let format = [Format::Clap, Format::Vst3][number % 2];
        effect(format, &format!("Effect {number:04}"), "Tests")
    });
    let mut desk = racked(&Understudies::having(effects.collect(), vec![]));
    desk.click("Devices of Drums");
    desk.click("New device");
    let choices = desk.choices();
    assert_eq!(choices.len(), 200);
    // The first five are our own.
    assert_eq!(choices[4..6], ["Soft clipper", "Effect 0000, Tests"]);
    assert_eq!(choices[199], "Effect 0194, Tests");
    assert!(desk.find("1805 more").is_some());
    let [.., height] = desk.get("Search").bounds;
    assert_eq!(height, 24.0, "a long list leaves it alone");
    let [_, last, ..] = desk.get("Effect 0194, Tests").bounds;
    assert!(desk.get("1805 more").bounds[1] > last);
    // Find stays outside the scrolling list, even with thousands of results.
    let [_, find, _, height] = desk.get("Find plugins again").bounds;
    assert!(find > desk.get("Search").bounds[1]);
    assert!(find + height <= desk.get("Browse instruments and effects").bounds[1]);
    assert!(find < last);

    desk.letters("effect 1");
    assert_eq!(desk.choices().len(), 200);
    // The thousand from 1000 on, and those before it with a 1 somewhere. That is
    // all but 9 × 9 × 9.
    assert!(desk.find("1071 more").is_some());
    desk.letters("99");
    let mut left = vec!["Effect 0199, Tests".into(), "Effect 1199, Tests".into()];
    left.extend((0..10).map(|last| format!("Effect 199{last}, Tests")));
    assert_eq!(desk.choices(), left);
    let all = desk.all();
    assert!(all.iter().all(|(name, _)| !name.ends_with(" more")));
    desk.key(Key::Enter, Mods::default());
    assert_eq!(desk.get("Devices of Drums").value, "Kick, Effect 0199");
}

#[test]
fn a_plugin_says_how_it_is_doing_and_can_be_started_again() {
    let (mut desk, rack) = plugged();
    rack.set(Format::Clap, "Silk", &Condition::Starting);
    desk.click("Devices of Drums");
    desk.click("New device");
    desk.click("Silk, Tests");
    assert!(desk.find("Starting").is_some());
    rack.set(
        Format::Clap,
        "Silk",
        &Condition::Stopped("it crashed".into()),
    );
    desk.wait(480);
    assert_eq!(desk.get("Start Silk 2 again").description, "it crashed");
    assert_eq!(desk.get("Devices of Drums").value, "Kick, Silk");
    desk.click("Start Silk 2 again");
    assert!(desk.find("Start Silk 2 again").is_none());
    rack.set(Format::Clap, "Silk", &Condition::Missing);
    desk.wait(480);
    assert!(desk.find("Missing").is_some());
    assert_eq!(desk.get("Devices of Drums").value, "Kick, Silk");
}

#[test]
fn a_plugin_is_opened_and_leaves_the_space_bar_to_the_song() {
    let (mut desk, rack) = plugged();
    desk.click("Devices of Bass");
    assert!(desk.find("Open Drive 2").is_none(), "it has no window");
    desk.click("New device");
    desk.click("Silk, Tests");
    desk.click("Open Silk 7");
    assert_eq!(rack.shown(), ["Bass, Silk"]);
    rack.press(" ");
    desk.wait(480);
    assert!(desk.screen.state.studio.is_playing());
    rack.press("1");
    // One to hear of it, and one to have it done.
    desk.wait(480);
    desk.wait(480);
    assert_ne!(desk.get("Drums, Rolling").value, "", "a scene is launched");
}

#[test]
fn a_plugin_that_leaves_gaps_in_the_sound_is_named() {
    let (mut desk, rack) = plugged();
    desk.click("Devices of Drums");
    for name in ["Silk, Tests", "Echo, Tests"] {
        desk.click("New device");
        desk.click(name);
    }
    rack.miss(Format::Clap, "Silk", 4);
    desk.click("Play");
    desk.wait(480);
    assert!(desk.find("Silk 4 gaps").is_none(), "that was before");
    rack.miss(Format::Clap, "Silk", 5);
    desk.wait(480);
    assert_eq!(desk.get("Silk 1 gap").role, "status");
    rack.miss(Format::Clap, "Echo", 7);
    desk.wait(480);
    assert!(desk.find("Echo 7 gaps").is_some());
    desk.click("Stop");
    desk.click("Play");
    desk.wait(480);
    let all = desk.all();
    assert!(
        all.iter().all(|(name, _)| !name.contains("gap")),
        "a new start"
    );
}

#[test]
fn plugins_that_do_not_work_are_named_and_tried_again() {
    let (mut desk, _rack) = plugged();
    desk.click("Devices of Drums");
    desk.click("New device");
    assert!(desk.find("Broken, it crashed").is_some());
    desk.click("Find plugins again");
    assert!(desk.find("Broken, it crashed").is_none());
    assert!(desk.find("Silk, Tests").is_some(), "the list stays open");
}
