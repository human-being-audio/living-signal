//! The take belongs to the performance. The edit belongs to the current song.
mod common;
use common::{jam, q};
use project::{Edit, LaneEdit, Placement, Project, Region, Step};
use studio::{Buffer, Command, Gesture, Rehearsal, Studio, Venue};

fn performance() -> (Studio, Rehearsal) {
    let mut room = Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let mut studio = Studio::new(jam(), Box::new(room.clone()));
    studio.act(Command::Perform(Gesture::LaunchSlot { track: 0, row: 0 }));
    room.wait(96_000);
    studio.look();
    assert_eq!(studio.audio_health().frames, 256);
    studio.act(Command::Stop);
    room.wait(25_600);
    studio.look();
    assert!(studio.can_capture());
    (studio, room)
}

fn add(track: usize, at: i64) -> (Edit, Placement) {
    let p = Placement {
        clip: 3,
        at: q(at, 1),
        length: q(4, 1),
        ..Placement::default()
    };
    (
        Edit::Place {
            remove: vec![],
            add: vec![(track, p)],
        },
        p,
    )
}

#[test]
fn a_stopped_take_leaves_the_edits_that_came_later_on_both_tracks() {
    let (mut studio, _room) = performance();
    let (edit, drums) = add(0, 260);
    studio.act(Command::Edit(edit));
    let (edit, bass) = add(1, 260);
    studio.act(Command::Edit(edit));
    let point = Step::new(q(260, 1), 1.0);
    studio.act(Command::Edit(Edit::Lane {
        control: studio.project().controls[0].id,
        edit: LaneEdit::Add(point.clone()),
    }));
    let before = studio.project().clone();
    assert!(studio.can_capture());
    studio.act(Command::Capture);
    assert_eq!(studio.problem(), None);
    assert_eq!(studio.undo_name(), Some("Capture"));
    let check = |project: &Project| {
        assert_eq!(project.tracks[0].placements[0].clip, 2);
        assert!(
            project.tracks[0]
                .placements
                .iter()
                .any(|p| p.id == drums.id && *p == drums)
        );
        assert!(
            project.tracks[1]
                .placements
                .iter()
                .any(|p| p.id == bass.id && *p == bass)
        );
        assert_eq!(project.controls[0].steps, std::slice::from_ref(&point));
    };
    check(studio.project());
    check(&Project::from_text(&studio.project().to_text()).unwrap());
    studio.act(Command::Undo);
    assert_eq!(studio.project(), &before);
    studio.act(Command::Redo);
    check(studio.project());
}

#[test]
fn a_conflicting_placement_can_be_undone_before_retrying_capture() {
    let (mut studio, _room) = performance();
    let (edit, _) = add(0, 0);
    studio.act(Command::Edit(edit));
    let before = studio.project().to_text();
    let step = studio.undo_step();
    studio.act(Command::Capture);
    assert_eq!(studio.project().to_text(), before);
    assert_eq!(studio.undo_step(), step);
    assert!(studio.problem().is_some_and(|p| p.contains("Undo")));
    assert!(studio.can_capture());
    studio.act(Command::Undo);
    studio.act(Command::Capture);
    assert_eq!(studio.project().tracks[0].placements[0].clip, 2);
    assert_eq!(studio.undo_name(), Some("Capture"));
    assert!(!studio.can_capture());
}

#[test]
fn a_change_to_an_unplayed_track_is_kept_even_inside_the_recorded_time() {
    let (mut studio, _room) = performance();
    let (edit, _) = add(1, 0);
    studio.act(Command::Edit(edit));
    let before = studio.project().tracks[1].clone();
    studio.act(Command::Capture);
    assert_eq!(studio.problem(), None);
    assert_eq!(studio.project().tracks[0].placements[0].clip, 2);
    assert_eq!(studio.project().tracks[1], before);
}

/// Somebody launches the drop, and the bass a pass later. At 120 BPM a beat has 24,000
/// frames, and a launch waits for the next bar.
#[test]
fn each_pass_of_a_loop_has_what_was_launched_in_it() {
    let room = Rehearsal::default();
    let mut studio = Studio::new(jam(), Box::new(room.clone()));
    studio.act(Command::Edit(Edit::Loop(Region {
        at: q(4, 1),
        length: q(4, 1),
        on: true,
    })));
    studio.act(Command::Perform(Gesture::LaunchSlot { track: 0, row: 0 }));
    room.wait(9 * 24_000);
    studio.look();
    studio.act(Command::Perform(Gesture::LaunchSlot { track: 1, row: 0 }));
    room.wait(8 * 24_000);
    studio.look();
    studio.act(Command::Stop);
    room.wait(24_000);
    // Nobody has to wait for the passes to have the take.
    studio.look();
    let id = studio.takes().list[0].id;
    let passes = |studio: &Studio| studio.takes().list[0].passes.clone();
    while passes(&studio).is_empty() {
        std::thread::sleep(std::time::Duration::from_millis(1));
        studio.look();
    }
    let numbers: Vec<_> = passes(&studio).iter().map(|pass| pass.number).collect();
    assert_eq!(numbers, [3, 2, 1, 0]);
    let names = |song: &Project| {
        let name = |track: usize| {
            let mut placements = song.tracks[track].placements.iter();
            let at = placements.find(|p| p.at <= q(5, 1) && p.at.plus(p.length).unwrap() > q(5, 1));
            song.clips[at.expect("something").clip as usize]
                .name
                .clone()
        };
        [name(0), name(1)]
    };
    let before = names(studio.project());
    assert_eq!(before, ["Two step", "Long"]);
    let is_in_song = |studio: &Studio, number| {
        let mut passes = passes(studio).into_iter();
        passes
            .find(|pass| pass.number == number)
            .unwrap()
            .is_in_song
    };
    for (pass, are) in [(1, ["Drop", "Long"]), (2, ["Drop", "Reese"])] {
        studio.act(Command::CapturePass { take: id, pass });
        assert_eq!(studio.problem(), None);
        assert_eq!(names(studio.project()), are, "pass {pass}");
        // Neither has a clip of its own, so it goes by the step.
        assert!(is_in_song(&studio, pass) && !is_in_song(&studio, 3 - pass));
        studio.act(Command::Undo);
        assert_eq!(names(studio.project()), before);
        assert!(!is_in_song(&studio, pass));
        studio.act(Command::Redo);
        assert_eq!(names(studio.project()), are, "pass {pass}");
        assert!(is_in_song(&studio, pass));
        studio.act(Command::Undo);
    }
    assert_eq!(studio.takes().list.len(), 1);
}
