//! Use the labels on both ends of a connection, right through
//! starting and stopping a test plugin and bringing back the song.
use crate::Desk;
use project::{Device, Format, Port, PortEdit, Project, Track};
use rune::{Key, Mods};
use studio::{AudioPort, AudioPorts, Condition, Rehearsal, Studio, Understudies};

const OPEN: &str = "Connections on Body";
const KEY: &str = "Kit 1, Key (9) input";
const OUT: &str = "Kit 1, Hats output";

fn song() -> Project {
    let mut song = Project::default();
    for name in ["Kick", "Body", "Room", "Space"] {
        song.tracks.push(Track {
            name: name.into(),
            ..Track::default()
        });
    }
    song.tracks[1].devices = vec![Device::plugin(Format::Clap, "test.Kit", "Kit", false)];
    song
}

fn bus(number: u32, name: &str, channels: u8) -> AudioPort {
    AudioPort {
        number,
        name: name.into(),
        channels,
        auxiliary: true,
        connected: false,
        stays_on: number == 8,
    }
}

fn offer(song: Project) -> (Desk, Understudies) {
    let ports = AudioPorts::new(
        vec![bus(9, "Key", 1), bus(8, "Key", 2)],
        vec![bus(9, "Hats", 2), bus(5, "Snare", 1)],
    )
    .expect("valid");
    with_ports(song, &ports)
}

fn with_ports(song: Project, ports: &AudioPorts) -> (Desk, Understudies) {
    let rack = Understudies::of(&[("Kit", false)], &[]);
    rack.offer_ports(Format::Clap, "Kit", ports);
    let room = Rehearsal::default();
    let studio = Studio::new(song, Box::new(room.clone())).with(Box::new(rack.clone()));
    let desk = Desk::around(studio, room, (1_160.0, 600.0));
    (desk, rack)
}

fn open(song: Project) -> (Desk, Understudies) {
    let (mut d, rack) = offer(song);
    d.click("Devices of Body");
    d.click(OPEN);
    (d, rack)
}

fn enter(d: &mut Desk) {
    d.key(Key::Enter, Mods::NONE);
}
fn back(d: &mut Desk) {
    d.key(Key::Escape, Mods::NONE);
}

#[test]
fn each_arrow_and_return_reaches_the_right_tap_and_escape_goes_back() {
    let (mut d, _) = open(song());
    let input = d.get(KEY);
    assert!(input.focused, "{input:?}");
    assert_eq!(input.value, "Mono · Nothing");
    assert_eq!(
        d.get("Kit 1, Key (8) input").value,
        "Always on · Stereo · Nothing"
    );
    enter(&mut d);
    assert!(d.get("Nothing").focused);
    assert!(d.get("Nothing").checked);
    assert!(d.find("Body before volume").is_none());
    d.key(Key::Down, Mods::NONE);
    assert!(d.get("Kick before volume").focused);
    d.key(Key::Down, Mods::NONE);
    assert!(d.get("Kick after volume").focused);
    enter(&mut d);
    let selected = d.get("Kick after volume");
    assert!(selected.checked && selected.focused, "{selected:?}");
    assert_eq!(selected.role, "radio-button");
    let tracks = &d.screen.state.studio.project().tracks;
    let key = tracks[1].devices[0].inputs.routes().next().unwrap();
    assert_eq!(
        (key.part, key.port.number, key.after_volume),
        (tracks[0].id, 9, true)
    );
    back(&mut d);
    assert!(d.get(KEY).focused);
    assert_eq!(d.get(KEY).value, "Mono · Kick after volume");
    d.click(OUT);
    assert!(d.find("Send to Kick").is_none(), "feedback");
    assert!(d.find("Send to Body").is_none());
    back(&mut d);
    assert!(d.get(OUT).focused);
    back(&mut d);
    assert!(d.get(OPEN).focused);
}

#[test]
fn a_new_output_takes_one_undo_and_the_same_track_returns() {
    let (mut d, _) = open(song());
    d.click(OUT);
    d.click("New track");
    let song = d.screen.state.studio.project().clone();
    assert_eq!(song.tracks.len(), 5);
    let hats = &song.tracks[4];
    assert_eq!(hats.name, "Hats");
    let wire = hats.inputs.routes().next().unwrap();
    assert_eq!(
        (wire.part, wire.port.number),
        (song.tracks[1].devices[0].id, 9)
    );
    assert!(d.get("Send to Hats").checked);
    d.key(Key::Command('z'), Mods::CMD);
    assert_eq!(d.screen.state.studio.project().tracks.len(), 4);
    assert!(d.find(OUT).is_none());
    d.click("Redo");
    assert_eq!(d.screen.state.studio.project(), &song);
}

#[test]
fn receivers_can_let_go_separately_and_only_existing_paths_are_blocked() {
    let (mut d, _) = open(song());
    d.click(OUT);
    d.click("Send to Room");
    d.click("Send to Space");
    assert!(d.get("Send to Room").checked);
    assert!(d.get("Send to Space").checked);
    back(&mut d);
    assert_eq!(d.get(OUT).value, "Stereo · 2 tracks");
    d.click(KEY);
    assert!(d.find("Room before volume").is_none());
    assert!(d.find("Space after volume").is_none());
    d.click("Kick before volume");
    back(&mut d);
    assert_eq!(d.get(KEY).value, "Mono · Kick before volume");
    d.click("Close connections");
    d.click("Devices of Room");
    d.click("Connections on Room");
    d.click("Disconnect Body, Kit 1, Hats (9)");
    assert!(d.get("Close devices").focused);
    assert!(d.find("Connections on Room").is_none());
    let tracks = &d.screen.state.studio.project().tracks;
    assert!(tracks[2].inputs.is_empty());
    assert_eq!(tracks[3].inputs.routes().count(), 1);
}

#[test]
fn a_changed_port_keeps_its_saved_identity_until_explicitly_disconnected() {
    let mut song = song();
    let device = song.tracks[1].devices[0].id;
    let port = |name: &str, channels| Port {
        number: 9,
        name: name.into(),
        channels,
        auxiliary: true,
    };
    song.connect(&PortEdit::Listen {
        device,
        input: port("Filter", 2),
        source: Some((song.tracks[0].id, false)),
    })
    .unwrap();
    song.connect(&PortEdit::Receive {
        track: song.tracks[2].id,
        device,
        output: port("Kick drum", 1),
        on: true,
    })
    .unwrap();
    let (mut d, _) = open(song);
    let input = "Kit 1, Filter input";
    let output = "Kit 1, Kick drum output";
    assert_eq!(d.get(input).value, "Missing · Stereo · Kick before volume");
    assert_eq!(d.get(output).value, "Missing · Mono · Room");
    d.click(output);
    assert!(d.find("New track").is_none());
    assert!(d.find("Send to Space").is_none());
    d.click("Send to Room");
    back(&mut d);
    assert_eq!(d.get(OUT).value, "Stereo · No tracks");
    d.click(input);
    assert!(d.find("Kick after volume").is_none());
    d.click("Nothing");
    back(&mut d);
    assert_eq!(d.get(KEY).value, "Mono · Nothing");
}

#[test]
fn when_a_plugin_goes_away_the_last_connection_can_still_be_removed() {
    let (mut d, rack) = open(song());
    d.click(KEY);
    d.click("Kick after volume");
    back(&mut d);
    rack.set(Format::Clap, "Kit", &Condition::Missing);
    d.wait(0);
    let key = "Kit 1, Key input";
    assert_eq!(d.get(key).value, "Missing · Mono · Kick after volume");
    d.click(key);
    d.click("Nothing");
    assert!(d.get("Close devices").focused);
    assert!(d.find(OPEN).is_none());
    assert!(
        d.screen.state.studio.project().tracks[1].devices[0]
            .inputs
            .is_empty()
    );
}

#[test]
fn a_key_on_the_mix_uses_the_right_track_with_the_same_name() {
    let mut song = song();
    song.master.devices = std::mem::take(&mut song.tracks[1].devices);
    song.tracks[2].name = "Kick".into();
    let (mut d, _) = offer(song);
    d.click("Devices of Mix");
    d.click("Connections on Mix");
    assert!(d.find(OUT).is_none());
    d.click(KEY);
    d.click("Kick (track 3) before volume");
    assert!(!d.get("Kick (track 1) before volume").checked);
    let song = d.screen.state.studio.project();
    assert_eq!(
        song.master.devices[0].inputs.routes().next().unwrap().part,
        song.tracks[2].id
    );
    d.letter(" ");
    assert!(d.screen.state.studio.is_playing());
    d.letter(" ");
    assert!(!d.screen.state.studio.is_playing());
    assert!(d.get("Kick (track 3) before volume").checked);
}

#[test]
fn a_refused_connection_is_named_inside_the_dialog_and_keeps_its_choices() {
    let mut song = song();
    let device = song.tracks[1].devices[0].id;
    for number in 10..18 {
        let input = Port {
            number,
            name: format!("Bus {number}"),
            channels: 2,
            auxiliary: true,
        };
        song.connect(&PortEdit::Listen {
            device,
            input,
            source: Some((song.tracks[0].id, false)),
        })
        .unwrap();
    }
    let (mut d, _) = open(song);
    let before = d.screen.state.studio.project().clone();
    d.click(KEY);
    d.click("Kick before volume");
    assert!(d.get("Nothing").checked);
    let label = "A plugin can use up to eight extra inputs and eight extra outputs";
    assert_eq!(d.get(label).role, "status");
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn the_last_tap_on_a_large_song_is_visible_and_named() {
    let mut song = song();
    for n in 5..=64 {
        song.tracks.push(Track {
            name: format!("Part {n}"),
            ..Track::default()
        });
    }
    // Every empty track is available as a return. Scroll to the
    // device buttons after those 64 rows of sends.
    let (mut d, _) = offer(song);
    d.screen.wheel(200.0, 160.0, -5_000.0);
    d.screen.frame(0.1);
    d.click("Devices of Body");
    d.click(OPEN);
    enter(&mut d);
    d.key(Key::End, Mods::NONE);
    let last = d.get("Part 64 after volume");
    assert!(last.focused, "{last:?}");
    let [_x, y, _w, h] = last.bounds;
    assert!(y >= 0.0 && y + h <= 600.0, "{last:?}");
    enter(&mut d);
    back(&mut d);
    assert_eq!(d.get(KEY).value, "Mono · Part 64 after volume");
    assert!(d.get(KEY).focused);
}

#[test]
fn while_the_plugin_is_starting_a_receiver_is_not_reported_missing() {
    let (mut d, rack) = open(song());
    d.click(OUT);
    d.click("Send to Room");
    d.click("Close connections");
    rack.set(Format::Clap, "Kit", &Condition::Starting);
    d.wait(0);
    d.click("Devices of Room");
    d.click("Connections on Room");
    assert!(d.get("Disconnect Starting · Body, Kit 1, Hats (9)").focused);
    rack.set(Format::Clap, "Kit", &Condition::Missing);
    d.wait(0);
    d.click("Disconnect Missing · Body, Kit 1, Hats (9)");
    assert!(d.get("Close devices").focused);
}

#[test]
fn both_ends_show_the_current_clap_name_and_revert_if_the_worker_goes() {
    let mut song = song();
    let device = song.tracks[1].devices[0].id;
    let output = Port {
        number: 9,
        name: "Cymbals".into(),
        channels: 2,
        auxiliary: true,
    };
    song.connect(&PortEdit::Receive {
        device,
        output,
        track: song.tracks[3].id,
        on: true,
    })
    .unwrap();
    let (mut d, rack) = open(song);
    assert_eq!(d.get(OUT).value, "Stereo · Space");
    d.click("Close connections");
    d.click("Devices of Space");
    d.click("Connections on Space");
    assert!(d.get("Disconnect Body, Kit 1, Hats (9)").focused);
    rack.set(Format::Clap, "Kit", &Condition::Missing);
    d.wait(0);
    assert!(
        d.get("Disconnect Missing · Body, Kit 1, Cymbals (9)")
            .focused
    );
}

#[test]
fn disconnecting_the_second_of_two_lost_sources_has_a_distinct_name() {
    let mut file: serde_json::Value = serde_json::from_str(&song().to_text()).unwrap();
    let wire = |n| serde_json::json!({"part":project::Id::numbered(n),"port":9,"seen":"Hats","channels":2,"auxiliary":true});
    file["tracks"][2]["inputs"] = serde_json::json!([wire(904), wire(905)]);
    let (mut d, _) = offer(Project::read(&file.to_string()).unwrap().project);
    d.click("Devices of Room");
    d.click("Connections on Room");
    let actions = d
        .all()
        .into_iter()
        .filter_map(|(name, found)| {
            (found.role == "button" && name.starts_with("Disconnect")).then_some(name)
        })
        .collect::<Vec<_>>();
    assert_eq!(actions.len(), 2);
    assert_ne!(actions[0], actions[1]);
    d.click("Disconnect Missing plugin, Hats (9) (connection 2)");
    let after = &d.screen.state.studio.project().tracks[2];
    assert_eq!(
        after.inputs.routes().map(|r| r.part).collect::<Vec<_>>(),
        [project::Id::numbered(904)]
    );
    assert!(d.get("Disconnect Missing plugin, Hats (9)").focused);
}

#[test]
fn the_device_opens_its_own_external_input_and_shows_the_tap() {
    let ports = AudioPorts::new(vec![bus(9, "Key", 1)], vec![]).unwrap();
    let (mut d, _) = with_ports(song(), &ports);
    d.click("Devices of Body");
    let key = "Sidechain on Kit 1";
    assert_eq!(d.get(key).value, "Mono · Nothing");
    d.click(key);
    assert!(d.get("Nothing").checked);
    d.click("Kick before volume");
    back(&mut d);
    back(&mut d);
    assert_eq!(d.get(key).value, "Mono · Kick before volume");
    d.click("Undo");
    assert_eq!(d.get(key).value, "Mono · Nothing");
}

#[test]
fn the_device_does_not_choose_between_two_plugin_inputs() {
    let (mut d, _) = offer(song());
    d.click("Devices of Body");
    d.click("Sidechain on Kit 1");
    assert!(d.get(KEY).focused);
    assert_eq!(
        d.get("Kit 1, Key (8) input").value,
        "Always on · Stereo · Nothing"
    );
}

const SIDE: &str = "Sidechain on Kit 1";

fn sidechain() -> (Desk, Understudies) {
    let (mut d, rack) = offer(song());
    d.click("Devices of Body");
    assert!(
        d.screen
            .accessibility_action_by_role("button", SIDE, rune::a11y::Action::Focus, None)
            .unwrap_or(false)
    );
    d.screen.frame(0.);
    assert!(d.get(SIDE).focused);
    (d, rack)
}

#[test]
fn the_sidechain_chooser_opens_on_return_and_gives_the_keys_back() {
    let (mut d, _) = sidechain();
    let step = d.screen.state.studio.undo_step();
    enter(&mut d);
    assert!(d.get(KEY).focused);
    back(&mut d);
    assert!(d.get(SIDE).focused);
    assert_eq!(d.screen.state.studio.undo_step(), step);
    assert!(!d.screen.state.studio.is_playing());
}

#[test]
fn a_disappearing_sidechain_action_leaves_the_keys_on_its_card() {
    let (mut d, rack) = sidechain();
    let before = d.screen.state.studio.project().clone();
    rack.set(Format::Clap, "Kit", &Condition::Stopped("crashed".into()));
    d.wait(480);
    assert!(d.find(SIDE).is_none());
    assert!(d.get("Kit 1").focused);
    enter(&mut d);
    assert_eq!(d.screen.state.studio.project(), &before);
}

#[test]
fn escape_on_a_single_input_returns_through_the_port_list_to_its_opener() {
    let ports = AudioPorts::new(vec![bus(9, "Key", 1)], vec![]).unwrap();
    let (mut d, _) = with_ports(song(), &ports);
    d.click("Devices of Body");
    d.click(SIDE);
    assert!(d.get("Nothing").focused);
    back(&mut d);
    assert!(d.get("Kit 1, Key input").focused);
    back(&mut d);
    assert!(d.get(SIDE).focused);
    enter(&mut d);
    d.click("All connections");
    d.get("Kit 1, Key input");
    back(&mut d);
    assert!(d.get(SIDE).focused);
}

#[test]
fn leaving_a_port_after_a_stop_can_return_to_the_card_without_a_port() {
    let (mut d, rack) = sidechain();
    enter(&mut d);
    rack.set(Format::Clap, "Kit", &Condition::Stopped("crashed".into()));
    d.wait(480);
    back(&mut d);
    assert!(d.find(SIDE).is_none());
    assert!(d.get("Kit 1").focused);
}

#[test]
fn choosing_a_port_in_the_list_still_goes_back_one_level_at_a_time() {
    let (mut d, _) = sidechain();
    enter(&mut d);
    enter(&mut d);
    assert!(d.get("Nothing").focused);
    back(&mut d);
    assert!(d.get(KEY).focused);
    back(&mut d);
    assert!(d.get(SIDE).focused);
}
