//! Songs that change their tempo and their time signature, from the project to the
//! sound: performed on both engines, live, and into a file.

#[path = "tempos/chance.rs"]
mod chance;

use std::sync::LazyLock;

use headless::{
    Frame, Player, Quantize, Rig, Session, SessionError, Setup, Stage, Which, build, export,
};
use model::{Action, ClipId, Scene, Song};
use project::{
    Clip, Device, Id, MeterChange, Note, Placement, Project, Settings, TempoPoint, Track,
};
use timing::{Loop, Occurrence, Quarters, RenderFrame};

const RATE: u32 = 48_000;

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn hold(beat: i64, speed: i64) -> TempoPoint {
    TempoPoint {
        at: q(beat, 1),
        speed: q(speed, 1),
        ramp: false,
    }
}

fn ramp(beat: i64, speed: i64) -> TempoPoint {
    TempoPoint {
        ramp: true,
        ..hold(beat, speed)
    }
}

fn device(kind: &str, settings: &[(&str, serde_json::Value)]) -> Device {
    let settings = settings.iter();
    let settings = settings.map(|(name, value)| ((*name).to_owned(), value.clone()));
    Device::new(kind, settings.collect::<Settings>())
}

/// The same tracks in every version of the song.
static TRACKS: LazyLock<[Id; 2]> = LazyLock::new(|| [Id::new(), Id::new()]);

/// A kick on every beat, and a bass that nobody has nudged yet.
fn song(speed: i64, tempos: &[TempoPoint]) -> Project {
    let clip = |notes: &[(i64, i64, u8)]| Clip {
        length: q(4, 1),
        notes: notes
            .iter()
            .map(|&(at, length, key)| Note {
                at: q(at, 4),
                length: q(length, 4),
                key,
                ..Note::default()
            })
            .collect(),
        ..Clip::default()
    };
    let track = |name: &str, clip: u32, devices| Track {
        id: TRACKS[clip as usize],
        name: name.into(),
        placements: vec![Placement {
            clip,
            at: q(0, 1),
            length: q(256, 1),
            offset: q(0, 1),
            ..Placement::default()
        }],
        devices,
        ..Track::default()
    };
    Project {
        speed: q(speed, 1),
        tempos: tempos.to_vec(),
        clips: vec![
            clip(&[(0, 1, 36), (4, 1, 36), (8, 1, 36), (12, 1, 36)]),
            clip(&[(0, 6, 29), (6, 8, 32)]),
        ]
        .into(),
        tracks: vec![
            track("Drums", 0, vec![device("kick", &[])]),
            track(
                "Bass",
                1,
                vec![
                    device("bass", &[]),
                    device("lookahead", &[("frames", 1_000.into())]),
                    device("gate", &[]),
                    device("echo", &[("beats", "3/4".into())]),
                    device("ducker", &[("by", 0.into())]),
                ],
            ),
        ]
        .into(),
        ..Project::default()
    }
}

fn drums(speed: i64, tempos: &[TempoPoint]) -> Project {
    let mut project = song(speed, tempos);
    project.tracks.pop();
    project
}

fn played(project: &Project) -> Song {
    project.song(RATE).expect("it can be played")
}

fn rig(project: &Project) -> Rig {
    build(project, RATE).expect("it can be built").rig
}

/// What a song sounds like offline.
fn rendered(project: &Project, setup: Setup, sizes: &[u32], frames: usize) -> Vec<Frame> {
    let mut session = Session::new(played(project), rig(project), setup).expect("it fits");
    let mut sizes = sizes.iter().copied().cycle();
    while session.heard().len() < frames {
        session
            .render(sizes.next().expect("they go round"))
            .expect("nothing goes wrong");
    }
    let mut heard = session.heard();
    heard.truncate(frames);
    heard
}

fn assert_same(heard: &[Frame], expected: &[Frame], what: &str) {
    assert_eq!(heard.len(), expected.len(), "{what}");
    let bits = |frame: &Frame| frame.map(f32::to_bits);
    let differs = heard.iter().zip(expected);
    let differs = differs.map(|(a, b)| bits(a) == bits(b));
    let first = differs.enumerate().find(|(_, same)| !same);
    assert_eq!(first.map(|(frame, _)| frame), None, "{what}");
}

/// The frames on which a kick begins. It does so with exactly this sample, and never
/// comes back to it.
fn kicks(heard: &[Frame]) -> Vec<usize> {
    let begins = |frame: &Frame| frame[0].to_bits() == 0.7_f32.to_bits();
    let frames = heard.iter().enumerate();
    frames
        .filter(|(_, frame)| begins(frame))
        .map(|(at, _)| at)
        .collect()
}

#[test]
fn the_notes_are_on_their_beats_at_every_tempo() {
    // Two seconds for 4 beats, then 4 beats while it goes from 120 to 240, and on.
    let project = drums(120, &[ramp(4, 120), hold(8, 240)]);
    let heard = rendered(&project, Setup::default(), &[512], 200_000);
    // In the ramp a beat comes when 2t + 3t²/4 = n for t seconds, because it gains 2
    // beats a second within 4/3 of one.
    let up = [1.0_f64, 2.0, 3.0].map(|n| ((4.0 + 3.0 * n).sqrt() - 2.0) / 1.5);
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "a few seconds"
    )]
    let up = up.map(|t| (96_000.0 + t * 48_000.0).ceil() as usize);
    let expected = [
        &[0, 24_000, 48_000, 72_000, 96_000][..],
        &up,
        &[160_000, 172_000, 184_000, 196_000],
    ];
    assert_eq!(kicks(&heard), expected.concat());
}

#[test]
fn a_song_sounds_the_same_on_both_engines_and_in_any_blocks() {
    let mut project = song(
        150,
        &[
            ramp(3, 150),
            hold(6, 90),
            hold(9, 200),
            ramp(10, 200),
            hold(12, 130),
        ],
    );
    project.tracks[1].nudge_microseconds = -7_000;
    project.meters = vec![MeterChange {
        bar: 1,
        beats: 7,
        unit: 8,
    }];
    for looping in [
        None,
        Loop::new(q(2, 1), q(23, 2)),
        Loop::new(q(4, 1), q(7, 1)),
    ] {
        let setup = |engine| Setup {
            looping,
            engine,
            ..Setup::default()
        };
        let first = rendered(&project, setup(Which::Reference), &[1_024], 400_000);
        let loud = first.iter().filter(|frame| frame[0].abs() > 0.1);
        assert!(loud.count() > 20_000, "there is something to compare");
        for (engine, sizes) in [
            (Which::Live, &[256][..]),
            (Which::Reference, &[1, 1_000, 333]),
            (Which::Live, &[77, 1_024, 480]),
        ] {
            let heard = rendered(&project, setup(engine), sizes, 400_000);
            assert_same(&heard, &first, &format!("{looping:?}, {sizes:?}"));
        }
    }
}

const LIVE: Setup = Setup {
    ahead: 2_400,
    from: Quarters::ZERO,
    looping: None,
    warm_up: None,
    engine: Which::Live,
};

/// Someone who plays, and what was heard of it.
struct Stand {
    player: Player,
    stage: Stage,
    heard: Vec<Frame>,
}

impl Stand {
    fn new(project: &Project, setup: Setup) -> Self {
        let made = Player::live(played(project), rig(project), setup);
        let (player, stage) = made.expect("it fits");
        Self {
            player,
            stage,
            heard: vec![],
        }
    }

    fn play_to(&mut self, frames: usize) {
        while self.heard.len() < frames {
            self.player.keep_up().expect("nothing goes wrong");
            let mut block = vec![[0.0; 2]; (frames - self.heard.len()).min(480)];
            self.stage.play(&mut block);
            self.heard.extend(block);
        }
        assert_eq!(self.player.health(), engine::Health::default());
    }
}

/// Nothing gives away that it went differently before.
#[test]
fn a_tempo_that_changes_while_it_plays_sounds_as_if_it_had_been_written_so() {
    let before = song(120, &[hold(12, 150)]);
    let after = song(120, &[ramp(6, 120), hold(10, 190), hold(13, 140)]);
    let mut stand = Stand::new(&before, LIVE);
    // Beat 6 is heard after 144,000 frames.
    stand.play_to(130_000);
    stand.player.edit(played(&after)).unwrap();
    assert_eq!(stand.player.song(), &played(&after));
    stand.play_to(400_000);
    let expected = rendered(&after, Setup::default(), &[1_024], 400_000);
    assert_same(&stand.heard, &expected, "the new song from its beginning");

    // And back again, which is as good as the first.
    let mut stand = Stand::new(&before, LIVE);
    for (frames, project) in [(40_000, &after), (90_000, &before)] {
        stand.play_to(frames);
        stand.player.edit(played(project)).unwrap();
    }
    stand.play_to(400_000);
    let expected = rendered(&before, Setup::default(), &[1_024], 400_000);
    assert_same(&stand.heard, &expected, "the old song from its beginning");
}

#[test]
fn a_loop_takes_a_new_tempo_from_its_next_beat_on() {
    let before = drums(120, &[]);
    let looping = Loop::new(q(0, 1), q(4, 1));
    let mut stand = Stand::new(&before, Setup { looping, ..LIVE });
    // It has come round once, and is a little past its first beat.
    stand.play_to(100_000);
    stand
        .player
        .edit(played(&drums(120, &[hold(2, 240)])))
        .unwrap();
    stand.play_to(290_000);
    let expected = [
        [0, 24_000, 48_000, 72_000],
        [96_000, 120_000, 144_000, 156_000],
        [168_000, 192_000, 216_000, 228_000],
        [240_000, 264_000, 288_000, 0],
    ];
    assert_eq!(kicks(&stand.heard), expected.concat()[..15]);
    // The beat where it changed is behind it now, so it has to stop first.
    let refused = stand.player.edit(played(&drums(120, &[hold(1, 240)])));
    assert_eq!(refused, Err(SessionError::CannotFollow));
}

/// The first pass has four quarters of 24,000 frames. The second ends
/// with two of 12,000. Keep the desktop lead, warm-up and 256-frame callback.
#[test]
fn a_tempo_edited_on_the_second_pass_leaves_the_first_intact_in_the_export() {
    let mut project = drums(120, &[]);
    let setup = Setup {
        looping: Loop::new(q(0, 1), q(4, 1)),
        warm_up: Some(RATE * 10),
        ..LIVE
    };
    let mut stand = Stand::new(&project, setup);
    for block in 0..657 {
        if block == 391 {
            // Frame 100,096. The first pass ended at 96,000.
            project.tempos.push(hold(2, 240));
            stand.player.edit(played(&project)).unwrap();
        }
        stand.player.keep_up().unwrap();
        let mut heard = [[0.0; 2]; 256];
        stand.stage.play(&mut heard);
        stand.heard.extend(heard);
    }
    assert_eq!(stand.player.health(), engine::Health::default());
    let expected = [0, 24_000, 48_000, 72_000, 96_000, 120_000, 144_000, 156_000];
    assert_eq!(kicks(&stand.heard[..168_000]), expected);
    let captured = stand.player.capture(q(8, 1)).unwrap();
    let file = export(&captured, rig(&project), q(8, 1)).unwrap();
    assert_eq!(kicks(&file.mix), expected);
    let saved = project.with_take(&captured).to_text();
    let reopened = Project::from_text(&saved).unwrap();
    let file = export(&played(&reopened), rig(&reopened), q(8, 1)).unwrap();
    assert_eq!(kicks(&file.mix), expected);
}

#[test]
fn a_tempo_that_can_no_longer_change_is_refused_and_the_song_plays_on() {
    let before = song(120, &[ramp(4, 120), hold(8, 180)]);
    let mut stand = Stand::new(&before, LIVE);
    stand.play_to(60_000);
    for (tempos, why) in [
        (&[ramp(2, 120), hold(8, 180)][..], "beat 2 is on its way"),
        (&[ramp(4, 120), hold(8, 100)], "the echo has no room for it"),
    ] {
        let refused = stand.player.edit(played(&song(120, tempos)));
        assert_eq!(refused, Err(SessionError::CannotFollow), "{why}");
        let refused = stand.player.edit(played(&song(121, &[])));
        assert_eq!(refused, Err(SessionError::CannotFollow));
    }
    stand.play_to(120_000);
    // By now the ramp is under way, and it goes where it went.
    let other_end = song(120, &[ramp(4, 120), hold(9, 180)]);
    let refused = stand.player.edit(played(&other_end));
    assert_eq!(refused, Err(SessionError::CannotFollow));
    stand.play_to(300_000);
    let expected = rendered(&before, Setup::default(), &[1_024], 300_000);
    assert_same(&stand.heard, &expected, "nothing has changed");
    // Without anything that keeps a length in beats it can go as slow as it likes.
    let mut stand = Stand::new(&drums(120, &[]), LIVE);
    stand.play_to(40_000);
    stand
        .player
        .edit(played(&drums(120, &[hold(2, 1)])))
        .unwrap();
}

/// They are told how the song began and of everything that has changed since.
#[test]
fn devices_that_come_in_after_the_tempo_has_changed_go_with_it() {
    let before = song(120, &[]);
    let mut after = song(120, &[ramp(6, 120), hold(9, 160)]);
    let mut stand = Stand::new(&before, LIVE);
    stand.play_to(100_000);
    stand.player.edit(played(&after)).unwrap();
    stand.play_to(180_000);
    // The chain is longer, but no later, so that both can be compared.
    after.tracks[1].devices.push(device("gate", &[]));
    stand.player.change(rig(&after)).unwrap();
    while stand.player.is_changing() || stand.player.changed_at().is_none() {
        let next = stand.heard.len() + 480;
        stand.play_to(next);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let wait = stand.player.wait().get() as usize;
    let changed = stand.player.changed_at().unwrap().get();
    let changed = usize::try_from(changed).unwrap() + wait;
    stand.play_to(changed + 200_000);
    let end = stand.heard.len();
    let with = rendered(&after, Setup::default(), &[1_024], end);
    after.tracks[1].devices.pop();
    let without = rendered(&after, Setup::default(), &[1_024], end);
    assert_same(
        &stand.heard[..changed],
        &without[..changed],
        "the old devices",
    );
    let new = changed + headless::FADE as usize;
    assert_same(&stand.heard[new..], &with[new..], "the new ones");
}

#[test]
fn a_scene_lands_on_the_next_bar_of_its_time_signature() {
    let mut project = drums(120, &[]);
    // Bars at beats 0, 4, 7.5 and 11.
    project.meters = vec![MeterChange {
        bar: 1,
        beats: 7,
        unit: 8,
    }];
    let mut stand = Stand::new(&project, LIVE);
    let launch = |stand: &mut Stand| {
        let scene = Scene(vec![Action::Launch(ClipId::new(1))]);
        let landed = stand.player.launch(&scene, Quantize::Bar).unwrap();
        (landed.position, landed.frame)
    };
    let mut landed = vec![];
    for frames in [10_000, 100_000, 190_000] {
        stand.play_to(frames);
        landed.push(launch(&mut stand));
    }
    let expected = [(q(4, 1), 96_000), (q(15, 2), 180_000), (q(11, 1), 264_000)];
    let expected = expected.map(|(beat, frame)| (beat, RenderFrame::new(frame)));
    assert_eq!(landed, expected);
    // The bars can be others while it plays. What was launched stays on its beat.
    project.meters = vec![MeterChange {
        bar: 2,
        beats: 3,
        unit: 4,
    }];
    stand.player.edit(played(&project)).unwrap();
    let performance = stand.player.performance();
    assert_eq!(performance.queued(0).unwrap().at, q(11, 1));
    stand.play_to(270_000);
    // Bars at 0, 4, 8, 11, 14.
    assert_eq!(launch(&mut stand).0, q(14, 1));
}

#[test]
fn an_export_ends_where_the_last_beat_does() {
    let mut project = drums(120, &[hold(4, 60), ramp(6, 60), hold(8, 180)]);
    project.tracks[0].placements[0].length = q(12, 1);
    let done = export(&played(&project), rig(&project), q(12, 1)).unwrap();
    // 2 seconds, 2, then 2 beats at 120 on average in one, and 4 at 180 in 4/3.
    let end = 6 * 48_000 + 16_000;
    let found = kicks(&done.mix);
    assert_eq!(found[found.len() - 1], end - 16_000);
    assert!(
        (end..end + 48_000).contains(&done.mix.len()),
        "{}",
        done.mix.len()
    );
    assert_eq!(done.stems[0], done.mix);
}

#[test]
fn a_song_that_starts_part_way_is_the_rest_of_the_whole() {
    let project = drums(100, &[ramp(3, 100), hold(9, 170), hold(12, 80)]);
    let whole = rendered(&project, Setup::default(), &[1_024], 700_000);
    let song = played(&project);
    for beat in [q(5, 1), q(9, 1), q(43, 4)] {
        let from = song.tempo().frame_at(beat).unwrap().get();
        let from = usize::try_from(from).unwrap();
        let setup = Setup {
            from: beat,
            ..Setup::default()
        };
        let late = rendered(&project, setup, &[480], 400_000);
        // A kick that began before that is missing.
        let first = kicks(&late)[0];
        assert_same(
            &late[first..],
            &whole[from + first..from + 400_000],
            "from there on",
        );
        assert!(kicks(&whole).contains(&(from + first)));
    }
}

/// It goes at the tempo of the place where it stands, and stays there once stopped.
#[test]
fn at_rest_it_stays_as_fast_as_it_is_there() {
    let project = song(60, &[ramp(4, 60), hold(12, 180), hold(20, 90)]);
    let speed = |player: &Player| {
        let tempo = player.song().tempo();
        assert_eq!(tempo.points().len(), 1);
        tempo.slowest()
    };
    for (from, expected) in [(0, 60), (12, 180), (30, 90)] {
        let setup = Setup {
            from: q(from, 1),
            ..LIVE
        };
        let (player, _stage) = Player::at_rest(&played(&project), rig(&project), setup).unwrap();
        assert_eq!(speed(&player), q(expected, 1));
    }
    // 4 seconds up to beat 4, and 4 more for 8 beats at 120 on average.
    let mut stand = Stand::new(&project, LIVE);
    stand.play_to(480 * 600);
    stand.player.stop();
    // After 6 seconds it is halfway up, and gains 30 BPM a second.
    let stopped = speed(&stand.player);
    assert!(stopped >= q(120, 1) && stopped < q(121, 1), "{stopped:?}");
    // Its devices can still be changed, and keys fall where they are pressed.
    let clock = stand.player.from();
    stand.player.change(rig(&project)).unwrap();
    let next = stand.heard.len() + 48_000;
    stand.play_to(next);
    assert_eq!(stand.player.from(), clock);
    assert_eq!(clock, Occurrence::new(0));
}
