//! A scope shows a sound at the beat that it belongs to, also where the tempo or the time
//! signature changes, where a loop ends, and behind a device that is late.
//!
//! One click is put on one frame, and has to be in one column. Which one is worked out by a
//! playhead of its own, which is moved a frame at a time.

use std::collections::BTreeSet;

use engine::{Inputs, Now, Outputs, Processor};
use headless::{COLUMNS, Player, Rig, Seen, Setup, Stage, build};
use project::{Device, MeterChange, Project, Settings, TempoPoint, Track};
use timing::{Loop, Quarters, Transport};

const RATE: u32 = 48_000;

/// How late each device after the click is. All of it together is half a second.
const LATE: [u32; 3] = [480, 4_096, 20_000];

/// One frame of sound, so many frames after the song starts.
struct Click(i64);

impl Processor for Click {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        if now.transport == Transport::Stopped {
            return;
        }
        for out in outputs.audio(0) {
            if self.0 == 0 {
                *out = [1.0; 2];
            }
            self.0 -= 1;
        }
    }
}

/// A song, in numbers that a playhead of our own can read. Beats are quarter notes.
#[derive(Clone, Debug)]
struct Score {
    name: &'static str,
    /// The beat, the speed from there, and whether it goes evenly to the next one.
    tempos: Vec<(i64, i64, bool)>,
    /// The bar from which a bar has so many beats, and what part of a whole note each is.
    meters: Vec<(u32, u8, u8)>,
    looping: Option<(i64, i64)>,
}

/// All beats of a score are in these parts of one.
const PARTS: u32 = 16;

fn square(speed: f64) -> f64 {
    speed * speed
}

fn part(parts: i64) -> f64 {
    f64::from(i32::try_from(parts).expect("small")) / f64::from(PARTS)
}

fn exact(parts: i64) -> Quarters {
    Quarters::new(parts, PARTS).expect("a real fraction")
}

impl Score {
    /// The beat of each frame.
    fn beats(&self, frames: usize) -> Vec<f64> {
        let per_frame = |speed: i64| part(speed) * f64::from(PARTS) / 60.0 / f64::from(RATE);
        // The speed at a beat, how much it gains on each frame, and where that ends.
        let going = |beat: f64| {
            let at = self
                .tempos
                .iter()
                .rposition(|&(from, _, _)| part(from) <= beat);
            let (from, speed, ramps) = self.tempos[at.expect("the first is on beat 0")];
            let next = self.tempos.get(at.unwrap_or(0) + 1);
            let speed = per_frame(speed);
            let Some(&(to, then, _)) = next else {
                return (speed, 0.0, f64::INFINITY);
            };
            let gain = if ramps {
                (square(per_frame(then)) - square(speed)) / 2.0 / (part(to) - part(from))
            } else {
                0.0
            };
            let here = (square(speed) + 2.0 * gain * (beat - part(from))).sqrt();
            (here, gain, part(to))
        };
        let (mut beat, mut heard) = (0.0, vec![]);
        let (mut speed, mut gain, mut to) = going(beat);
        while heard.len() < frames {
            heard.push(beat);
            let mut left = 1.0;
            loop {
                let end = self.looping.map_or(f64::INFINITY, |(_, end)| part(end));
                let edge = to.min(end);
                let until = if gain == 0.0 {
                    (edge - beat) / speed
                } else {
                    ((square(speed) + 2.0 * gain * (edge - beat)).sqrt() - speed) / gain
                };
                // A frame that is on a change to the last digits is on it.
                if until > left + 1e-6 {
                    beat += speed * left + gain * left * left / 2.0;
                    speed += gain * left;
                    break;
                }
                left -= until;
                beat = edge;
                if let Some((start, _)) = self.looping.filter(|_| edge >= end) {
                    beat = part(start);
                }
                (speed, gain, to) = going(beat);
            }
        }
        heard
    }

    /// How far into its bar a beat is, in columns.
    fn column(&self, beat: f64) -> f64 {
        let (mut start, mut bar) = (0.0, 0);
        loop {
            let meter = self.meters.iter().rfind(|&&(from, _, _)| from <= bar);
            let length = meter.map_or(4.0, |&(_, beats, unit)| {
                f64::from(beats) * 4.0 / f64::from(unit)
            });
            if beat < start + length - 1e-9 {
                let columns = u32::try_from(COLUMNS).expect("small");
                return (beat - start) / length * f64::from(columns);
            }
            (start, bar) = (start + length, bar + 1);
        }
    }

    /// A track with a device that clicks, and others that are late.
    fn project(&self) -> Project {
        let late = |frames: u32| {
            let mut settings = Settings::new();
            settings.insert("frames".into(), frames.into());
            Device::new("lookahead", settings)
        };
        let clicks = Device::new("kick", Settings::new());
        let tempos = self.tempos.iter().map(|&(at, speed, ramp)| TempoPoint {
            at: exact(at),
            speed: Quarters::new(speed, 1).expect("a real speed"),
            ramp,
        });
        let meters = self.meters.iter();
        let meters = meters.map(|&(bar, beats, unit)| MeterChange { bar, beats, unit });
        let mut project = Project {
            tempos: tempos.collect(),
            meters: meters.collect(),
            tracks: vec![Track {
                devices: [clicks].into_iter().chain(LATE.map(late)).collect(),
                ..Track::default()
            }]
            .into(),
            ..Project::default()
        };
        project.tell_apart();
        project
    }

    /// In which columns a click is shown: of the track, of the mix, and behind each of the
    /// devices.
    fn shown(&self, click: usize, buffers: &[usize]) -> Vec<BTreeSet<u8>> {
        let project = self.project();
        let mut rig = rig(&project);
        let first = rig.outlets[0].1.index();
        rig.devices[first] = Box::new(Click(i64::try_from(click).expect("small")));
        let looping = self.looping;
        let setup = Setup {
            looping: looping.and_then(|(from, to)| Loop::new(exact(from), exact(to))),
            ..LIVE
        };
        let song = project.song(RATE).expect("it plays");
        let (mut player, mut stage) = Player::live(song, rig, setup).expect("it fits");
        watch(&player, &project);
        let mut shown = vec![BTreeSet::new(); 2 + 1 + LATE.len()];
        let mut left = click + player.wait().get() as usize + 1;
        for &buffer in buffers.iter().cycle() {
            play(&mut player, &mut stage, buffer.min(left));
            // The first devices are done with it long before the others.
            for (shown, seen) in shown.iter_mut().zip(seen(&player, &project)) {
                let columns = (0..).zip(seen.columns);
                let loud = columns.filter(|(_, [_, high])| *high > 0.5);
                shown.extend(loud.map(|(column, _)| column));
            }
            left -= buffer.min(left);
            if left == 0 {
                break;
            }
        }
        shown
    }
}

const LIVE: Setup = Setup {
    ahead: 2_400,
    from: Quarters::ZERO,
    looping: None,
    warm_up: None,
    engine: headless::Which::Live,
};

fn rig(project: &Project) -> Rig {
    build(project, RATE).expect("it plays").rig
}

fn play(player: &mut Player, stage: &mut Stage, frames: usize) {
    player.keep_up().expect("nothing goes wrong");
    stage.play(&mut vec![[0.0; 2]; frames]);
    assert_eq!(player.health(), engine::Health::default());
}

fn devices(project: &Project) -> impl Iterator<Item = u64> {
    project.tracks[0].devices.iter().map(|on| on.id.get())
}

fn watch(player: &Player, project: &Project) {
    let traces = player.traces();
    for id in devices(project) {
        traces.behind(id).expect("it is there").watch(true);
    }
}

fn seen(player: &Player, project: &Project) -> Vec<Seen> {
    let (traces, track) = (player.traces(), project.tracks[0].id.get());
    let strips = [Some(track), None].map(|strip| traces.of(strip).expect("it is there"));
    let taps = devices(project).map(|id| traces.behind(id).expect("it is there").trace());
    let all = strips.into_iter().chain(taps);
    let look = |trace| {
        let mut seen = Seen::default();
        seen.look(trace);
        seen
    };
    all.map(look).collect()
}

/// Songs, and the beat of each on which something changes.
fn scores() -> Vec<(Score, i64)> {
    let score = |name, tempos: &[_], meters: &[_], looping| Score {
        name,
        tempos: tempos.to_vec(),
        meters: meters.to_vec(),
        looping,
    };
    let four = [(0, 4, 4)];
    let steady = [(0, 120, false)];
    let jump = [(0, 120, false), (32, 180, false)];
    let up = [(0, 90, false), (32, 90, true), (64, 180, false)];
    let steep = [(0, 60, false), (32, 60, true), (34, 990, false)];
    let dive = [(0, 990, true), (128, 30, false)];
    // It changes eight times while the sound is in the last device.
    let steps = [120, 200, 90, 260, 150, 80, 300, 120, 240].into_iter();
    let steps: Vec<_> = (32..)
        .zip(steps)
        .map(|(at, speed)| (at, speed, false))
        .collect();
    let steps = [&steady[..], &steps].concat();
    vec![
        (score("a jump", &jump, &four, None), 32),
        (score("where a ramp begins", &up, &four, None), 32),
        (score("where a ramp ends", &up, &four, None), 64),
        (score("where a steep ramp begins", &steep, &four, None), 32),
        (score("where a steep ramp ends", &steep, &four, None), 34),
        (score("where it has slowed down", &dive, &four, None), 128),
        (score("many jumps", &steps, &four, None), 40),
        (
            score("another meter", &steady, &[(0, 4, 4), (1, 3, 4)], None),
            64,
        ),
        (
            score("short bars", &jump, &[(0, 7, 8), (2, 5, 16)], None),
            112,
        ),
        (
            score("a loop of three beats", &steady, &four, Some((0, 48))),
            48,
        ),
        (
            score("a loop across a jump", &jump, &four, Some((20, 52))),
            52,
        ),
        (score("a loop out of a ramp", &up, &four, Some((8, 50))), 50),
    ]
}

/// The playhead that everything else is held against, at frames that can be worked out on
/// paper.
#[test]
fn the_playhead_is_right() {
    let [jump, _, ramp] = [0, 1, 2].map(|score| scores()[score].0.clone());
    let close = |score: &Score, frame: usize, beat: f64| {
        let is = score.beats(frame + 1)[frame];
        assert!((is - beat).abs() < 1e-8, "{is} and not {beat}");
    };
    // Two beats take 48,000 frames, and one after that 16,000.
    close(&jump, 47_999, 2.0 - 1.0 / 24_000.0);
    close(&jump, 64_000, 3.0);
    // Two beats at 90 take 64,000 frames. The next two are at 135 in the mean, and take
    // 42,666 and two thirds. Half of that time goes from 90 to 135, which is 112.5 in the
    // mean, and covers 5/6 of a beat. The third of a frame that is left goes at 180.
    close(&ramp, 64_000, 2.0);
    close(
        &ramp,
        64_000 + 21_333,
        2.0 + 5.0 / 6.0 - 1.0 / 3.0 * 135.0 / 2_880_000.0,
    );
    close(&ramp, 106_667, 4.0 + 1.0 / 3.0 / 16_000.0);
}

#[test]
fn a_click_is_shown_on_its_beat_whatever_changes_around_it() {
    for (score, edge) in scores() {
        let beats = score.beats(200_000);
        let edge = if score.looping.is_some_and(|(_, end)| end == edge) {
            let back = beats.windows(2).position(|two| two[1] < two[0]);
            back.expect("it comes back") + 1
        } else {
            let there = beats.iter().position(|&beat| beat >= part(edge) - 1e-9);
            there.expect("it gets there")
        };
        // Before and after it, and some that come out of a device on the other side.
        for by in [-15_000, -3_000, -300, -1, 0, 1, 700, 3_000] {
            let click = edge.checked_add_signed(by).expect("it is not that early");
            // One that is on the edge of a column to the last digits is in it.
            let expected = score.column(beats[click]) + 1e-6;
            for buffers in [&[480][..], &[1_024, 37]] {
                let shown = score.shown(click, buffers);
                let is_there = shown.iter().all(|columns| {
                    let only = columns.first().filter(|_| columns.len() == 1);
                    only.is_some_and(|&column| {
                        (f64::from(column)..f64::from(column) + 1.0).contains(&expected)
                    })
                });
                let name = score.name;
                let what = || format!("{name}, {by} from {edge}: {expected} and not {shown:?}");
                assert!(is_there, "{}", what());
            }
        }
    }
}

/// There is always a bar to draw in, also where nothing goes on but keys.
#[test]
fn a_scope_goes_on_while_the_song_is_stopped() {
    let project = scores()[0].0.project();
    let song = project.song(RATE).expect("it plays");
    let (mut player, mut stage) = Player::live(song, rig(&project), LIVE).expect("it fits");
    watch(&player, &project);
    play(&mut player, &mut stage, 1_000);
    player.stop();
    player.stay_awake(true);
    // Whatever was on its way when it stopped is out by then.
    for _ in 0..60 {
        play(&mut player, &mut stage, 500);
    }
    let heads = |player: &Player| -> Vec<usize> {
        let seen = seen(player, &project).into_iter();
        seen.map(|seen| seen.head).collect()
    };
    let mut before = heads(&player);
    for _ in 0..COLUMNS {
        // At 120 beats in a minute that is a column.
        play(&mut player, &mut stage, 500);
        let after = heads(&player);
        let next: Vec<_> = before.iter().map(|head| (head + 1) % COLUMNS).collect();
        assert_eq!(after, next);
        before = after;
    }
}
