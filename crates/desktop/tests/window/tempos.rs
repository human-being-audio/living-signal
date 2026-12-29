//! Tempos and time signatures, seen and edited in the window.

use project::{MeterChange, Project, TempoPoint};
use rune::{Key, Mods};
use timing::Quarters;

use crate::{Desk, jam};

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

const SHIFT: Mods = Mods {
    shift: true,
    ctrl: false,
    alt: false,
    cmd: false,
    logo: false,
};

pub(crate) const PLAIN: Mods = Mods {
    shift: false,
    ..SHIFT
};

/// How wide a beat is at first.
const BEAT: f32 = 8.0;

impl Desk {
    fn on(project: Project) -> Self {
        let mut desk = Self::with(project, (1_200.0, 500.0));
        desk.click("Show Arrangement");
        desk
    }

    fn song(&self) -> &Project {
        self.screen.state.studio.project()
    }

    /// Every tempo point as it reads, from left to right, and whether it ramps.
    fn tempos(&self) -> Vec<String> {
        let mut all: Vec<_> = self
            .all()
            .into_iter()
            .filter(|(name, on)| name.starts_with("Tempo at ") && on.role == "slider")
            .collect();
        all.sort_by(|(_, one), (_, other)| one.bounds[0].total_cmp(&other.bounds[0]));
        let ramps = |name: &str| {
            let ramp = self.find(&name.replace("Tempo at", "Ramp from"));
            ramp.map_or("", |ramp| if ramp.checked { ", ramps" } else { "" })
        };
        let words = |(name, on): (String, _)| {
            let on: crate::Found = on;
            format!(
                "{}: {}{}",
                name.trim_start_matches("Tempo at "),
                on.value,
                ramps(&name)
            )
        };
        all.into_iter().map(words).collect()
    }

    /// A place on the empty part of the lane.
    fn lane(&self, beat: f32) -> (f32, f32) {
        let [x, y, _, height] = self.get("Tempo points").bounds;
        (x + beat * BEAT, y + height - 3.0)
    }

    fn press_lane(&mut self, beat: f32, times: u32) {
        let (x, y) = self.lane(beat);
        for _ in 0..times {
            self.screen.pointer_down(x, y);
            self.screen.pointer_up(x, y);
        }
        self.screen.frame(1.0);
    }

    fn type_in(&mut self, words: &str) {
        self.letters(words);
        self.key(Key::Enter, PLAIN);
    }
}

#[test]
fn a_tempo_is_drawn_pulled_and_deleted_with_the_mouse() {
    let mut desk = Desk::on(jam());
    assert_eq!(desk.tempos(), ["1: 174 BPM"]);
    desk.press_lane(32.3, 1);
    assert_eq!(desk.tempos().len(), 1, "once is not enough");
    // It is at the speed that the song had there, so nothing is heard of it yet.
    desk.press_lane(32.3, 2);
    assert_eq!(desk.tempos(), ["1: 174 BPM", "9: 174 BPM"]);
    // Half a beat a minute for every point.
    let spot = |desk: &Desk, name: &str| desk.spot(name, 2.0);
    desk.pull(spot(&desk, "Tempo at 9"), (0.0, -40.0));
    assert_eq!(desk.tempos()[1], "9: 194 BPM");
    // It goes one way at a time, whatever the hand does.
    desk.pull(spot(&desk, "Tempo at 9"), (-8.0 * BEAT, 5.0));
    assert_eq!(desk.tempos()[1], "7: 194 BPM");
    desk.pull(spot(&desk, "Tempo at 7"), (3.0, 21.0));
    assert_eq!(desk.tempos()[1], "7: 184 BPM");
    // Finely.
    desk.hold(SHIFT);
    desk.pull(spot(&desk, "Tempo at 7"), (0.0, 10.0));
    assert_eq!(desk.tempos()[1], "7: 183.5 BPM");
    desk.pull(spot(&desk, "Tempo at 7"), (4.0, 0.0));
    assert_eq!(desk.tempos()[1], "7.1.3: 183.5 BPM", "two sixteenths");
    desk.hold(PLAIN);
    for before in [
        "7: 183.5 BPM",
        "7: 184 BPM",
        "7: 194 BPM",
        "9: 194 BPM",
        "9: 174 BPM",
    ] {
        desk.click("Undo");
        assert_eq!(desk.tempos()[1], before, "each gesture is one step");
    }
    // It can't leave the song, and the first stays where it is.
    desk.pull(spot(&desk, "Tempo at 9"), (-90.0 * BEAT, 0.0));
    assert_eq!(desk.tempos(), ["1: 174 BPM"], "it takes its place");
    desk.click("Undo");
    desk.pull(spot(&desk, "Tempo at 1"), (5.0 * BEAT, 0.0));
    assert_eq!(desk.tempos()[0], "1: 174 BPM");
    desk.pull(spot(&desk, "Tempo at 1"), (0.0, 20.0));
    assert_eq!(desk.tempos()[0], "1: 164 BPM");
    assert_eq!(
        desk.get("Tempo").value,
        "164 BPM",
        "that is where it starts"
    );

    desk.press("Tempo at 9", 2.0, 2);
    assert_eq!(desk.tempos(), ["1: 164 BPM"]);
    desk.press("Tempo at 1", 2.0, 2);
    assert_eq!(desk.tempos(), ["1: 164 BPM"], "there is always one");
    desk.click("Undo");
    assert_eq!(desk.tempos().len(), 2);
}

#[test]
fn a_tempo_ramps_to_the_next_one_or_holds() {
    let mut desk = Desk::on(jam());
    assert!(desk.find("Ramp from 1").is_none(), "there is nowhere to go");
    desk.press_lane(16.0, 2);
    desk.press_lane(32.0, 2);
    desk.pull(desk.spot("Tempo at 9", 2.0), (0.0, 40.0));
    assert!(!desk.get("Ramp from 5").checked);
    assert!(desk.find("Ramp from 9").is_none());
    desk.click("Ramp from 5");
    assert_eq!(
        desk.tempos(),
        ["1: 174 BPM", "5: 174 BPM, ramps", "9: 154 BPM"]
    );
    // One that is put into a ramp leaves it as it was: halfway in beats it has done
    // more than half of the way, because it slows down.
    desk.press_lane(24.0, 2);
    let tempos = desk.tempos();
    assert_eq!(tempos[1..3], ["5: 174 BPM, ramps", "7: 164.3 BPM, ramps"]);
    desk.click("Undo");
    desk.click("Ramp from 5");
    assert_eq!(desk.tempos()[1], "5: 174 BPM");
    desk.click("Undo");
    assert_eq!(desk.tempos()[1], "5: 174 BPM, ramps");

    // The transport says how fast it goes at the start, and sets the point there.
    desk.press("Start", 24.0 * BEAT, 1);
    assert_eq!(desk.get("Tempo").value, "164.3 BPM");
    desk.pull(desk.spot("Tempo", 20.0), (12.0, 0.0));
    assert_eq!(desk.tempos()[1], "5: 180 BPM, ramps");
}

#[test]
fn tempos_are_edited_from_the_keyboard() {
    let mut desk = Desk::on(jam());
    desk.press("Start", 16.0 * BEAT, 1);
    // The empty part has the keys, and puts a point where the song starts.
    desk.press_lane(60.0, 1);
    assert!(desk.get("Tempo points").focused);
    desk.key(Key::Enter, PLAIN);
    assert_eq!(desk.tempos(), ["1: 174 BPM", "5: 174 BPM"]);
    assert!(desk.get("Tempo at 5").focused, "and it goes on from there");
    desk.type_in("90.5");
    assert_eq!(desk.tempos()[1], "5: 90.5 BPM");
    desk.letters("12");
    assert_eq!(desk.get("Tempo at 5").value, "12", "as it is typed");
    desk.key(Key::Escape, PLAIN);
    assert_eq!(desk.tempos()[1], "5: 90.5 BPM");
    for (key, mods, expected) in [
        (Key::Up, PLAIN, "5: 91.5 BPM"),
        (Key::Down, SHIFT, "5: 91.4 BPM"),
        (Key::Right, PLAIN, "5.2: 91.4 BPM"),
        (Key::Left, SHIFT, "5.1.4: 91.4 BPM"),
    ] {
        desk.key(key, mods);
        assert_eq!(desk.tempos()[1], expected);
    }
    assert!(desk.get("Tempo at 5.1.4").focused);
    desk.key(Key::Delete, PLAIN);
    assert_eq!(desk.tempos(), ["1: 174 BPM"]);
    assert!(desk.get("Tempo points").focused, "the keys stay here");
    // Nothing went to a clip or a scene.
    assert!(desk.find("Play").is_some());
    for _ in 0..7 {
        desk.click("Undo");
    }
    assert_eq!(desk.tempos(), ["1: 174 BPM"]);
    assert!(desk.get("Undo").disabled, "each key was one step");
}

/// 174 BPM is 16,552 frames for a beat, and everything is heard 6,207 late.
#[test]
fn a_tempo_that_is_still_ahead_changes_while_the_song_plays() {
    let mut desk = Desk::on(jam());
    desk.click("Play");
    desk.wait(48_000);
    desk.press_lane(16.0, 2);
    desk.type_in("90");
    assert_eq!(desk.tempos(), ["1: 174 BPM", "5: 90 BPM"]);
    assert!(desk.find("Problem").is_none());
    assert_eq!(desk.get("Tempo").value, "174 BPM");
    desk.wait(240_000);
    assert_eq!(desk.get("Tempo").value, "90 BPM", "it has come to it");
    desk.pull(desk.spot("Tempo at 5", 2.0), (0.0, 20.0));
    assert_eq!(desk.tempos()[1], "5: 90 BPM", "that has been played");
    let why = "The tempo can only change while the song is stopped";
    assert_eq!(desk.get("Problem").description, why);
}

fn sevens() -> Project {
    let mut song = jam();
    song.meters = vec![MeterChange {
        bar: 2,
        beats: 7,
        unit: 8,
    }];
    song
}

/// Bars at 0, 4, 8, 11.5 and 15.
#[test]
fn the_ruler_has_the_bars_of_the_song() {
    let mut desk = Desk::on(sevens());
    for (beat, value) in [(7.0, "3"), (11.4, "4"), (15.0, "5"), (0.0, "1")] {
        desk.press("Start", beat * BEAT + 1.0, 1);
        assert_eq!(desk.get("Start").value, value);
        assert_eq!(desk.get("Position").value, value);
    }
    for value in ["2", "3", "4", "5"] {
        desk.key(Key::Right, PLAIN);
        assert_eq!(desk.get("Start").value, value);
    }
    assert_eq!(desk.screen.state.studio.start(), q(15, 1));
    let spot = desk.spot("Loop region", 11.5 * BEAT + 60.0 * BEAT);
    desk.pull(spot, (0.0, 0.0));
    // Two bars of 7/8 are 14 eighths, and it takes in every one that is touched.
    let from = desk.spot("Loop region", 22.1 * BEAT);
    desk.pull(from, (6.6 * BEAT, 0.0));
    assert_eq!(desk.get("Loop region").value, "7, 2 bars");
    // A clip goes from eighth to eighth there.
    let mut song = sevens();
    for (track, at) in song.tracks.iter_mut().zip([8, 30]) {
        track.placements[0].at = Quarters::whole(at);
        track.placements[0].length = q(7, 2);
    }
    let mut desk = Desk::on(song);
    let clip = "Drums, Two step at 3, 1 bar";
    desk.pull(desk.spot(clip, 9.0), (3.6 * BEAT, 0.0));
    assert!(
        desk.find("Drums, Two step at 4, 1 bar").is_some(),
        "{:?}",
        desk.notes()
    );
}

#[test]
fn a_time_signature_is_chosen_or_typed_for_the_bar_it_starts_in() {
    let mut desk = Desk::on(jam());
    let field = |desk: &Desk| desk.get("Time signature").value;
    assert_eq!(field(&desk), "4/4");
    desk.press("Start", 8.0 * BEAT, 1);
    desk.click("Time signature");
    assert!(desk.get("4/4").checked);
    assert_eq!(
        desk.choices(),
        ["2/4", "3/4", "4/4", "5/4", "6/8", "7/8", "9/8", "12/8"]
    );
    desk.click("7/8");
    let change = |bar, beats, unit| MeterChange { bar, beats, unit };
    assert_eq!(desk.song().meters, [change(2, 7, 8)]);
    assert_eq!(field(&desk), "7/8");
    desk.key(Key::Home, PLAIN);
    assert_eq!(field(&desk), "4/4");
    // Any other can be typed.
    desk.press("Start", 11.5 * BEAT, 1);
    desk.click("Time signature");
    desk.key(Key::Escape, PLAIN);
    desk.letters("5/1");
    assert_eq!(field(&desk), "5/1", "as it is typed");
    desk.key(Key::Text("6".into()), PLAIN);
    desk.key(Key::Enter, PLAIN);
    assert_eq!(desk.song().meters, [change(2, 7, 8), change(3, 5, 16)]);
    // There is none like that, and it stays as it is.
    desk.type_in("5/3");
    assert_eq!(field(&desk), "5/16");
    // The one that holds before it is as good as none.
    desk.type_in("7/8");
    assert_eq!(desk.song().meters, [change(2, 7, 8)]);
    for left in [2, 1, 0] {
        desk.click("Undo");
        assert_eq!(desk.song().meters.len(), left);
    }
    assert!(desk.get("Undo").disabled);
}

#[test]
fn every_tempo_has_a_name_of_its_own() {
    let mut song = jam();
    let point = |beat, ramp| TempoPoint {
        at: q(beat, 4),
        speed: q(100 + beat, 1),
        ramp,
    };
    song.tempos = vec![
        point(3, true),
        point(3, false),
        point(3, true),
        point(4, true),
        point(90, true),
    ];
    let desk = Desk::on(song);
    let is_one = |name: &str| name.starts_with("Tempo") || name.starts_with("Ramp");
    let all = desk.all().into_iter();
    let mut names: Vec<_> = all
        .map(|(name, _)| name)
        .filter(|name| is_one(name))
        .collect();
    let count = names.len();
    names.sort();
    names.dedup();
    assert_eq!(names.len(), count, "{names:?}");
    for name in [
        "Tempo at 1.1.4",
        "Tempo at 1.1.4, 2",
        "Tempo at 1.1.4, 3",
        "Tempo at 1.2",
    ] {
        assert!(names.contains(&name.to_owned()), "{name} in {names:?}");
    }
}
