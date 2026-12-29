//! Notes and how hard they are played, with a mouse and without.

use desktop::{crowd, jam};
use rune::{Key, Mods, PhysicalInput};
use timing::Quarters;

use crate::Desk;

impl Desk {
    /// Press somewhere, pull, and let go.
    pub(crate) fn pull(&mut self, from: (f32, f32), by: (f32, f32)) {
        self.screen.pointer_down(from.0, from.1);
        self.screen
            .pointer_move(from.0 + by.0 / 2.0, from.1 + by.1 / 2.0);
        self.screen.pointer_move(from.0 + by.0, from.1 + by.1);
        self.screen.pointer_up(from.0 + by.0, from.1 + by.1);
        self.screen.frame(0.0);
    }

    /// The names of all the notes that are shown, in time order.
    pub(crate) fn notes(&self) -> Vec<String> {
        let mut notes: Vec<_> = self
            .all()
            .into_iter()
            .filter(|(_, on)| on.role.contains("option"))
            .collect();
        notes.sort_by(|(_, one), (_, other)| one.bounds[0].total_cmp(&other.bounds[0]));
        notes.into_iter().map(|(name, _)| name).collect()
    }

    /// Press something, some way from its left side, once or more.
    pub(crate) fn press(&mut self, name: &str, into: f32, times: u32) {
        let (x, y) = self.spot(name, into);
        for _ in 0..times {
            self.screen.pointer_down(x, y);
            self.screen.pointer_up(x, y);
        }
        self.screen.frame(1.0);
    }

    /// The middle of something, a little from its left side.
    pub(crate) fn spot(&self, name: &str, into: f32) -> (f32, f32) {
        let [x, y, _, height] = self.get(name).bounds;
        (x + into, y + height / 2.0)
    }
}

/// A sixteenth at 88 points per beat.
const STEP: f32 = 22.0;

#[test]
fn notes_are_drawn_moved_and_stretched() {
    let mut desk = Desk::with(jam(), (900.0, 600.0));
    desk.click("Edit");
    desk.click("New clip on Drums in Break");
    assert_eq!(desk.notes(), [""; 0]);
    desk.set_note_scale(4.);
    let sheet = desk.get("Notes of Clip 1").bounds;
    // The key column is 44 wide, and this is inside the third sixteenth.
    let spot = (sheet[0] + 44.0 + 2.5 * STEP, sheet[1] + 100.0);
    desk.pull(spot, (0.0, 0.0));
    let drawn = desk.notes();
    assert_eq!(drawn.len(), 1);
    assert!(drawn[0].ends_with(" at 1.1.3, 1/4 beat"), "{drawn:?}");

    let key = desk.get(&drawn[0]).bounds[3];
    desk.pull(desk.spot(&drawn[0], 5.0), (2.2 * STEP, -2.0 * key));
    let moved = desk.notes();
    assert!(moved[0].ends_with(" at 1.2, 1/4 beat"), "{moved:?}");
    assert_ne!(moved[0].split(' ').next(), drawn[0].split(' ').next());

    desk.pull(desk.spot(&moved[0], STEP - 3.0), (1.9 * STEP, 0.0));
    let stretched = desk.notes();
    assert!(stretched[0].ends_with(" at 1.2, 3/4 beat"), "{stretched:?}");

    // The next one is as long as the last, and pulling makes it longer still.
    let empty = (sheet[0] + 44.0 + 8.5 * STEP, sheet[1] + 40.0);
    desk.pull(empty, (STEP, 0.0));
    assert!(
        desk.notes()[1].ends_with(" at 1.3, 1 beat"),
        "{:?}",
        desk.notes()
    );

    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    for left in [
        vec![stretched[0].clone()],
        vec![moved[0].clone()],
        vec![drawn[0].clone()],
        vec![],
    ] {
        desk.key(Key::Command('z'), command);
        assert_eq!(desk.notes(), left, "each gesture is one step");
    }
}

#[test]
fn select_all_moves_and_deletes_every_key_from_the_lowest_to_the_highest() {
    for shortcut in [true, false] {
        let mut project = jam();
        let notes = &mut project.clips[3].notes;
        notes[0].key = 0;
        notes[1].key = 100;
        notes[2].key = 126;
        let mut middle = notes[2].clone();
        middle.key = 64;
        notes.push(middle);
        let mut desk = Desk::with(project, (900.0, 600.0));
        desk.click("Edit");
        if shortcut {
            desk.click("Bass, Reese");
            desk.pull(desk.spot("E3 at 1.2.3, 5/2 beats", 5.0), (0.0, 0.0));
            let command = Mods {
                cmd: true,
                ..Mods::default()
            };
            desk.key(Key::Command('a'), command);
        } else {
            desk.screen.update(|window, _| window.show_notes(3, true));
            desk.screen.frame(0.0);
        }
        desk.key(Key::Up, Mods::default());
        let moved = &desk.screen.state.studio.project().clips[3].notes;
        assert!(moved.iter().any(|note| note.key == 1));
        assert!(moved.iter().any(|note| note.key == 127));
        assert_eq!(desk.notes().len(), 4);
        desk.key(Key::Delete, Mods::default());
        assert_eq!(desk.screen.state.studio.project().clips[3].notes, []);
    }
}

/// The shortcut for it goes to the notes when they were touched last, as it goes to clips.
#[test]
fn notes_are_duplicated_from_the_keyboard() {
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    let mut desk = Desk::with(jam(), (900.0, 600.0));
    desk.click("Edit");
    desk.click("Drums, Fours");
    let bar = |bar: usize| [1, 2, 3, 4].map(|beat| at("C1", bar, beat));
    assert_eq!(desk.notes(), bar(1));
    // Nothing is selected.
    let before = desk.screen.state.studio.project().clone();
    desk.key(Key::Command('d'), command);
    assert_eq!(desk.screen.state.studio.project(), &before);

    desk.pull(desk.spot(&at("C1", 1, 1), 5.0), (0.0, 0.0));
    desk.key(Key::Command('a'), command);
    desk.key(Key::Command('d'), command);
    assert_eq!(desk.notes(), [bar(1), bar(2)].concat());
    let clip = |desk: &Desk| desk.screen.state.studio.project().clips[4].clone();
    assert_eq!(
        clip(&desk).length,
        Quarters::whole(8),
        "it is longer by a bar"
    );
    // The copies are selected, so it goes on from them.
    desk.key(Key::Command('d'), command);
    assert_eq!(desk.notes(), [bar(1), bar(2), bar(3)].concat());
    desk.key(Key::Up, Mods::default());
    let up = [1, 2, 3, 4].map(|beat| at("C#1", 3, beat));
    assert_eq!(desk.notes(), [bar(1), bar(2), up].concat());
    desk.key(Key::Command('z'), command);
    // The notes and the bar go together.
    desk.key(Key::Command('z'), command);
    assert_eq!(desk.notes(), [bar(1), bar(2)].concat());
    assert_eq!(clip(&desk).length, Quarters::whole(8));
    desk.key(Key::Command('z'), command);
    assert_eq!(desk.screen.state.studio.project(), &before);

    // One in the middle of others goes to the next step of the grid.
    desk.pull(desk.spot(&at("C1", 1, 2), 5.0), (0.0, 0.0));
    desk.key(Key::Command('d'), command);
    let two = [at("C1", 1, 2), "C1 at 1.2.2, 1/4 beat".to_owned()];
    assert_eq!(desk.notes()[1..3], two);
    assert_eq!(clip(&desk).length, Quarters::whole(4));
}

/// The name of a sixteenth on a beat.
fn at(key: &str, bar: usize, beat: usize) -> String {
    let place = match beat {
        1 => bar.to_string(),
        beat => format!("{bar}.{beat}"),
    };
    format!("{key} at {place}, 1/4 beat")
}

#[test]
fn notes_are_changed_from_the_keyboard() {
    let mut desk = Desk::with(jam(), (900.0, 600.0));
    desk.click("Edit");
    desk.click("Bass, Reese");
    let before = desk.notes();
    assert_eq!(
        before,
        [
            "F1 at 1, 3/4 beat",
            "G#1 at 1.1.4, 3/4 beat",
            "D#1 at 1.2.3, 5/2 beats"
        ]
    );
    desk.pull(desk.spot(&before[1], 5.0), (0.0, 0.0));
    assert_eq!(desk.notes(), before, "only selected");
    desk.key(Key::Up, Mods::default());
    desk.key(Key::Right, Mods::default());
    assert!(
        desk.notes().contains(&"A1 at 1.2, 3/4 beat".to_owned()),
        "{:?}",
        desk.notes()
    );
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    desk.key(Key::Right, shift);
    desk.key(Key::Down, shift);
    assert!(
        desk.notes().contains(&"A0 at 1.2, 1 beat".to_owned()),
        "{:?}",
        desk.notes()
    );
    desk.key(Key::Delete, Mods::default());
    assert_eq!(desk.notes(), [before[0].clone(), before[2].clone()]);

    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    desk.key(Key::Command('a'), command);
    // The first is at the start already, so none of them moves.
    desk.key(Key::Left, Mods::default());
    assert_eq!(desk.notes(), [before[0].clone(), before[2].clone()]);
    desk.key(Key::Escape, Mods::default());
    desk.key(Key::Escape, Mods::default());
    assert!(desk.find("Notes of Reese").is_none(), "one level at a time");
}

const REESE: [&str; 3] = [
    "F1 at 1, 3/4 beat",
    "G#1 at 1.1.4, 3/4 beat",
    "D#1 at 1.2.3, 5/2 beats",
];

impl Desk {
    /// With the notes of a clip open.
    fn on_notes() -> Self {
        let mut desk = Self::with(jam(), (1_100.0, 640.0));
        desk.click("Edit");
        desk.click("Bass, Reese");
        desk
    }

    /// Hold these keys down until others are held.
    pub(crate) fn hold(&mut self, mods: Mods) {
        self.screen.physical_input(PhysicalInput::Modifiers(mods));
        self.screen.frame(0.0);
    }

    /// How hard each note is played, as it says itself.
    fn velocities(&self) -> [String; 3] {
        REESE.map(|note| self.get(note).value)
    }

    /// Pull what stands under a note this far up.
    fn pull_pin(&mut self, note: &str, up: f32) {
        let spot = self.spot(&format!("Velocity of {note}"), 5.0);
        self.pull(spot, (0.0, -up));
    }
}

/// Two percent for every point.
#[test]
fn notes_are_played_harder_by_pulling_what_stands_under_them() {
    let mut desk = Desk::on_notes();
    let [first, _, third] = REESE;
    assert_eq!(desk.velocities(), ["80%"; 3]);
    desk.pull_pin(first, 5.0);
    assert_eq!(desk.velocities(), ["90%", "80%", "80%"]);
    assert_eq!(desk.get(&format!("Velocity of {first}")).value, "90%");
    assert_eq!(desk.get("Velocity").value, "90%", "of what is selected");
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    desk.key(Key::Command('z'), command);
    assert_eq!(desk.velocities(), ["80%"; 3], "one gesture is one step");
    desk.pull_pin(first, 5.0);

    // All of them stop where the first of them has to, and stay as they compare.
    desk.key(Key::Command('a'), command);
    desk.pull_pin(third, 30.0);
    assert_eq!(desk.velocities(), ["100%", "90%", "90%"]);
    assert_eq!(desk.get("Velocity").value, "90%–100%");
    desk.pull_pin(first, -60.0);
    assert_eq!(desk.velocities(), ["10.8%", "0.8%", "0.8%"]);
    // Pressing twice puts them back, together.
    desk.press(&format!("Velocity of {third}"), 5.0, 2);
    assert_eq!(desk.velocities(), ["80%"; 3]);
    desk.key(Key::Command('z'), command);
    assert_eq!(desk.velocities(), ["10.8%", "0.8%", "0.8%"]);

    assert!(REESE.iter().all(|name| desk.get(name).selected));
    desk.key(Key::Escape, Mods::NONE);
    // One that isn't selected is pulled alone. Shift is ten times finer.
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    desk.hold(shift);
    desk.pull_pin(first, 10.0);
    desk.hold(Mods::default());
    assert_eq!(desk.velocities(), ["12.8%", "0.8%", "0.8%"]);
}

#[test]
fn a_note_itself_is_pulled_to_be_played_harder_with_command() {
    let mut desk = Desk::on_notes();
    let [_, second, _] = REESE;
    desk.hold(Mods {
        cmd: true,
        ..Mods::default()
    });
    // Sideways and up, but it stays where it is.
    desk.pull(desk.spot(second, 5.0), (60.0, 15.0));
    desk.hold(Mods::default());
    assert_eq!(desk.velocities(), ["80%", "50%", "80%"]);
}

/// It says so all the time, and the song only hears of it in the end.
#[test]
fn a_velocity_is_shown_while_it_is_pulled() {
    let mut desk = Desk::on_notes();
    let pin = format!("Velocity of {}", REESE[1]);
    let before = desk.screen.state.studio.project().clone();
    let (x, y) = desk.spot(&pin, 5.0);
    desk.screen.pointer_down(x, y);
    for (down, shown) in [(5.0, "70%"), (12.0, "56%"), (0.0, "80%"), (20.0, "40%")] {
        desk.screen.pointer_move(x, y + down);
        desk.screen.frame(0.0);
        for name in [&pin, REESE[1], "Velocity"] {
            assert_eq!(desk.get(name).value, shown, "{name}");
        }
    }
    assert_eq!(desk.screen.state.studio.project(), &before);
    desk.screen.cancel_pointer();
    desk.screen.frame(0.0);
    assert_eq!(desk.velocities(), ["80%"; 3], "nothing came of it");
    assert_eq!(desk.screen.state.studio.project(), &before);
}

#[test]
fn velocities_are_changed_and_typed_without_a_mouse() {
    let mut desk = Desk::on_notes();
    let mods = |cmd, shift| Mods {
        cmd,
        shift,
        ..Mods::default()
    };
    desk.pull(desk.spot(REESE[1], 5.0), (0.0, 0.0));
    for (key, shift, shown) in [
        (Key::Up, false, "85%"),
        (Key::Up, true, "86%"),
        (Key::Down, false, "81%"),
        (Key::Down, true, "80%"),
    ] {
        desk.key(key, mods(true, shift));
        assert_eq!(desk.velocities(), ["80%", shown, "80%"]);
    }
    // What was pressed last gets the keys, like any fader.
    desk.pull_pin(REESE[1], 0.0);
    desk.key(Key::Down, Mods::default());
    desk.key(Key::Up, mods(false, true));
    assert_eq!(desk.velocities()[1], "79.1%");
    desk.letters("33.5");
    assert_eq!(desk.get("Velocity").value, "33.5", "as it is typed");
    assert_eq!(desk.velocities()[1], "79.1%");
    desk.key(Key::Enter, Mods::default());
    assert_eq!(desk.velocities()[1], "33.5%");
    desk.letters("7");
    desk.key(Key::Escape, Mods::default());
    assert_eq!(desk.get("Velocity").value, "33.5%", "it is dropped");

    // One number for all that are selected is one step.
    desk.key(Key::Command('a'), mods(true, false));
    desk.press("Velocity", 40.0, 1);
    desk.letters("250");
    desk.key(Key::Enter, Mods::default());
    assert_eq!(desk.velocities(), ["100%"; 3]);
    desk.key(Key::Command('z'), mods(true, false));
    assert_eq!(desk.velocities(), ["80%", "33.5%", "80%"]);
    assert!(desk.find("Play").is_some(), "no digit launched anything");
    assert_eq!(desk.screen.state.studio.project().clips[3].notes.len(), 3);
}

#[test]
fn a_new_note_is_as_hard_as_the_last_one() {
    let mut desk = Desk::with(jam(), (1_100.0, 640.0));
    desk.click("Edit");
    desk.click("New clip on Drums in Break");
    desk.set_note_scale(4.);
    let sheet = desk.get("Notes of Clip 1").bounds;
    let spot = |step: f32| (sheet[0] + 44.0 + (step + 0.5) * STEP, sheet[1] + 40.0);
    // Nothing is selected, so this is about the next one, and nothing to undo.
    assert_eq!(desk.get("Velocity").value, "80%");
    desk.press("Velocity", 40.0, 1);
    desk.letters("60");
    desk.key(Key::Enter, Mods::default());
    assert_eq!(desk.get("Velocity").value, "60%");
    desk.pull(spot(0.0), (0.0, 0.0));
    let drawn = |desk: &Desk| -> Vec<String> {
        let notes = desk.notes().into_iter();
        notes.map(|note| desk.get(&note).value).collect()
    };
    assert_eq!(drawn(&desk), ["60%"]);
    let name = desk.notes().remove(0);
    desk.pull_pin(&name, -10.0);
    desk.pull(spot(4.0), (0.0, 0.0));
    assert_eq!(drawn(&desk), ["40%"; 2]);
    // Also if it was one of several.
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    desk.key(Key::Command('a'), command);
    desk.key(Key::Up, command);
    desk.pull(spot(8.0), (0.0, 0.0));
    assert_eq!(drawn(&desk), ["45%"; 3]);
}

/// A digit launches a scene and an arrow moves notes, unless a fader was pressed.
#[test]
fn keys_stay_with_the_notes_when_one_of_them_goes() {
    let mut desk = Desk::on_notes();
    let command = Mods {
        cmd: true,
        ..Mods::default()
    };
    desk.pull(desk.spot(REESE[1], 5.0), (0.0, 0.0));
    desk.key(Key::Delete, Mods::default());
    desk.key(Key::Command('a'), command);
    desk.key(Key::Up, Mods::default());
    assert_eq!(desk.notes()[0], "F#1 at 1, 3/4 beat");
    desk.key(Key::Delete, Mods::default());
    assert_eq!(desk.notes(), [""; 0]);
    assert!(desk.get("Notes of Reese").focused, "no button has them now");
    desk.letter("1");
    assert_eq!(desk.get("Velocity").value, "80%");
    desk.wait(480);
    assert!(desk.find("Stop").is_some(), "the first scene was launched");
}

/// The pins stay in sight, also in the smallest window and on a big song.
#[test]
fn the_notes_fit_into_any_window() {
    for (project, size) in [
        (jam(), (1_064.0, 320.0)),
        (crowd(), (1_064.0, 320.0)),
        (crowd(), (1_100.0, 640.0)),
    ] {
        let mut desk = Desk::with(project, size);
        desk.screen.update(|window, _| window.show_notes(3, false));
        desk.screen.frame(0.1);
        let [_, top, _, _] = desk.get("Notes of Reese").bounds;
        for note in REESE {
            let [_, y, _, height] = desk.get(&format!("Velocity of {note}")).bounds;
            assert!(
                y > top && y + height <= size.1,
                "{y} and {height} in {size:?}"
            );
            assert!(height >= 56.0, "it can be taken anywhere");
        }
    }
}

/// Even if two notes are closer together than a place in the song is written.
#[test]
fn everything_in_the_notes_has_a_name_of_its_own() {
    let mut song = jam();
    let beat = |top, bottom| Quarters::new(top, bottom).unwrap();
    let note = |at| project::Note {
        at: beat(at, 8),
        length: beat(1, 8),
        key: 41,
        ..project::Note::default()
    };
    song.clips[3].notes = (0..32).map(note).collect();
    let mut desk = Desk::with(song, (1_500.0, 640.0));
    desk.click("Edit");
    desk.click("Bass, Reese");
    let all = desk.all().into_iter();
    let is_one = |role: &str| role == "slider" || role.contains("option");
    let names: Vec<_> = all.filter(|(_, on)| is_one(&on.role)).collect();
    let mut different: Vec<_> = names.iter().map(|(name, _)| name).collect();
    different.sort();
    different.dedup();
    assert!(names.len() >= 65, "{}", names.len());
    assert_eq!(different.len(), names.len());
    assert!(names.iter().all(|(name, _)| !name.is_empty()));
}
