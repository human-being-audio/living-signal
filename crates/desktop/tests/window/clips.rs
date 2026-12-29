//! Clips, loops and the start of the song on the Arrangement.

use desktop::jam;
use rune::{Key, Mods};

use crate::Desk;

impl Desk {
    /// The clips on the Arrangement, in time order.
    pub(crate) fn clips(&self) -> Vec<String> {
        self.notes()
    }

    pub(crate) fn arrangement() -> Self {
        let mut song = jam();
        for (track, at) in song.tracks.iter_mut().zip([0, 16]) {
            track.placements[0].at = timing::Quarters::whole(at);
            track.placements[0].length = timing::Quarters::whole(16);
        }
        let mut desk = Self::with(song, (900.0, 600.0));
        desk.click("Show Arrangement");
        desk
    }
}

/// A beat and a track on the Arrangement, as close as it is at first.
pub(crate) const BEAT: f32 = 8.0;
const TRACK: f32 = 40.0;

#[test]
fn clips_are_moved_stretched_and_copied_on_the_arrangement() {
    let mut desk = Desk::arrangement();
    let drums = "Drums, Two step at 1, 4 bars";
    let bass = "Bass, Long at 5, 4 bars";
    assert_eq!(desk.clips(), [drums, bass]);
    desk.pull(desk.spot(drums, 20.0), (8.3 * BEAT, 0.0));
    assert_eq!(desk.clips(), ["Drums, Two step at 3, 4 bars", bass]);
    let end = 16.0 * BEAT - 3.0;
    desk.pull(desk.spot(bass, end), (-7.9 * BEAT, 0.0));
    let shorter = "Bass, Long at 5, 2 bars";
    assert_eq!(desk.clips(), ["Drums, Two step at 3, 4 bars", shorter]);
    // It can't leave through the top, and covers what is there.
    desk.pull(desk.spot(shorter, 20.0), (0.0, -3.0 * TRACK));
    assert_eq!(
        desk.clips(),
        ["Drums, Two step at 3, 2 bars", "Drums, Long at 5, 2 bars"]
    );
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    desk.key(Key::Command('d'), command);
    desk.key(Key::Command('d'), command);
    assert_eq!(desk.clips().len(), 4);
    assert_eq!(
        desk.clips()[3],
        "Drums, Long at 9, 2 bars",
        "{:?}",
        desk.clips()
    );
    desk.key(Key::Delete, Mods::default());
    assert_eq!(desk.clips().len(), 3);
    for _ in 0..6 {
        desk.key(Key::Command('z'), command);
    }
    assert_eq!(desk.clips(), [drums, bass], "each gesture is one step");
}

#[test]
fn a_new_clip_is_put_on_the_arrangement_and_opened() {
    let mut desk = Desk::arrangement();
    let [x, y, ..] = desk.get("Bass, Long at 5, 4 bars").bounds;
    let empty = (x - 8.0 * BEAT + 5.0, y + 20.0);
    desk.pull(empty, (0.0, 0.0));
    assert_eq!(desk.clips().len(), 2, "once is not enough");
    desk.pull(empty, (0.0, 0.0));
    assert_eq!(desk.clips()[1], "Bass, Clip 1 at 3, 1 bar");
    assert!(desk.find("Notes of Clip 1").is_some());
}

/// Notes and clips both listen to the keyboard, and only one of them at a time.
#[test]
fn keys_go_to_whatever_was_touched_last() {
    let mut desk = Desk::arrangement();
    let bass = "Bass, Long at 5, 4 bars";
    desk.pull(desk.spot(bass, 20.0), (0.0, 0.0));
    desk.key(Key::Enter, Mods::default());
    let note = "F0 at 1, 3/2 beats";
    desk.pull(desk.spot(note, 5.0), (0.0, 0.0));
    desk.key(Key::Up, Mods::default());
    assert!(desk.find("F#0 at 1, 3/2 beats").is_some());
    assert!(desk.find(bass).is_some(), "the clip stayed");
    desk.pull(desk.spot(bass, 20.0), (0.0, 0.0));
    desk.key(Key::Right, Mods::default());
    assert!(desk.find("Bass, Long at 5.2, 4 bars").is_some());
    assert!(
        desk.find("F#0 at 1, 3/2 beats").is_some(),
        "the note stayed"
    );
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    let counts = |desk: &Desk| {
        let project = desk.screen.state.studio.project();
        let placed = project.tracks.iter().map(|track| track.placements.len());
        (placed.sum::<usize>(), project.clips[1].notes.len())
    };
    let (clips, notes) = counts(&desk);
    desk.key(Key::Command('d'), command);
    assert_eq!(counts(&desk), (clips + 1, notes));
    desk.key(Key::Command('z'), command);
    desk.pull(desk.spot("F#0 at 1, 3/2 beats", 5.0), (0.0, 0.0));
    desk.key(Key::Command('d'), command);
    assert_eq!(counts(&desk), (clips, notes + 1));
    desk.key(Key::Command('z'), command);
    // Changing the view changes nothing that is heard.
    desk.click("Play");
    desk.wait(48_000);
    let before = desk.screen.state.studio.now().unwrap().tracks.clone();
    desk.click("Show Launcher");
    desk.click("Show Arrangement");
    desk.wait(480);
    assert_eq!(desk.screen.state.studio.now().unwrap().tracks, before);
}

#[test]
fn a_song_is_started_from_the_ruler() {
    let mut desk = Desk::with(jam(), (1_200.0, 400.0));
    desk.click("Show Arrangement");
    assert_eq!(desk.get("Start").value, "1");
    // A beat is 8 wide. It goes to the nearest bar.
    let bar = |bar: f32| 32.0 * bar + 3.0;
    desk.press("Start", bar(8.0), 1);
    assert_eq!(desk.get("Start").value, "9");
    assert_eq!(desk.get("Position").value, "9");
    desk.press("Start", bar(8.0) + 20.0, 1);
    assert_eq!(desk.get("Start").value, "10");
    desk.click("Play");
    desk.wait(9_600);
    assert_eq!(desk.get("Position").value, "10");
    desk.press("Start", bar(2.0), 1);
    desk.wait(480);
    assert_eq!(desk.get("Position").value, "10", "it plays on");
    desk.press("Start", bar(2.0), 2);
    desk.wait(9_600);
    assert_eq!(desk.get("Position").value, "3", "pressed twice");
    desk.click("Stop");
    desk.press("Start", bar(2.0), 1);
    desk.key(Key::Right, Mods::default());
    assert_eq!(desk.get("Position").value, "4");
    desk.key(Key::Left, Mods::default());
    assert_eq!(desk.get("Position").value, "3");
    desk.click("Show Launcher");
    desk.key(Key::Home, Mods::default());
    assert_eq!(desk.get("Position").value, "1");
}

#[test]
fn a_loop_is_drawn_moved_and_stretched_under_the_ruler() {
    let mut desk = Desk::with(jam(), (1_200.0, 400.0));
    desk.click("Show Arrangement");
    let region = |desk: &Desk| desk.get("Loop region").value;
    assert_eq!(region(&desk), "1, 4 bars");
    assert!(!desk.get("Loop").checked);
    // A beat is 8 wide. The loop takes in every beat that is touched.
    let beat = |beat: f32| 8.0 * beat + 4.0;
    let pull = |desk: &mut Desk, from: f32, to: f32| {
        let spot = desk.spot("Loop region", beat(from));
        desk.pull(spot, (8.0 * (to - from), 0.0));
    };
    pull(&mut desk, 32.0, 39.0);
    assert_eq!(region(&desk), "9, 2 bars");
    assert!(desk.get("Loop").checked, "it was drawn to be heard");
    pull(&mut desk, 30.0, 27.0);
    assert_eq!(region(&desk), "7.4, 1 bar", "backwards");
    pull(&mut desk, 28.5, 32.5);
    assert_eq!(region(&desk), "8.4, 1 bar", "from its middle");
    let end = desk.spot("Loop region", 8.0 * 35.0 - 2.0);
    desk.pull(end, (32.0, 0.0));
    assert_eq!(region(&desk), "8.4, 2 bars", "from its end");
    let start = desk.spot("Loop region", 8.0 * 31.0 + 2.0);
    desk.pull(start, (8.0, 0.0));
    assert_eq!(region(&desk), "9, 7 beats", "from its start");
    desk.key(Key::Left, Mods::default());
    desk.key(
        Key::Right,
        Mods {
            shift: true,
            ..Mods::default()
        },
    );
    assert_eq!(region(&desk), "8.4, 2 bars");
    desk.click("Undo");
    assert_eq!(region(&desk), "8.4, 7 beats");
    // A press that goes nowhere draws nothing.
    pull(&mut desk, 60.0, 60.0);
    assert_eq!(region(&desk), "8.4, 7 beats");
    desk.letter("l");
    assert!(!desk.get("Loop").checked);
    desk.click("Loop");
    assert!(desk.get("Loop").checked);
    assert_eq!(region(&desk), "8.4, 7 beats");
}

#[test]
fn linked_clips_keep_their_own_focus_and_handles_on_both_sides_of_the_count_threshold() {
    use project::{Clip, Note, Placement, Project, Track};
    use rune::{Cursor, Pick};
    use timing::Quarters;

    let clip = Clip {
        name: "Phrase".into(),
        length: Quarters::whole(16),
        notes: vec![Note {
            key: 48,
            length: Quarters::whole(1),
            ..Note::default()
        }],
        ..Clip::default()
    };
    let place = |at, length| Placement {
        at: Quarters::whole(at),
        length: Quarters::whole(length),
        ..Placement::default()
    };
    let track = Track {
        name: "Keys".into(),
        placements: vec![place(0, 8), place(16, 16)],
        ..Track::default()
    };
    let song = Project {
        tracks: vec![track].into(),
        clips: vec![clip].into(),
        ..Project::default()
    };
    let mut desk = Desk::with(song, (1_100.0, 640.0));
    desk.click("Show Arrangement");
    let first = "Keys, Phrase at 1, 2 bars";
    let second = "Keys, Phrase at 5, 4 bars";
    for name in [first, second] {
        let found = desk.get(name);
        assert!(found.description.contains("Linked in 2 places."));
        let target = desk.screen.find_by_role("option", name).unwrap();
        let [left, top, width, _] = found.bounds;
        for (dx, expected) in [
            (2.0, Cursor::ResizeEw),
            (width - 18.0, Cursor::Pointer),
            (width - 2.0, Cursor::ResizeEw),
        ] {
            let (x, y) = (left + dx, top + 8.0);
            desk.screen.pointer_move(x, y);
            desk.screen.frame(0.0);
            let hit = desk
                .screen
                .element_at_with(x, y, Pick::new().interactive(true))
                .unwrap();
            assert_eq!(hit.key(), target.key.as_deref());
            assert_eq!(desk.screen.cursor(), expected);
        }
    }
    desk.screen.focus_by_role("option", first);
    desk.key(Key::Tab, Mods::NONE);
    assert!(desk.get(second).focused);
    desk.key(Key::Tab, Mods::SHIFT);
    assert!(desk.get(first).focused);
    desk.key(Key::Enter, Mods::NONE);
    assert!(desk.get(first).selected);
    assert!(!desk.get(second).selected);
    let target = desk.screen.find_by_role("option", second).unwrap();
    let prefix = format!("{}/", target.path);
    let elements = desk.screen.elements();
    let count = elements
        .iter()
        .find(|el| el.path.starts_with(&prefix) && el.text.as_deref() == Some("2"))
        .expect("linked count");
    assert_eq!(
        count.path.rsplit_once('/').unwrap().0,
        target.path,
        "the count and link need no extra container"
    );
    let decorations = elements
        .iter()
        .filter(|el| el.path.starts_with(&prefix))
        .count();
    assert!(
        decorations <= 5,
        "a linked note clip needs at most five decorations, found {decorations}"
    );
}
