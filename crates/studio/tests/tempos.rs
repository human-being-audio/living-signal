//! Tempos and time signatures as they are edited and heard in a studio.

mod common;

use common::{jam, q};
use project::{Device, Edit, MeterChange, Project, Settings, TempoEdit, TempoPoint};
use studio::{Command, Gesture, Rehearsal, Studio, place, span};
use timing::{Meter, Quarters};

/// Only the drums, whose clip has a kick at 0 and at 2 and a half beats of a bar. They
/// are heard at once.
fn drums() -> Project {
    let mut project = jam();
    project.tracks.pop();
    project.controls.clear();
    for scene in project.scenes.iter_mut() {
        scene.slots.truncate(1);
    }
    project
}

fn studio(project: Project) -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    (Studio::new(project, Box::new(room.clone())), room)
}

fn wait(studio: &mut Studio, room: &Rehearsal, frames: usize) {
    for _ in 0..frames / 480 {
        room.wait(480);
        studio.look();
    }
}

const fn hold(at: Quarters, speed: Quarters) -> TempoPoint {
    let ramp = false;
    TempoPoint { at, speed, ramp }
}

const fn ramp(at: Quarters, speed: Quarters) -> TempoPoint {
    let ramp = true;
    TempoPoint { at, speed, ramp }
}

const fn tempo(edit: TempoEdit) -> Command {
    Command::Edit(Edit::Tempo(edit))
}

const STOP_FIRST: &str = "The tempo can only change while the song is stopped";

/// The frames on which a kick begins. It does so with exactly this sample.
fn kicks(room: &Rehearsal) -> Vec<usize> {
    let heard = room.heard();
    let begins = heard.iter().enumerate();
    let begins = begins.filter(|(_, frame)| frame[0].to_bits() == 0.7_f32.to_bits());
    begins.map(|(at, _)| at).collect()
}

#[test]
fn the_speed_that_is_set_is_that_of_the_point_in_force() {
    let mut project = drums();
    project.tempos = vec![
        hold(q(8, 1), q(140, 1)),
        ramp(q(16, 1), q(90, 1)),
        hold(q(24, 1), q(180, 1)),
    ];
    let (mut studio, _room) = studio(project);
    let speeds = |studio: &Studio| -> Vec<Quarters> {
        let points = studio.project().tempo_points().into_iter();
        points.map(|point| point.speed).collect()
    };
    for (at, set, expected) in [
        (0, 121, [121, 140, 90, 180]),
        (7, 122, [122, 140, 90, 180]),
        (8, 141, [122, 141, 90, 180]),
        (99, 181, [122, 141, 90, 181]),
        (20, 91, [122, 141, 91, 181]),
    ] {
        studio.act(Command::StartAt(q(at, 1)));
        studio.act(Command::Tempo(q(set, 1)));
        assert_eq!(studio.problem(), None);
        assert_eq!(speeds(&studio), expected.map(|speed| q(speed, 1)));
        assert_eq!(studio.undo_name(), Some("Tempo"));
    }
    // It says how fast it goes there, which in a ramp is something in between.
    let mut says = |at| {
        studio.act(Command::StartAt(at));
        studio.speed()
    };
    assert_eq!(
        [0, 8, 16, 24, 40].map(|at| says(q(at, 1))),
        [122, 141, 91, 181, 181].map(|v| q(v, 1))
    );
    let inside = says(q(20, 1));
    assert!(inside > q(130, 1) && inside < q(150, 1), "{inside:?}");
}

/// At 120 BPM a beat is 24,000 frames, so a bar is 96,000.
#[test]
fn a_point_that_is_still_ahead_can_be_put_in_while_the_song_plays() {
    let (mut studio, room) = studio(drums());
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    studio.act(tempo(TempoEdit::Add(hold(q(4, 1), q(240, 1)))));
    assert_eq!(studio.problem(), None);
    wait(&mut studio, &room, 192_000);
    let expected = [
        0, 60_000, 96_000, 126_000, 144_000, 174_000, 192_000, 222_000,
    ];
    assert_eq!(kicks(&room), expected);
    assert_eq!(studio.speed(), q(240, 1));
    // That has been played.
    let before = studio.project().clone();
    studio.act(tempo(TempoEdit::Remove(1)));
    assert_eq!(studio.problem(), Some(STOP_FIRST));
    studio.act(Command::Tempo(q(200, 1)));
    assert_eq!(
        studio.problem(),
        Some(STOP_FIRST),
        "nor can what it goes at"
    );
    studio.act(Command::Undo);
    assert_eq!(studio.project(), &before);
    studio.act(Command::Dismiss);
    // Notes can still be edited, and what is ahead can still move.
    studio.act(tempo(TempoEdit::Add(ramp(q(40, 1), q(240, 1)))));
    studio.act(Command::Edit(Edit::AddScene));
    assert_eq!(
        (studio.problem(), studio.undo_name()),
        (None, Some("Add scene"))
    );
    studio.act(Command::Undo);
    studio.act(Command::Undo);
    assert_eq!((studio.problem(), studio.project()), (None, &before));
    studio.act(Command::Stop);
    studio.act(tempo(TempoEdit::Remove(1)));
    assert_eq!((studio.problem(), studio.project().tempos.len()), (None, 0));
}

/// Wherever it is in a loop, an edit is either heard or refused, and never lost.
#[test]
fn a_loop_goes_by_the_tempo_that_the_song_has() {
    for played in (100_800..240_000).step_by(4_800) {
        let mut project = drums();
        project.region.length = q(4, 1);
        project.region.on = true;
        let (mut studio, room) = studio(project);
        studio.act(Command::Play);
        wait(&mut studio, &room, played);
        studio.act(tempo(TempoEdit::Add(hold(q(2, 1), q(240, 1)))));
        let is_refused = studio.problem().is_some();
        assert_eq!(studio.project().tempos.len(), usize::from(!is_refused));
        // Beat 2 is at 144,000 the second time, and at 240,000 the third.
        match played {
            ..120_000 | 200_000..220_000 => assert!(!is_refused, "{played}"),
            140_000..180_000 => assert!(is_refused, "{played}"),
            _ => {}
        }
        wait(&mut studio, &room, 300_000);
        let begins: Vec<_> = kicks(&room).into_iter().take(5).collect();
        let is_faster = !is_refused && played < 144_000;
        let third = if is_faster { 168_000 } else { 192_000 };
        assert_eq!([begins[2], begins[4]], [96_000, third], "{played}");
        // Nothing else came of it.
        let said = studio.problem().is_some();
        assert_eq!(said, is_refused, "{:?}", studio.problem());
    }
}

/// If nobody has looked for so long that a change comes too late after all, the song
/// plays on as it was, and hears of everything else.
#[test]
fn a_change_that_is_overtaken_costs_nothing_but_itself() {
    let (mut studio, room) = studio(drums());
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    room.wait(96_000);
    studio.act(tempo(TempoEdit::Add(hold(q(4, 1), q(240, 1)))));
    assert_eq!(studio.problem(), None, "as far as anyone knows");
    wait(&mut studio, &room, 48_000);
    assert_eq!(studio.problem(), Some(STOP_FIRST));
    let expected = [0, 60_000, 96_000, 156_000];
    assert_eq!(kicks(&room), expected);
    let first = studio.project().tracks[0].placements[0];
    studio.act(Command::Edit(Edit::Place {
        remove: vec![(0, first)],
        add: vec![],
    }));
    wait(&mut studio, &room, 192_000);
    assert_eq!(
        kicks(&room),
        [0],
        "one was on its way, and then the clip is gone"
    );
    // The next time it is there from the beginning.
    studio.act(Command::Undo);
    studio.act(Command::Stop);
    studio.act(Command::Play);
    wait(&mut studio, &room, 192_000);
    let again = kicks(&room);
    assert_eq!(again[1] - again[0], 60_000);
    assert_eq!(again[3] - again[2], 30_000);
}

#[test]
fn an_echo_that_plays_has_only_so_much_room() {
    let mut project = drums();
    let echo = [("beats".to_owned(), "1/2".into())];
    project.tracks[0]
        .devices
        .push(Device::new("echo", echo.into_iter().collect::<Settings>()));
    let (mut studio, room) = studio(project);
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    let slower = tempo(TempoEdit::Add(hold(q(30, 1), q(90, 1))));
    studio.act(slower.clone());
    let why = "An echo can only get longer while the song is stopped";
    assert_eq!(studio.problem(), Some(why));
    assert_eq!(studio.project().tempos, []);
    studio.act(tempo(TempoEdit::Add(hold(q(20, 1), q(150, 1)))));
    assert_eq!(studio.problem(), Some(why), "until it has been seen");
    assert_eq!(studio.project().tempos.len(), 1);
    studio.act(Command::Stop);
    studio.act(Command::Dismiss);
    studio.act(slower);
    assert_eq!(studio.project().tempos.len(), 2);
    // Now there is room, also once what needs it is gone.
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    for command in [tempo(TempoEdit::Remove(2)), Command::Undo] {
        studio.act(command);
        assert_eq!(studio.problem(), None);
        wait(&mut studio, &room, 4_800);
    }
    assert_eq!(studio.project().tempos.len(), 2);
}

#[test]
fn bars_are_those_of_the_time_signatures() {
    let mut project = drums();
    let change = |bar, beats, unit| MeterChange { bar, beats, unit };
    project.meters = vec![change(0, 3, 4), change(2, 7, 8)];
    let (mut studio, room) = studio(project);
    // Bars at 0, 3, 6, 9.5 and 13.
    for (beat, words, short) in [
        (q(0, 1), "1.1.1", "1"),
        (q(4, 1), "2.2.1", "2.2"),
        (q(6, 1), "3.1.1", "3"),
        // The fourth eighth and a sixteenth.
        (q(31, 4), "3.4.2", "3.4.2"),
        (q(19, 2), "4.1.1", "4"),
        (q(-1, 1), "1.1.1", "1"),
    ] {
        assert_eq!(place(beat, studio.meters()), words);
        assert_eq!(studio.point(beat, false), short);
    }
    for (from, length, words) in [
        (q(3, 1), q(3, 1), "1 bar"),
        (q(3, 1), q(13, 2), "2 bars"),
        (q(6, 1), q(3, 1), "6 beats"),
        (q(0, 1), q(4, 1), "4 beats"),
        (q(1, 1), q(3, 1), "1 bar"),
    ] {
        assert_eq!(span(from, length, studio.meters()), words, "{from:?}");
    }
    // A scene lands on them.
    studio.act(Command::Play);
    wait(&mut studio, &room, 150_000);
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    wait(&mut studio, &room, 480);
    let next = studio.now().unwrap().tracks[0].next.unwrap();
    assert_eq!(next.at, q(19, 2));
    // They can change while it plays, and it stays on its beat.
    let meter = Meter::new(4, 4);
    studio.act(Command::Edit(Edit::Meter { bar: 2, meter }));
    assert_eq!(studio.problem(), None);
    wait(&mut studio, &room, 480);
    let next = studio.now().unwrap().tracks[0].next.unwrap();
    assert_eq!(next.at, q(19, 2));
    assert_eq!(studio.point(q(10, 1), false), "4");
}

/// The echo of a key that is pressed at rest comes as late as it would in the song.
#[test]
fn at_rest_everything_goes_at_the_tempo_of_the_start() {
    let mut project = drums();
    let echo = [("beats".to_owned(), "1".into())];
    project.tracks[0]
        .devices
        .push(Device::new("echo", echo.into_iter().collect::<Settings>()));
    project.tempos = vec![hold(q(16, 1), q(60, 1))];
    let (mut studio, room) = studio(project);
    let strikes = |studio: &mut Studio| {
        wait(studio, &room, 4_800);
        drop(room.heard());
        studio.act(Command::PlayOn(Some(0)));
        let velocity = touch::Velocity::USUAL;
        studio.controller().say(studio::Midi::NoteOn {
            channel: 0,
            key: 36,
            velocity,
        });
        wait(studio, &room, 96_000);
        let heard = room.heard();
        let begins = |level: f32| {
            let jumps = heard.windows(2);
            jumps
                .into_iter()
                .position(|pair| pair[1][0] - pair[0][0] > level)
        };
        let first = begins(0.6).expect("it is heard");
        let again = heard[first + 10_000..].windows(2);
        let again = again
            .into_iter()
            .position(|pair| pair[1][0] - pair[0][0] > 0.2);
        10_000 + again.expect("it comes back")
    };
    assert_eq!(strikes(&mut studio), 24_000);
    studio.act(Command::StartAt(q(20, 1)));
    assert_eq!(strikes(&mut studio), 48_000);
    studio.act(Command::Tempo(q(80, 1)));
    assert_eq!(strikes(&mut studio), 36_000);
}

#[test]
fn a_take_goes_into_a_song_that_keeps_its_tempo() {
    let mut project = drums();
    project.tempos = vec![ramp(q(1, 1), q(120, 1)), hold(q(3, 1), q(170, 1))];
    project.region.length = q(4, 1);
    project.region.on = true;
    // The second scene stops it.
    project.scenes[1].slots = vec![project::Slot::Stop];
    let (mut studio, room) = studio(project);
    studio.act(Command::Play);
    wait(&mut studio, &room, 48_000);
    studio.act(Command::Perform(Gesture::LaunchScene(1)));
    wait(&mut studio, &room, 240_000);
    let before = studio.project().clone();
    studio.act(Command::Capture);
    wait(&mut studio, &room, 960);
    assert_eq!(
        (studio.problem(), studio.undo_name()),
        (None, Some("Capture"))
    );
    let after = studio.project();
    assert_eq!((after.speed, &after.tempos), (before.speed, &before.tempos));
    assert_ne!(after.tracks[0].placements, before.tracks[0].placements);
}
