//! The click that goes along with a song that is played live.

use std::sync::LazyLock;

use headless::{FADE, Frame, Player, Rig, Setup, Stage, Which, build};
use project::{Clip, Device, Id, MeterChange, Note, Placement, Project, TempoPoint, Track};
use serde_json::{Value, json};
use timing::{Loop, Quarters};

const RATE: u32 = 48_000;

const LIVE: Setup = Setup {
    ahead: 2_400,
    from: Quarters::ZERO,
    looping: None,
    warm_up: Some(480_000),
    engine: Which::Live,
};

/// Every buffer that somebody can choose, one that no other divides, and one that is
/// longer than what an engine renders at once.
const LENGTHS: [usize; 8] = [32, 64, 128, 256, 512, 1_024, 37, 2_500];

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn device(kind: &str, settings: &Value) -> Device {
    Device::new(kind, settings.as_object().cloned().unwrap_or_default())
}

/// The same track in every version of the song.
static TRACK: LazyLock<Id> = LazyLock::new(Id::new);

/// A bass that never rests, through an echo, heard this many frames late.
fn project(speed: i64, late: u32) -> Project {
    let note = |at, key| Note {
        at: q(at, 4),
        length: q(3, 4),
        key,
        ..Note::default()
    };
    let clip = Clip {
        length: q(4, 1),
        notes: vec![note(0, 29), note(3, 41), note(6, 32), note(11, 36)],
        ..Clip::default()
    };
    let track = Track {
        id: *TRACK,
        placements: vec![Placement {
            clip: 0,
            at: q(0, 1),
            length: q(256, 1),
            offset: q(0, 1),
            ..Placement::default()
        }],
        devices: vec![
            device("bass", &json!({})),
            device("echo", &json!({ "beats": "3/4" })),
            device("lookahead", &json!({ "frames": late })),
        ],
        ..Track::default()
    };
    Project {
        speed: q(speed, 1),
        clips: vec![clip].into(),
        tracks: vec![track].into(),
        ..Project::default()
    }
}

/// The same without a note, so that a click is all there is to hear.
fn silent(mut project: Project) -> Project {
    project.tracks[0].placements.clear();
    project
}

fn rig(project: &Project) -> Rig {
    build(project, RATE).expect("it can be played").rig
}

struct Stand {
    player: Player,
    stage: Stage,
    heard: Vec<Frame>,
}

impl Stand {
    fn new(project: &Project, setup: Setup) -> Self {
        let song = project.song(RATE).expect("a valid song");
        let (player, stage) = Player::live(song, rig(project), setup).expect("it fits");
        Self {
            player,
            stage,
            heard: vec![],
        }
    }

    /// With the metronome on from the start.
    fn clicking(project: &Project, setup: Setup) -> Self {
        let stand = Self::new(project, setup);
        stand.player.metronome(true);
        stand
    }

    /// Play on until this many frames were heard, never more at once than `length`.
    fn play_to(&mut self, end: usize, length: usize) {
        while self.heard.len() < end {
            self.player.keep_up().expect("nothing goes wrong");
            let mut block = vec![[0.0; 2]; (end - self.heard.len()).min(length)];
            self.stage.play(&mut block);
            self.heard.extend(block);
        }
        assert_eq!(self.player.health(), engine::Health::default());
    }
}

fn is_silent(frame: Frame) -> bool {
    frame.iter().all(|side| side.abs() <= 0.0)
}

/// Where sound begins after silence. A click is silent in no more than one frame at once.
fn clicks(heard: &[Frame]) -> Vec<usize> {
    let mut quiet = 2;
    let mut found = vec![];
    for (at, frame) in heard.iter().enumerate() {
        if is_silent(*frame) {
            quiet += 1;
        } else {
            if quiet > 1 {
                found.push(at);
            }
            quiet = 0;
        }
    }
    found
}

/// How often it goes from one side to the other in this many frames from there on.
fn turns(heard: &[Frame], from: usize, frames: usize) -> usize {
    let part = heard[from..from + frames].windows(2);
    part.filter(|pair| (pair[0][0] < 0.0) != (pair[1][0] < 0.0))
        .count()
}

/// The first frame that isn't what it was, with this added to it.
fn differs(heard: &[Frame], was: &[Frame], added: &[Frame]) -> Option<usize> {
    assert_eq!((heard.len(), was.len()), (added.len(), added.len()));
    let mut frames = heard.iter().zip(was).zip(added);
    frames.position(|((heard, was), added)| {
        let expected = if is_silent(*added) {
            *was
        } else {
            [was[0] + added[0], was[1] + added[1]]
        };
        heard.map(f32::to_bits) != expected.map(f32::to_bits)
    })
}

/// A song without a note, how it is played, and where its clicks should be.
struct Case {
    project: Project,
    setup: Setup,
    beats: Vec<usize>,
}

/// The first whole number at or after a fraction.
const fn up(top: usize, bottom: usize) -> usize {
    top.div_ceil(bottom)
}

fn cases() -> Vec<Case> {
    let point = |beat, speed, ramp| TempoPoint {
        at: q(beat, 1),
        speed: q(speed, 1),
        ramp,
    };
    let meter = |bar, beats, unit| MeterChange { bar, beats, unit };
    let mut all = vec![
        // A beat lasts 480,000 / 29 frames.
        Case {
            project: project(174, 0),
            setup: LIVE,
            beats: (0..12).map(|beat| up(beat * 480_000, 29)).collect(),
        },
        // All of it is heard 1,700 frames late, and nudging the track by 10 ms makes that
        // 480 more.
        Case {
            project: project(174, 1_700),
            setup: LIVE,
            beats: (0..12).map(|beat| 1_700 + up(beat * 480_000, 29)).collect(),
        },
    ];
    let mut early = project(174, 1_700);
    early.tracks[0].nudge_microseconds = -10_000;
    all.push(Case {
        project: early,
        setup: LIVE,
        beats: (0..12).map(|beat| 2_180 + up(beat * 480_000, 29)).collect(),
    });
    // 4 beats at 120, then faster and faster up to 240, which takes 64,000 frames for the
    // next 4, and then 12,000 for each. After b beats of the ramp it has lasted
    // 64,000 (√(1 + 3b/4) − 1): 20,664.04, 37,192.89 and 51,377.64.
    let mut ramp = project(120, 300);
    ramp.tempos = vec![point(4, 120, true), point(8, 240, false)];
    let beats = [
        0, 24_000, 48_000, 72_000, 96_000, 116_665, 133_193, 147_378, 160_000, 172_000, 184_000,
    ];
    all.push(Case {
        project: ramp,
        setup: LIVE,
        beats: beats.map(|at| at + 300).into(),
    });
    // A bar of 3/4, two of 7/8, and then halves.
    let mut bars = project(120, 300);
    bars.meters = vec![meter(0, 3, 4), meter(1, 7, 8), meter(3, 2, 2)];
    let quarters = (0..3).map(|beat| beat * 24_000);
    let eighths = (0..14).map(|beat| 72_000 + beat * 12_000);
    let halves = (0..2).map(|beat| 240_000 + beat * 48_000);
    let beats = quarters.chain(eighths).chain(halves);
    all.push(Case {
        project: bars,
        setup: LIVE,
        beats: beats.map(|at| at + 300).collect(),
    });
    // Beats 1/2 to 4 again and again, so most passes end between two frames.
    let pass = |pass: usize| (0..3).map(move |beat| up((9 + 7 * pass + 2 * beat) * 240_000, 29));
    all.push(Case {
        project: project(174, 300),
        setup: Setup {
            looping: Loop::new(q(1, 2), q(4, 1)),
            ..LIVE
        },
        beats: (0..4)
            .map(|beat| up(beat * 480_000, 29))
            .chain((0..5).flat_map(pass))
            .map(|at| at + 300)
            .collect(),
    });
    // From the middle of beat 3, which is 60,000 frames into the song. The speakers have
    // to wait 30,000 for that. Beat 3 would have been in that time, and nobody hears it.
    all.push(Case {
        project: project(120, 30_000),
        setup: Setup {
            from: q(5, 2),
            ..LIVE
        },
        beats: (0..6).map(|beat| 42_000 + beat * 24_000).collect(),
    });
    // From a beat on.
    all.push(Case {
        project: project(174, 300),
        setup: Setup {
            from: q(5, 1),
            ..LIVE
        },
        beats: (5..12)
            .map(|beat| 300 + up(beat * 480_000, 29) - up(5 * 480_000, 29))
            .collect(),
    });
    all
}

#[test]
fn every_beat_clicks_on_the_very_frame_on_which_it_is_heard() {
    for (n, case) in cases().into_iter().enumerate() {
        let project = silent(case.project);
        // As long as the last click takes, which is less than any beat of these songs.
        let end = case.beats[case.beats.len() - 1] + 1_200;
        for length in LENGTHS {
            let mut stand = Stand::clicking(&project, case.setup);
            stand.play_to(end, length);
            assert_eq!(clicks(&stand.heard), case.beats, "case {n} by {length}");
        }
    }
}

/// Twice as high, and just as loud.
#[test]
fn the_first_beat_of_a_bar_sounds_different() {
    let mut project = silent(project(120, 0));
    project.meters = vec![MeterChange {
        bar: 0,
        beats: 3,
        unit: 4,
    }];
    let mut stand = Stand::clicking(&project, LIVE);
    stand.play_to(7 * 24_000, 512);
    for beat in 0..7 {
        let at = beat * 24_000;
        // Ten milliseconds of 2,000 or of 1,000 turns a second, each of which goes to
        // the other side twice.
        let expected = if beat % 3 == 0 { 40_i32 } else { 20 };
        let turns = i32::try_from(turns(&stand.heard, at, 480)).unwrap();
        assert!((turns - expected).abs() <= 1, "{turns} in beat {beat}");
        let click = stand.heard[at..at + 1_200].as_flattened();
        let peak = click
            .iter()
            .fold(0.0_f32, |peak, side| peak.max(side.abs()));
        // Both sides are the same.
        assert!((0.2..=0.25).contains(&peak), "{peak} in beat {beat}");
        assert!(
            click
                .chunks(2)
                .all(|sides| sides[0].to_bits() == sides[1].to_bits())
        );
    }
}

/// It is only added. What the song plays doesn't change by one bit.
#[test]
fn the_song_sounds_the_same_under_it() {
    for (n, case) in cases().into_iter().enumerate() {
        let end = case.beats[case.beats.len() - 1] + 5_000;
        let play = |project: &Project, is_on: bool| {
            let mut stand = Stand::new(project, case.setup);
            stand.player.metronome(is_on);
            stand.play_to(end, 480);
            stand.heard
        };
        let without = play(&case.project, false);
        let with = play(&case.project, true);
        let only = play(&silent(case.project), true);
        let loud = without.iter().filter(|&&frame| !is_silent(frame)).count();
        assert!(loud > end / 2, "there is something to compare");
        assert_eq!(differs(&with, &without, &only), None, "case {n}");
    }
}

/// The new devices make everything later or earlier inside, and nobody hears that. Clicks
/// stay where they are, and one that begins or rings while the devices change is whole.
#[test]
fn clicks_stay_on_the_beat_while_the_latency_changes() {
    // A 32nd lasts 900 frames.
    let song = |late| {
        let mut project = silent(project(400, late));
        project.meters = vec![MeterChange {
            bar: 0,
            beats: 5,
            unit: 32,
        }];
        project
    };
    for (first, then) in [(0, 1_700), (6_144, 40), (300, 300)] {
        let end = 60_000;
        let mut same = Stand::clicking(&song(first), LIVE);
        same.play_to(end, 64);
        // They follow each other so closely that one ends as the next begins.
        let steps = (0..60).map(|beat| first as usize + beat * 900);
        let level = |at: usize| same.heard[at][0].abs();
        assert!(
            steps
                .clone()
                .all(|at| at == 0 || at >= end || level(at) > 0.0)
        );
        let mut fading = 0;
        for wait in 0..40 {
            let mut stand = Stand::clicking(&song(first), LIVE);
            stand.play_to(9_600 + wait * 64, 64);
            stand.player.change(rig(&song(then))).unwrap();
            stand.play_to(end, 64);
            assert!(!stand.player.is_changing() && stand.player.refused().is_none());
            let at = stand.player.changed_at().expect("it has changed").get();
            // The fade begins with this frame of the song, and beats are 900 apart.
            fading += u32::from(900 - at % 900 < i64::from(FADE));
            let nothing = vec![[0.0; 2]; end];
            let wrong = differs(&stand.heard, &same.heard, &nothing);
            assert_eq!(wrong, None, "from {first} to {then} on {at}");
        }
        assert!(fading > 3, "only {fading} beats came while devices changed");
    }
}

/// Neither makes a sound of its own. The song goes on, on the same engine.
#[test]
fn it_is_turned_on_and_off_between_two_beats() {
    let project = project(120, 300);
    let end = 7 * 24_000;
    let play = |project: &Project, turns: &[(usize, bool)]| {
        let mut stand = Stand::new(project, LIVE);
        for &(at, is_on) in turns {
            stand.play_to(at, 64);
            stand.player.metronome(is_on);
        }
        stand.play_to(end, 64);
        assert_eq!(stand.player.changed_at(), None);
        stand.heard
    };
    let quiet = silent(project.clone());
    let always = play(&quiet, &[(0, true)]);
    // On a little after beat 2, off while beat 4 clicks, on again just before beat 6 and
    // off right after it began.
    let turns = [
        (24_400, true),
        (72_700, false),
        (120_256, true),
        (120_320, false),
    ];
    let clicking = play(&quiet, &turns);
    let expected = [2, 3, 5].map(|beat| 300 + beat * 24_000);
    assert_eq!(clicks(&clicking), expected);
    // Those that are heard are whole.
    for at in expected {
        assert_eq!(clicking[at..at + 1_200], always[at..at + 1_200]);
    }
    let without = play(&project, &[]);
    assert_eq!(differs(&play(&project, &turns), &without, &clicking), None);
}

#[test]
fn it_stops_with_the_song_and_then_the_stage_can_rest() {
    let project = silent(project(120, 300));
    let mut stand = Stand::clicking(&project, LIVE);
    stand.play_to(24_320, 64);
    stand.player.stop();
    stand.play_to(480_000, 480);
    // The last one had just begun, and is heard to its end.
    assert_eq!(clicks(&stand.heard), [300, 24_300]);
    assert_eq!(stand.heard[24_300..25_500], {
        let mut on = Stand::clicking(&project, LIVE);
        on.play_to(25_500, 64);
        on.heard[24_300..].to_vec()
    });
    assert!(stand.player.is_asleep());

    // A song that never started has no beats.
    let song = project.song(RATE).unwrap();
    let (mut player, mut stage) = Player::at_rest(&song, rig(&project), LIVE).unwrap();
    player.metronome(true);
    let mut heard = vec![[1.0; 2]; 200_000];
    for block in heard.chunks_mut(512) {
        player.keep_up().unwrap();
        stage.play(block);
    }
    assert_eq!(clicks(&heard), [0_usize; 0]);
    assert!(player.is_asleep());
}

/// However close together they come, each gives way to the next over 64 frames. One that
/// would come while another still does that is left out.
#[test]
fn clicks_give_way_to_each_other_and_never_pile_up() {
    let quiet = silent(project(174, 0));
    let mut alone = Stand::clicking(&quiet, LIVE);
    alone.play_to(48_000, 512);
    let click = |at: usize| &alone.heard[at..at + 1_200];
    let (first, other) = (click(0), click(16_552));
    // Each pass begins with beat 1. They last 258.62, 64.66 and 8.08 frames.
    for parts in [64, 256, 2_048] {
        let setup = Setup {
            looping: Loop::new(q(1, 1), q(1, 1).plus(q(1, parts)).unwrap()),
            ..LIVE
        };
        let (parts, end) = (parts as usize, 30_000);
        let mut stand = Stand::clicking(&quiet, setup);
        stand.play_to(end, 512);
        let (mut struck, mut fades_until) = (vec![(0, first)], 0);
        // One more than is heard, which the last has to give way to.
        for pass in 0.. {
            if struck[struck.len() - 1].0 >= end {
                break;
            }
            let at = up((parts + pass) * 480_000, 29 * parts);
            if at >= fades_until {
                let rings = at < struck[struck.len() - 1].0 + 1_200;
                fades_until = if rings { at + 64 } else { at };
                struck.push((at, other));
            }
        }
        let mut expected = vec![0.0_f32; end + 1_200];
        for pair in struck.windows(2) {
            let (at, next) = (pair[0].0, pair[1].0);
            for (n, frame) in (at..expected.len()).zip(pair[0].1) {
                // Of 64 parts, one fewer with every frame of the next.
                let over = u16::try_from((n + 1).saturating_sub(next).min(64)).unwrap();
                expected[n] += frame[0] * f32::from(64 - over) / 64.0;
            }
        }
        let far = stand
            .heard
            .iter()
            .zip(&expected)
            .position(|(heard, expected)| heard.iter().any(|side| (side - expected).abs() > 1e-6));
        assert_eq!(far, None, "1/{parts}");
        let sides = stand.heard.iter().flatten();
        let peak = sides.fold(0.0_f32, |peak, side| peak.max(side.abs()));
        assert!((0.2..=0.5).contains(&peak), "{peak} at 1/{parts}");
    }
}
