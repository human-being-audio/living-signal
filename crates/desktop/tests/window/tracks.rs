//! Tracks that come and go, mostly while the song plays. Whatever is shown, selected or
//! typed stays with the track that it was about.

use project::{Does, Edit};
use rune::{Key, Mods};
use studio::Command;

use crate::{Desk, jam, tempos::PLAIN};

const COMMAND: Mods = Mods { cmd: true, ..PLAIN };

impl Desk {
    /// Delete a track while the pointer is busy with something else.
    fn remove(&mut self, track: usize) {
        let delete = Edit::RemoveTrack(track);
        self.screen.state.act(Command::Edit(delete));
        self.wait(480);
    }

    fn undo(&mut self) {
        self.key(Key::Command('z'), COMMAND);
    }

    /// Let new devices take over.
    fn settle(&mut self) {
        for _ in 0..1_000 {
            self.wait(480);
            if !self.is_changing() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(!self.is_changing(), "they never took over");
    }

    fn is_changing(&self) -> bool {
        let now = self.screen.state.studio.now();
        now.is_some_and(|now| now.changing)
    }

    fn tracks(&self) -> Vec<&str> {
        let tracks = self.screen.state.studio.project().tracks.iter();
        tracks.map(|track| track.name.as_str()).collect()
    }
}

#[test]
fn tracks_come_and_go_while_the_song_plays() {
    let mut desk = Desk::with(jam(), (1_200.0, 900.0));
    desk.click("Launch Drop");
    desk.wait(9_600);
    assert_eq!(desk.get("Bass, Reese").value, "playing");
    desk.click("Edit");
    desk.click("Delete Drums");
    assert_eq!(desk.tracks(), ["Bass"]);
    assert_eq!(desk.get("Bass, Reese").value, "playing", "at once");
    desk.settle();
    assert_eq!(desk.get("Bass, Reese").value, "playing");
    desk.click("New track");
    assert_eq!(desk.tracks(), ["Bass", "Track 2"]);
    desk.settle();
    desk.click("New clip on Track 2 in Drop");
    desk.click("Edit");
    desk.click("Launch Drop");
    desk.wait(480);
    let value = desk.get("Track 2, Clip 1").value;
    assert!(
        value.starts_with("plays at "),
        "{value} {:#?}",
        desk.screen.state.studio.now()
    );
    for _ in 0..3 {
        desk.undo();
    }
    assert_eq!(desk.tracks(), ["Drums", "Bass"]);
    desk.settle();
    assert_eq!(desk.get("Drums, Rolling").value, "playing");
    assert!(desk.screen.state.studio.is_playing());
    assert_eq!(desk.screen.state.studio.problem(), None);
}

#[test]
fn the_devices_that_are_shown_stay_those_of_their_track() {
    let mut desk = Desk::new();
    desk.click("Play");
    desk.click("Edit");
    desk.click("Devices of Bass");
    desk.click("Delete Drums");
    assert!(desk.find("Bass chain").is_some());
    desk.undo();
    assert!(desk.find("Bass chain").is_some());
    // The mix comes after the last track, whichever that is.
    // With the devices and the output row open the mixer scrolls in this short window.
    desk.screen.wheel(200.0, 160.0, -240.0);
    desk.screen.frame(0.1);
    desk.click("Devices of Mix");
    assert!(desk.find("Mix chain").is_some());
    desk.click("New track");
    assert!(desk.find("Mix chain").is_some());
    desk.click("Delete Bass");
    assert!(desk.find("Mix chain").is_some());
    // Nothing is shown of one that is gone, and Escape does what comes next.
    desk.click("Devices of Drums");
    desk.click("Delete Drums");
    assert!(desk.find("Drums chain").is_none());
    desk.key(Key::Escape, PLAIN);
    assert!(!desk.get("Edit").checked);
    desk.undo();
    assert!(desk.find("Drums chain").is_none());
}

#[test]
fn a_name_goes_to_the_track_it_was_typed_for() {
    let mut desk = Desk::new();
    desk.click("Edit");
    desk.click("Rename Bass");
    desk.letters("Sub");
    desk.click("Delete Drums");
    desk.wait(480);
    assert_eq!(desk.tracks(), ["Sub"]);
    // And nowhere if that is the one that went.
    desk.undo();
    desk.undo();
    assert_eq!(desk.tracks(), ["Drums", "Bass"]);
    desk.click("Rename Drums");
    desk.letters("Low");
    desk.remove(0);
    desk.click("Edit");
    assert_eq!(desk.tracks(), ["Bass"]);
    // Scenes do the same.
    desk.click("Edit");
    desk.click("Rename Second drop");
    desk.letters("End");
    desk.click("Delete Drop");
    desk.wait(480);
    let scenes = desk.screen.state.studio.project().scenes.iter();
    let scenes: Vec<_> = scenes.map(|scene| scene.name.as_str()).collect();
    assert!(scenes.contains(&"End"), "{scenes:?}");
    assert!(!scenes.contains(&"Second drop"), "{scenes:?}");
}

#[test]
fn a_color_menu_follows_the_track_when_its_neighbour_goes() {
    let mut desk = Desk::with(jam(), (900.0, 700.0));
    desk.click("Edit");
    desk.click("Color of Bass");
    desk.remove(0);
    desk.click("Teal");
    assert_eq!(desk.get("Color of Bass").value, "Teal");
}

#[test]
fn clips_stay_selected_when_another_track_goes() {
    let mut desk = Desk::arrangement();
    let bass = "Bass, Long at 5, 4 bars";
    desk.pull(desk.spot(bass, 20.0), (0.0, 0.0));
    desk.remove(0);
    desk.key(Key::Right, PLAIN);
    assert_eq!(desk.clips(), ["Bass, Long at 5.2, 4 bars"]);
    desk.undo();
    desk.undo();
    let drums = "Drums, Two step at 1, 4 bars";
    assert_eq!(desk.clips(), [drums, bass]);
}

#[test]
fn a_list_stays_with_its_track() {
    let mut song = jam();
    song.apply(&Edit::AddTrack);
    let mut desk = Desk::with(song, (1_200.0, 600.0));
    desk.click("Edit");
    desk.click("Track 3 goes into");
    let choices = desk.choices();
    assert_eq!(choices, ["Mix", "Drums", "Bass", "New group"]);
    desk.remove(0);
    assert_eq!(desk.choices(), ["Mix", "Bass", "New group"]);
    desk.click("Bass");
    desk.wait(480);
    let tracks = &desk.screen.state.studio.project().tracks;
    assert_eq!((&*tracks[1].name, tracks[1].into), ("Track 3", Some(0)));
    // It closes with the track that it is about.
    desk.click("Track 3 goes into");
    desk.remove(1);
    assert_eq!(desk.choices(), [""; 0]);
}

#[test]
fn a_pad_learns_what_was_pressed() {
    let mut desk = Desk::new();
    desk.click("Map");
    desk.click("Bass, Reese");
    let does = desk.screen.state.studio.learning();
    assert_eq!(does, Some(Does::LaunchSlot { track: 1, row: 0 }));
    desk.remove(0);
    let does = desk.screen.state.studio.learning();
    assert_eq!(does, Some(Does::LaunchSlot { track: 0, row: 0 }));
}

/// Whoever works without a mouse would press the wrong thing next.
#[test]
fn the_focus_stays_where_it_is_when_something_else_goes() {
    let mut song = jam();
    song.apply(&Edit::AddReturn);
    let stays = |desk: &mut Desk, name: &str| {
        for edit in [Edit::RemoveTrack(0), Edit::RemoveScene(0)] {
            desk.click(name);
            assert!(desk.get(name).focused, "{name}");
            desk.screen.state.act(Command::Edit(edit.clone()));
            desk.wait(480);
            assert!(desk.get(name).focused, "{name} after {edit:?}");
            desk.undo();
            desk.wait(480);
            assert!(desk.get(name).focused, "{name} after undoing {edit:?}");
        }
    };
    let mut desk = Desk::with(song, (1_200.0, 900.0));
    for name in [
        "Keys play Bass",
        "Bass, Stabs",
        "Launch Second drop",
        "Stop Bass",
        "Bass back to Arrangement",
        "Bass volume",
        "Bass pan",
        "Mute Bass",
        "Bass to Return 1",
        "Devices of Bass",
        "Bass, Oversampling",
    ] {
        stays(&mut desk, name);
    }
    desk.click("Show Arrangement");
    for name in ["Lanes of Bass", "Solo Bass"] {
        stays(&mut desk, name);
    }
}
