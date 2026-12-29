//! What can be seen of a sound is what was heard of it, at its place in the bar.

use headless::{COLUMNS, Frame, Player, Seen, Session, Setup, build};
use project::{Clip, Device, Note, Placement, Project, Settings, Track};
use timing::Quarters;

/// At 120 beats in a minute a bar is 96,000 frames, so a column is 500.
const COLUMN: usize = 500;

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

/// A line of the bass on each of these, which wait for so many frames.
fn song(late: &[u32]) -> Project {
    let note = |at: i64, key| Note {
        at: q(at, 4),
        length: q(3, 4),
        key,
        ..Note::default()
    };
    let track = |&frames: &u32| {
        let mut settings = Settings::new();
        settings.insert("frames".into(), frames.into());
        Track {
            devices: vec![
                Device::new("bass", Settings::new()),
                Device::new("lookahead", settings),
            ],
            placements: vec![Placement {
                length: q(64, 1),
                ..Placement::default()
            }],
            ..Track::default()
        }
    };
    let mut project = Project {
        clips: vec![Clip {
            length: q(4, 1),
            notes: vec![note(0, 40), note(5, 45), note(11, 38)],
            ..Clip::default()
        }]
        .into(),
        tracks: late.iter().map(track).collect(),
        ..Project::default()
    };
    project.tell_apart();
    project
}

/// What the columns of a bar have to be, from what was heard.
fn drawn(heard: &[Frame]) -> Vec<[f32; 2]> {
    let ends = |frames: &[Frame]| {
        let sides = frames.iter().flatten();
        sides.fold([0.0_f32; 2], |[low, high], &side| {
            [low.min(side), high.max(side)]
        })
    };
    heard.chunks(COLUMN).map(ends).collect()
}

#[test]
fn a_trace_is_the_last_bar_as_it_was_heard() {
    let project = song(&[0, 1_777]);
    let rig = build(&project, 48_000).expect("it plays").rig;
    let levels = rig.levels.clone();
    let song = project.song(48_000).expect("it plays");
    let mut session = Session::new(song, rig, Setup::default()).expect("it fits");
    let wait = session.wait().get() as usize;
    let mut seen = [Seen::default(), Seen::default(), Seen::default()];
    // A bar and a half, in blocks that have nothing to do with columns.
    let (mut left, mut looks) = (wait + 144_000, 0);
    while left > 0 {
        let block = left.min(731);
        session.render(u32::try_from(block).unwrap()).unwrap();
        left -= block;
        for (number, seen) in seen.iter_mut().enumerate() {
            seen.look(levels.trace(number).expect("there is one for each"));
        }
        looks += 1;
    }
    assert!(looks > 100);
    let heard = &session.heard()[wait..];
    let (first, second) = (drawn(&heard[..96_000]), drawn(&heard[96_000..]));
    // The mix is after the tracks.
    let mix = &seen[2];
    assert_eq!(mix.head, COLUMNS / 2 - 1);
    assert_eq!(mix.columns[..96], second[..]);
    assert_eq!(mix.columns[96..], first[96..]);
    assert!(mix.columns.iter().any(|[_, high]| *high > 0.1));
    // However long one of them waits, both are drawn in the same place.
    assert_eq!(seen[0].columns, seen[1].columns);
}

/// Who looks at other devices from now on keeps what was seen of those before, until it is
/// drawn over.
#[test]
fn what_was_seen_stays_until_it_is_drawn_over() {
    let trace = |frames: u32| {
        let project = song(&[0]);
        let rig = build(&project, 48_000).expect("it plays").rig;
        let levels = rig.levels.clone();
        let song = project.song(48_000).expect("it plays");
        let mut session = Session::new(song, rig, Setup::default()).expect("it fits");
        for _ in 0..frames / 1_000 {
            session.render(1_000).unwrap();
        }
        levels
    };
    let (long, short) = (trace(96_000), trace(48_000));
    let mut seen = Seen::default();
    assert!(seen.look(long.trace(0).unwrap()));
    assert!(!seen.look(long.trace(0).unwrap()), "nothing is new");
    let before = seen.clone();
    seen.switch(short.trace(0).unwrap());
    seen.look(short.trace(0).unwrap());
    assert_eq!(seen.columns, before.columns);
    assert_eq!(seen.head, COLUMNS / 2 - 1);
}

/// Behind every device there is a trace, while somebody looks at it. The sound is in the same
/// place of the bar in all of them, although one of them only has it later.
#[test]
fn the_sound_can_be_seen_behind_each_device() {
    let project = song(&[1_777]);
    let ids: Vec<_> = project.tracks[0]
        .devices
        .iter()
        .map(|on| on.id.get())
        .collect();
    let rig = build(&project, 48_000).expect("it plays").rig;
    let song = project.song(48_000).expect("it plays");
    let (mut player, mut stage) = Player::live(song, rig, Setup::default()).expect("it fits");
    let mut play = |player: &mut Player, blocks: usize| {
        for _ in 0..blocks {
            player.keep_up().expect("nothing goes wrong");
            stage.play(&mut [[0.0; 2]; 480]);
        }
    };
    let look = |player: &Player, id: u64| {
        let mut seen = Seen::default();
        let traces = player.traces();
        let trace = traces.behind(id).expect("there is one for each");
        seen.look(trace.trace());
        (seen, trace.is_watched())
    };
    play(&mut player, 100);
    assert_eq!(
        look(&player, ids[0]),
        (Seen::default(), false),
        "nobody looks"
    );
    for &id in &ids {
        player.traces().behind(id).unwrap().watch(true);
    }
    // A bar has 200 blocks.
    play(&mut player, 300);
    let ((before, _), (after, _)) = (look(&player, ids[0]), look(&player, ids[1]));
    assert!(before.columns.iter().any(|[_, high]| *high > 0.1));
    // The last frame is number 191,999, in column 383. 1,777 before that is column 380,
    // which is not whole yet.
    assert_eq!((before.head + COLUMNS - after.head) % COLUMNS, 3);
    for back in 4..COLUMNS {
        let column = (before.head + COLUMNS - back) % COLUMNS;
        let (before, after) = (before.columns[column], after.columns[column]);
        for (before, after) in before.iter().zip(after) {
            assert!(
                (before - after).abs() < 0.05,
                "{back}: {before} and {after}"
            );
        }
    }
}
