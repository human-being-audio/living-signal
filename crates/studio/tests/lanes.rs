//! Settings of plugins that a song turns, with nobody listening.

mod common;
#[path = "lanes/editor.rs"]
mod editor;
#[path = "lanes/hands.rs"]
mod hands;
#[path = "lanes/pad.rs"]
mod pad;

use common::{jam, q};
use project::{Address, Device, Does, Edit, Format, LaneEdit, Project, Step};
use studio::{Command, Gesture, Midi, Rehearsal, Setting, Studio, Understudies};
use timing::Quarters;

/// A plugin after the bass, with no lanes to start with.
fn song() -> Project {
    let mut song = jam();
    song.controls.clear();
    let bass = &mut song.tracks[1].devices;
    bass.retain(|device| device.kind == "bass");
    bass.push(Device::plugin(Format::Clap, "test.Sweep", "Sweep", false));
    song
}

fn studio() -> (Studio, Rehearsal, Understudies) {
    let room = Rehearsal::default();
    let rack = Understudies::of(&[("Sweep", false)], &[]);
    let studio = Studio::new(song(), Box::new(room.clone())).with(Box::new(rack.clone()));
    (studio, room, rack)
}

/// Let some time pass, until new devices have taken over.
fn wait(studio: &mut Studio, room: &Rehearsal) {
    for waited in 0..2_000 {
        let is_changing = studio.now().is_some_and(|now| now.changing);
        if waited > 30 && !is_changing {
            break;
        }
        room.wait(480);
        studio.look();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

fn setting(studio: &Studio, name: &str) -> Setting {
    let all = studio.settings(1, 1);
    let mut all = all.iter();
    all.find(|setting| setting.name == name)
        .cloned()
        .expect("it has one like that")
}

fn automate(setting: &Setting) -> Command {
    Command::Automate {
        track: 1,
        device: 1,
        setting: setting.id,
    }
}

fn steps(studio: &Studio, control: usize) -> Vec<(Quarters, f64)> {
    let steps = studio.project().controls[control].steps.iter();
    steps.map(|step| (step.at, step.value)).collect()
}

#[test]
fn a_setting_is_automated_from_where_it_is() {
    let (mut studio, _, rack) = studio();
    let bass = studio.settings(1, 0);
    assert_eq!(
        bass.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
        ["Cutoff", "Spread"]
    );
    assert_eq!(studio.touched(1, 0), None, "that is no plugin");
    let cutoff = setting(&studio, "Cutoff");
    assert_eq!((cutoff.group.as_str(), cutoff.steps), ("Filter", 0));
    rack.turn(Format::Clap, "Sweep", cutoff.id, 440.0);
    assert_eq!(studio.touched(1, 1), Some(cutoff.id));
    studio.act(automate(&cutoff));
    assert_eq!(studio.problem(), None);
    let control = &studio.project().controls[0];
    let place = studio.project().device_at(control.turns.part);
    assert_eq!((control.name.as_str(), place), ("Cutoff", Some((1, 1))));
    assert_eq!(steps(&studio, 0), [(q(0, 1), 440.0)]);
    assert_eq!(studio.control_value(0), Some(440.0));
    assert_eq!(studio.control_words(0, 440.0), "440 Hz");
    assert_eq!(studio.control_words(0, 2_300.0), "2.3 kHz");
    assert_eq!(studio.knob(0), cutoff);
    // It has one already.
    studio.act(automate(&cutoff));
    assert_eq!(studio.project().controls.len(), 1);
    studio.act(Command::Undo);
    assert_eq!(studio.project().controls.len(), 0);
}

/// Any other value would change how it sounds, and nobody would know why.
#[test]
fn a_plugin_that_does_not_say_where_a_setting_is_gets_no_control() {
    let (mut studio, _, rack) = studio();
    let cutoff = setting(&studio, "Cutoff");
    rack.turn(Format::Clap, "Sweep", cutoff.id, f64::NAN);
    studio.act(automate(&cutoff));
    assert_eq!(studio.project().controls.len(), 0);
    let why = "The plugin didn't say where Cutoff is";
    assert_eq!(studio.problem(), Some(why));
}

/// Nobody has to stop for it, and nobody else notices.
#[test]
fn a_lane_can_be_added_while_the_song_plays() {
    let (mut studio, room, _) = studio();
    studio.act(Command::Play);
    wait(&mut studio, &room);
    let cutoff = setting(&studio, "Cutoff");
    studio.act(automate(&cutoff));
    let step = Step::line(q(0, 1), 100.0);
    let control = studio.project().controls[0].id;
    let add = |step| {
        Command::Edit(Edit::Lane {
            control,
            edit: LaneEdit::Add(step),
        })
    };
    studio.act(add(step));
    studio.act(add(Step::new(q(64, 1), 6_500.0)));
    wait(&mut studio, &room);
    assert_eq!(studio.problem(), None);
    let now = studio.now().unwrap();
    let is_at = now.controls[0].unwrap();
    // 100 more for each beat. It is said a little ahead of what is heard.
    let (top, bottom) = now.place.ratio();
    let heard = 100.0
        + 100.0
            * (f64::from(i32::try_from(top).unwrap()) / f64::from(i32::try_from(bottom).unwrap()));
    assert!((heard..heard + 60.0).contains(&is_at), "{is_at} at {heard}");
    assert_eq!(studio.control_value(0), Some(is_at));
}

/// There is no moment to play it at, so it is an edit: of the step that holds where
/// the song would start.
#[test]
fn a_control_that_is_turned_at_rest_changes_its_lane() {
    let (mut studio, room, _) = studio();
    let cutoff = setting(&studio, "Cutoff");
    studio.act(automate(&cutoff));
    let add = Edit::Lane {
        control: studio.project().controls[0].id,
        edit: LaneEdit::Add(Step::new(q(8, 1), 50.0)),
    };
    studio.act(Command::Edit(add));
    let turn = |value| Command::Turn { control: 0, value };
    studio.act(turn(300.0));
    assert_eq!(steps(&studio, 0), [(q(0, 1), 300.0), (q(8, 1), 50.0)]);
    studio.act(Command::StartAt(q(12, 1)));
    assert_eq!(studio.control_value(0), Some(50.0));
    studio.act(turn(70.0));
    assert_eq!(steps(&studio, 0), [(q(0, 1), 300.0), (q(8, 1), 70.0)]);
    studio.act(turn(f64::NAN));
    assert_eq!(steps(&studio, 0)[1], (q(8, 1), 70.0));
    for _ in 0..2 {
        studio.act(Command::Undo);
    }
    assert_eq!(steps(&studio, 0)[1], (q(8, 1), 50.0), "each is one step");

    // While it plays, it is something that is played.
    studio.act(Command::Play);
    wait(&mut studio, &room);
    studio.act(turn(900.0));
    wait(&mut studio, &room);
    assert_eq!(studio.now().unwrap().controls, [Some(900.0)]);
    assert_eq!(steps(&studio, 0)[1], (q(8, 1), 50.0));
    assert!(studio.can_capture());
}

#[test]
fn a_knob_goes_all_the_way_whatever_a_setting_counts_in() {
    let (mut studio, room, _) = studio();
    let [cutoff, voices] = ["Cutoff", "Voices"].map(|name| setting(&studio, name));
    studio.act(automate(&cutoff));
    studio.act(automate(&voices));
    let map = |studio: &mut Studio, control, midi| {
        studio.act(Command::Learn(Some(Does::Turn(control))));
        studio.controller().say(midi);
        studio.look();
    };
    let knob = |number, value| Midi::Control {
        channel: 0,
        number,
        value,
    };
    map(&mut studio, 0, knob(1, 0));
    map(&mut studio, 1, knob(2, 0));
    // At rest it edits, like the one on screen.
    studio.controller().say(knob(1, 127));
    studio.look();
    assert_eq!(steps(&studio, 0), [(q(0, 1), cutoff.most)]);
    studio.act(Command::Play);
    wait(&mut studio, &room);
    let turn = |studio: &mut Studio, number, value| {
        studio.controller().say(knob(number, value));
        wait(studio, &room);
        studio.now().unwrap().controls.clone()
    };
    assert_eq!(turn(&mut studio, 1, 0)[0], Some(cutoff.least));
    assert_eq!(turn(&mut studio, 1, 127)[0], Some(cutoff.most));
    // From 1 to 8, and nothing in between.
    assert_eq!(turn(&mut studio, 2, 127)[1], Some(8.0));
    assert_eq!(turn(&mut studio, 2, 60)[1], Some(4.0));
    // A pad goes from one end to the other.
    studio.act(Command::Perform(Gesture::Switch(1)));
    wait(&mut studio, &room);
    assert_eq!(studio.now().unwrap().controls[1], Some(8.0));
    studio.act(Command::Perform(Gesture::Switch(1)));
    wait(&mut studio, &room);
    assert_eq!(studio.now().unwrap().controls[1], Some(1.0));
}

/// A lane without a binding keeps its place in the song and on the screen.
#[test]
fn a_quiet_lane_before_a_plugin_setting_keeps_both_values_in_view() {
    let mut song = song();
    song.controls.push(project::Control {
        name: "Warmth".into(),
        turns: Address::new(song.tracks[1].devices[1].id, "warmth"),
        steps: vec![Step::new(q(0, 1), 1.0)],
        ..project::Control::default()
    });
    let room = Rehearsal::default();
    let rack = Understudies::of(&[("Sweep", false)], &[]);
    let mut studio = Studio::new(song, Box::new(room.clone())).with(Box::new(rack.clone()));
    let cutoff = setting(&studio, "Cutoff");
    rack.turn(Format::Clap, "Sweep", cutoff.id, 440.0);
    studio.act(automate(&cutoff));
    studio.act(Command::Play);
    wait(&mut studio, &room);
    assert_eq!(studio.problem(), None);
    assert_eq!(studio.now().unwrap().controls, [Some(1.0), Some(440.0)]);
    assert_eq!(studio.knob(0).name, "Warmth");
    assert_eq!(studio.knob(1), cutoff);
    assert_eq!(studio.control_words(1, 440.0), "440 Hz");
}

#[test]
fn only_a_recognised_switch_calls_half_on() {
    use project::{Control, What};

    let mut song = jam();
    let on = song.controls[0].clone();
    for what in [What::Number(0), What::Name("warmth".into())] {
        song.controls.push(Control {
            turns: Address {
                what,
                ..on.turns.clone()
            },
            steps: vec![Step::new(Quarters::ZERO, -2.0), Step::new(q(4, 1), 3.0)],
            ..Control::default()
        });
    }
    let studio = Studio::new(song, Box::new(Rehearsal::default()));
    assert_eq!(studio.control_words(0, 0.5), "On");
    assert_eq!(studio.control_words(0, 0.25), "Off");
    for lane in [1, 2] {
        let knob = studio.knob(lane);
        assert_eq!(knob.steps, 0);
        assert_eq!(knob.least.to_bits(), (-2_f64).to_bits());
        assert_eq!(knob.most.to_bits(), 3_f64.to_bits());
        assert_eq!(studio.control_words(lane, 0.5), "0.5 inactive");
        assert_eq!(
            studio.understand(lane, "-0.75").unwrap().to_bits(),
            (-0.75f64).to_bits()
        );
    }
}

#[test]
fn turning_inside_a_line_sets_the_value_at_start() {
    let (mut studio, _room, _) = studio();
    let cutoff = setting(&studio, "Cutoff");
    studio.act(automate(&cutoff));
    let control = studio.project().controls[0].id;
    for point in [Step::line(q(0, 1), 100.0), Step::new(q(8, 1), 900.0)] {
        studio.act(Command::Edit(Edit::Lane {
            control,
            edit: LaneEdit::Add(point),
        }));
    }
    studio.act(Command::StartAt(q(4, 1)));
    assert_eq!(studio.control_value(0), Some(500.0));
    let before = studio.project().clone();
    let turn = |value| Command::Turn { control: 0, value };
    studio.act(turn(500.0));
    assert_eq!(studio.project(), &before, "no movement");
    for value in [300.0, 100.0] {
        studio.act(turn(value));
        assert_eq!(studio.control_value(0), Some(value));
        let opened = Project::from_text(&studio.project().to_text()).unwrap();
        let lane = &opened.controls[0];
        assert_eq!(lane.steps.len(), 4);
        assert_eq!(lane.value_at(q(2, 1)), Some(300.0));
        assert_eq!(lane.value_at(q(4, 1)), Some(value));
        assert_eq!(lane.value_at(q(6, 1)), Some(value.midpoint(900.0)));
        assert_eq!(lane.value_at(q(8, 1)), Some(900.0));
        studio.act(turn(700.0));
        assert_eq!(studio.project().controls[0].steps.len(), 4);
        assert_eq!(studio.control_value(0), Some(700.0));
        studio.act(Command::Undo);
        assert_eq!(studio.control_value(0), Some(value));
        studio.act(Command::Undo);
        assert_eq!(studio.project(), &before);
    }
}

#[test]
fn an_integer_turn_reaches_the_same_step_after_a_plugin_truncates_it() {
    let knob = Setting {
        least: -3.0,
        most: 3.0,
        steps: 6,
        ..Setting::default()
    };
    assert_eq!(
        knob.at(knob.share(1.0)).trunc().to_bits(),
        1.0_f64.to_bits()
    );
    for least in -64_i32..=64 {
        for steps in [1, 3, 6, 17, 127] {
            let knob = Setting {
                least: f64::from(least),
                most: f64::from(least + steps),
                steps: u32::try_from(steps).unwrap(),
                ..Setting::default()
            };
            for index in 0..=steps {
                let value = f64::from(least + index);
                assert_eq!(knob.at(knob.share(value)).to_bits(), value.to_bits());
            }
        }
    }
}
