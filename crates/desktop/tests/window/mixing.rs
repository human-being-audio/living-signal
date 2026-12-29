//! Faders, sends, groups and the devices of a track.

use desktop::jam;
use project::{Edit, What};
use rune::{Key, Mods};
use studio::{Command, Midi};

use crate::Desk;

#[test]
fn a_track_is_mixed_with_the_mouse_and_from_the_keyboard() {
    let mut desk = Desk::with(jam(), (900.0, 500.0));
    let volume = |desk: &Desk| desk.get("Bass volume").value;
    assert_eq!(volume(&desk), "0.0 dB");
    // There are 7 points above and below the meter, which has 66 decibels.
    let height = desk.get("Bass volume").bounds[3] - 14.0;
    let spot = desk.spot("Bass volume", 20.0);
    desk.pull(spot, (0.0, height / 66.0 * 10.0));
    assert_eq!(
        volume(&desk),
        "−10.0 dB",
        "from where it was, without a jump"
    );
    desk.click("Undo");
    assert_eq!(volume(&desk), "0.0 dB", "one gesture is one step");

    desk.pull(spot, (0.0, 0.0));
    desk.key(Key::Down, Mods::default());
    assert_eq!(volume(&desk), "−1.0 dB");
    for typed in ["-", "1", "2", ".", "5"] {
        desk.letter(typed);
    }
    assert_eq!(volume(&desk), "-12.5", "as it is typed");
    desk.key(Key::Enter, Mods::default());
    assert_eq!(volume(&desk), "−12.5 dB");
    assert!(desk.find("Play").is_some(), "no digit launched anything");
    let pan = desk.spot("Bass pan", 30.0);
    desk.pull(pan, (62.0 / 4.0, 0.0));
    assert_eq!(desk.get("Bass pan").value, "50 R");

    desk.click("Mute Bass");
    assert!(desk.get("Mute Bass").checked);
    desk.click("Solo Drums");
    let gains = desk.screen.state.studio.project().gains();
    assert_eq!(gains, [[1.0; 2], [0.0; 2], [1.0; 2]]);
}

#[test]
fn a_mix_that_is_too_loud_says_so_until_it_is_seen() {
    let mut desk = Desk::with(jam(), (900.0, 500.0));
    let whole = desk.screen.state.studio.project().master.id;
    let loud = Edit::set(whole, What::VOLUME, 6.0);
    desk.screen
        .update(|window, _| window.act(Command::Edit(loud)));
    desk.click("Play");
    desk.wait(4_800);
    assert!(desk.find("Over").is_none());
    desk.wait(48_000);
    desk.click("Stop");
    desk.click("Over");
    assert!(desk.find("Over").is_none());
}

#[test]
fn a_chain_of_devices_is_put_together_and_heard_about() {
    let mut desk = Desk::with(jam(), (1_200.0, 600.0));
    let chain = |desk: &Desk, track: &str| desk.get(&format!("Devices of {track}")).value;
    assert_eq!(chain(&desk, "Drums"), "Kick");
    assert_eq!(
        chain(&desk, "Bass"),
        "Bass, Drive, Equalizer, Spectral, Gate, Ducker"
    );
    desk.click("Devices of Drums");
    desk.click("New device");
    desk.click("Echo");
    assert_eq!(chain(&desk, "Drums"), "Kick, Echo");
    assert_eq!(desk.get("Echo 2 length").value, "1/2 beat");
    desk.click("Echo 2 length");
    assert!(desk.get("1/2 beat").checked);
    desk.click("3/4 beat");
    assert_eq!(desk.get("Echo 2 length").value, "3/4 beat");
    desk.click("New device");
    desk.click("Gate");
    desk.click("Move back Gate 3");
    assert_eq!(chain(&desk, "Drums"), "Kick, Gate, Echo");
    assert!(
        desk.get("Move back Gate 2").disabled,
        "the instrument is first"
    );
    assert!(desk.get("Move on Echo 3").disabled);
    desk.click("Delete Gate 2");
    desk.click("Change Kick 1");
    desk.click("Bass");
    assert_eq!(chain(&desk, "Drums"), "Bass, Echo");

    desk.click("Devices of Bass");
    let listens = "Ducker 6 listens to";
    assert_eq!(desk.get(listens).value, "Drums");
    desk.click(listens);
    desk.key(Key::Escape, Mods::default());
    assert_eq!(desk.get(listens).value, "Drums", "nothing was chosen");
    desk.click(listens);
    desk.click("Nothing");
    assert_eq!(desk.get(listens).value, "Nothing");
    // A drive comes with something to switch, and takes it away again.
    desk.click("New device");
    desk.click("Drive");
    let switches = |desk: &Desk| {
        let mut names: Vec<_> = desk
            .all()
            .into_iter()
            .filter(|(name, found)| {
                found.role == "switch" && name.starts_with("Bass, Oversampling")
            })
            .map(|(name, _)| name)
            .collect();
        names.sort();
        names
    };
    assert_eq!(
        switches(&desk),
        ["Bass, Oversampling", "Bass, Oversampling 2"]
    );
    desk.click("Delete Drive 7");
    assert_eq!(switches(&desk), ["Bass, Oversampling"]);
    desk.key(Key::Escape, Mods::default());
    assert!(desk.find("Close devices").is_none());
}

#[test]
fn a_fader_is_given_to_a_knob() {
    let mut desk = Desk::new();
    let pads = desk.screen.state.studio.controller();
    let knob = |number, value| Midi::Control {
        channel: 0,
        number,
        value,
    };
    desk.click("Map");
    for (number, name) in [(7, "Bass volume"), (8, "Mute Drums")] {
        desk.click(name);
        pads.say(knob(number, 0));
        desk.wait(480);
        assert!(!desk.get(name).description.is_empty(), "{name}");
    }
    desk.click("Map");
    for value in [100, 127] {
        pads.say(knob(7, value));
    }
    pads.say(knob(8, 127));
    desk.wait(480);
    assert_eq!(desk.get("Bass volume").value, "+6.0 dB");
    assert!(desk.get("Mute Drums").checked);
}

#[test]
fn a_track_gives_a_share_of_itself_to_a_return() {
    let mut desk = Desk::with(jam(), (1_000.0, 700.0));
    assert!(desk.find("New return").is_none(), "that is for editing");
    desk.click("Edit");
    desk.click("New return");
    desk.click("Edit");
    // One row more, with a fader for each track that could give it something.
    assert_eq!(desk.get("Bass to Return 1").value, "Nothing");
    assert!(desk.find("Return 1 to Return 1").is_none());
    let spot = desk.spot("Bass to Return 1", 1.0);
    desk.pull(spot, (118.0 / 66.0 * 48.0, 0.0));
    assert_eq!(desk.get("Bass to Return 1").value, "−12.0 dB");
    let sends = |desk: &Desk| desk.screen.state.studio.project().tracks[1].sends.clone();
    assert_eq!((sends(&desk).len(), sends(&desk)[0].to), (1, 2));
    // What would go round in a circle can't be asked for.
    assert!(desk.find("Return 1 to Bass").is_none());
    desk.key(Key::Up, Mods::default());
    assert_eq!(desk.get("Bass to Return 1").value, "−11.0 dB");
    // Pulled all the way down it is gone, and so it is by pressing twice.
    desk.pull(spot, (-200.0, 0.0));
    assert_eq!(sends(&desk), []);
    desk.click("Undo");
    assert_eq!(desk.get("Bass to Return 1").value, "−11.0 dB");
    desk.press("Bass to Return 1", 20.0, 2);
    assert_eq!(sends(&desk), []);

    // A return is a track. It has devices, though nothing to play.
    desk.click("Devices of Return 1");
    desk.click("New device");
    desk.click("Echo");
    assert_eq!(desk.get("Devices of Return 1").value, "Echo");
    assert!(desk.find("Instrument").is_some(), "it could have one");
    assert_eq!(desk.get("Delete Echo 1").role, "button");
}

#[test]
fn tracks_go_into_groups() {
    let mut desk = Desk::with(jam(), (1_000.0, 700.0));
    assert!(
        desk.find("Bass goes into").is_none(),
        "everything goes into the mix"
    );
    desk.click("Edit");
    assert_eq!(desk.get("Bass goes into").value, "Mix");
    desk.click("Bass goes into");
    assert_eq!(
        desk.choices(),
        ["Mix", "New group"],
        "the bass already hears Drums through its ducker"
    );
    desk.key(Key::Escape, Mods::default());
    desk.click("Devices of Bass");
    desk.click("Ducker 6 listens to");
    desk.click("Nothing");
    desk.click("Bass goes into");
    assert_eq!(desk.choices(), ["Mix", "Drums", "New group"]);
    desk.click("New group");
    // It comes in front of what is in it.
    assert_eq!(desk.get("Bass goes into").value, "Group 1");
    desk.click("Ducker 6 listens to");
    assert_eq!(
        desk.choices(),
        ["Nothing", "Drums"],
        "the group cannot be its own key"
    );
    desk.key(Key::Escape, Mods::default());
    desk.click("Drums goes into");
    assert_eq!(desk.choices(), ["Mix", "Group 1", "Bass", "New group"]);
    desk.click("Group 1");
    desk.click("Edit");
    // Now that it says something, it is always there.
    assert_eq!(desk.get("Drums goes into").value, "Group 1");
    let project = desk.screen.state.studio.project();
    let into: Vec<_> = project.tracks.iter().map(|track| track.into).collect();
    assert_eq!(into, [Some(1), None, Some(1)]);
    desk.click("Group 1 goes into");
    assert_eq!(
        desk.choices(),
        ["Mix", "New group"],
        "not into what is in it"
    );
    desk.key(Key::Escape, Mods::default());
    assert_eq!(desk.choices(), [""; 0]);
}

#[test]
fn the_mix_has_devices_of_its_own() {
    let mut desk = Desk::with(jam(), (1_000.0, 700.0));
    assert_eq!(desk.get("Devices of Mix").value, "Soft clipper");
    desk.click("Devices of Mix");
    assert!(
        desk.find("Instrument").is_none(),
        "there is nothing to play"
    );
    desk.click("New device");
    desk.click("Drive");
    assert_eq!(desk.get("Devices of Mix").value, "Soft clipper, Drive");
    desk.click("Move back Drive 2");
    assert_eq!(desk.get("Devices of Mix").value, "Drive, Soft clipper");
    desk.click("Delete Soft clipper 2");
    desk.click("Delete Drive 1");
    assert_eq!(desk.get("Devices of Mix").value, "");
    desk.click("Close devices");
    assert!(desk.find("Close devices").is_none());
}

/// The color of a track is chosen by its name, and goes with the song.
#[test]
fn a_track_gets_another_color() {
    let mut desk = Desk::with(jam(), (900.0, 700.0));
    assert!(desk.find("Color of Bass").is_none());
    desk.click("Edit");
    assert_eq!(desk.get("Color of Bass").value, "Pink");
    desk.click("Color of Bass");
    assert_eq!(desk.choices().len(), 11);
    desk.click("Teal");
    assert_eq!(desk.get("Color of Bass").value, "Teal");
    assert_eq!(desk.get("Color of Drums").value, "Green");
    desk.click("Undo");
    assert_eq!(desk.get("Color of Bass").value, "Pink");
}

const SOURCE: &str = "Ducker 2 listens to";

fn ducking(called: &str) -> Desk {
    let mut song = jam();
    song.tracks[0].name = called.into();
    song.tracks[1].name = called.into();
    song.apply(&Edit::Chain {
        track: 1,
        change: project::Chain::Move { from: 5, to: 1 },
    });
    let mut d = Desk::with(song, (1064., 560.));
    d.click(&format!("Devices of {called} (track 2)"));
    d
}

#[track_caller]
fn source(d: &Desk, name: &str, shown: &str, cut: bool) {
    let button = d.get(SOURCE);
    assert_eq!(button.value, name);
    let route = format!(
        "{}/",
        d.screen
            .find_by_role("button", SOURCE)
            .expect("Ducker source")
            .path
    );
    let labels: Vec<_> = d
        .screen
        .elements()
        .into_iter()
        .filter(|el| el.path.starts_with(&route))
        .filter_map(|el| el.text.map(|s| (s, el.text_cut)))
        .collect();
    assert_eq!(labels, [(shown.to_owned(), cut)]);
}

#[test]
fn the_ducker_names_the_same_source_on_the_card_and_in_the_list_after_a_rename() {
    let mut d = ducking("Bass");
    source(&d, "Bass (track 1)", "1 · Bass", false);
    d.click(SOURCE);
    assert!(d.get("Bass (track 1)").checked);
    assert_eq!(d.choices(), ["Nothing", "Bass (track 1)"]);
    d.key(Key::Escape, Mods::NONE);
    d.screen.state.act(Command::Edit(Edit::Name {
        what: project::Named::Track(0),
        name: "Pulse".into(),
    }));
    d.screen.frame(0.);
    source(&d, "Pulse", "Pulse", false);
    d.click("Undo");
    source(&d, "Bass (track 1)", "1 · Bass", false);
    d.click(SOURCE);
    d.click("Nothing");
    source(&d, "Nothing", "Nothing", false);
    d.click("Undo");
    source(&d, "Bass (track 1)", "1 · Bass", false);
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn the_ducker_drops_a_removed_source_and_recovers_it_on_undo() {
    let mut d = ducking("Bass");
    d.screen.state.act(Command::Edit(Edit::RemoveTrack(0)));
    d.screen.frame(0.);
    source(&d, "Nothing", "Nothing", false);
    d.click("Undo");
    source(&d, "Bass (track 1)", "1 · Bass", false);
}

#[test]
fn a_long_ducker_source_has_its_track_number_before_the_truncation() {
    let long = "Bass through the corridor and down the stairs";
    let mut d = ducking(long);
    let said = format!("{long} (track 1)");
    source(&d, &said, &format!("1 · {long}"), true);
    d.click(SOURCE);
    assert!(d.get(&said).checked);
}
