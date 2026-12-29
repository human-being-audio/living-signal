//! Cost of the live player at a loop and at a written crossfade, without a device.
//!
//! `cargo run --release -p headless --example seams -- 32`
//! measures 32 groups of 1,024 frames after 4,096 unmeasured frames per case.
//! An optional second argument selects a single profile, e.g. `join96`.
//! Samples and both callbacks are checked outside their separate timings.

#![expect(clippy::print_stdout, reason = "write the measurements as CSV")]

use std::{env, hint::black_box, time::Instant};

use headless::{Frame, Player, Setup, Stage, build_for};
use model::Speed;
use project::{Clip, Crossfade, Cut, Exact, Id, Placement, Project, Reading, Track};
use sound::Sound;
use timing::{Loop, Quarters};

const OUTPUT: u32 = 48_000;
const TRACKS: u32 = 64;
const WARM: usize = 4_096;
const FRAMES: u32 = 24_576;

#[derive(Clone, Copy)]
struct Profile {
    name: &'static str,
    input: u32,
    period: u32,
    /// A second cut after this many frames, with this many frames of overlap.
    join: Option<(u32, u32)>,
    normal: bool,
    variants: u32,
    transport: bool,
}

const fn case(name: &'static str, input: u32, period: u32, join: Option<(u32, u32)>) -> Profile {
    Profile {
        name,
        input,
        period,
        join,
        normal: false,
        variants: 1,
        transport: false,
    }
}

const PROFILES: &[Profile] = &[
    Profile {
        normal: true,
        ..case("plain", OUTPUT, 512, Some((256, 64)))
    },
    case("long44", 44_100, 2048, None),
    case("loop48", OUTPUT, 375, None),
    case("cuts48", OUTPUT, 128, None),
    case("tiny48", OUTPUT, 32, None),
    case("join44", 44_100, 512, Some((256, 64))),
    case("join48", OUTPUT, 512, Some((256, 64))),
    case("join96", 96_000, 512, Some((256, 64))),
    case("join192", 192_000, 512, Some((256, 64))),
    case("high96", 96_000, 512, Some((256, 64))),
    case("high192", 192_000, 512, Some((256, 64))),
    case("tight96", 96_000, 128, Some((64, 64))),
    case("wide96", 96_000, 517, Some((147, 298))),
    case("wide192", 192_000, 517, Some((147, 298))),
    Profile {
        variants: 8,
        ..case("many96", 96_000, 512, Some((256, 64)))
    },
    Profile {
        transport: true,
        ..case("return96", 96_000, 512, None)
    },
    Profile {
        transport: true,
        ..case("rolling96", 96_000, 128, None)
    },
    case("offset48", OUTPUT, 173, Some((79, 85))),
];

fn at(frames: u32) -> Quarters {
    Quarters::new(i64::from(frames), OUTPUT / 2).expect("at 120 bpm")
}

fn audio(rate: u32, track: u32) -> Sound {
    // Two independent sequences, kept separate from every other track.
    let mut bits = track + 1;
    let mut side = || {
        bits = bits.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (f32::from(u16::try_from(bits >> 16).expect("high half")) - 32_768.0) / 4_194_304.0
    };
    let original = Sound::new(rate, (0..FRAMES).map(|_| [side(), side()]).collect());
    if rate == OUTPUT {
        return original;
    }
    // Only the speed reader can turn this view into a non-silent output.
    let converted = (FRAMES * OUTPUT + rate / 2) / rate;
    Sound::new(OUTPUT, vec![[0.0; 2]; converted as usize]).with_original(original)
}

impl Profile {
    fn reading(self, sound: Id, index: u32, incoming: bool, variant: u32) -> Reading {
        let other = u32::from(incoming);
        let n = index * 2 + other;
        let speed = if self.normal {
            Speed::NORMAL
        } else if self.name.starts_with("high") {
            // Faster readings in a narrow range share a few large filter banks.
            Speed::new(1_900_001 + n * 787, 1_000_000).expect("in range")
        } else {
            // Distinct ratios spanning 0.500001 to 1.999998.
            Speed::new(500_001 + n * 11_811, 1_000_000).expect("in range")
        };
        let fade_in = if incoming {
            self.join.expect("written join").1
        } else {
            0
        };
        let lasts = |frames: u32| Exact::new(frames.into(), OUTPUT.into()).expect("a short time");
        let from = 11 + other * 73 + variant * 128;
        let to = from + FRAMES - 128 - variant * 128;
        Reading {
            to: Some(Exact::whole(to.into())),
            backwards: (index & 1) == other,
            speed,
            fade_in: lasts(fade_in),
            advance: lasts(other * 93),
            ..Reading::new(sound, from.into())
        }
    }

    fn clip(self, index: u32, sound: Id) -> Clip {
        // At 120 bpm a legal clip is at least 375 frames long. Pack shorter
        // runs as repeated cuts into one legal clip.
        let repeats = if self.transport {
            1
        } else {
            375_u32.div_ceil(self.period).max(self.variants)
        };
        let mut sounds = Vec::new();
        for i in 0..repeats {
            let shift = i * self.period;
            let variant = i % self.variants;
            let old = self.reading(sound, index, false, variant);
            let first = Cut {
                reading: old.clone(),
                at: at(shift),
                ..Cut::default()
            };
            sounds.push(first);
            if let Some((start, _)) = self.join {
                sounds.push(Cut {
                    reading: self.reading(sound, index, true, variant),
                    at: at(start + shift),
                    crossfade: Some(Box::new(Crossfade {
                        reading: old,
                        before: at(start),
                        unknown: serde_json::Map::new(),
                    })),
                    ..Cut::default()
                });
            }
        }
        Clip {
            id: Id::numbered(200 + u64::from(index)),
            length: at(if self.transport {
                2048
            } else {
                self.period * repeats
            }),
            sounds,
            ..Clip::default()
        }
    }

    fn song(self) -> (Project, Vec<Sound>) {
        let mut song = Project::default();
        let mut sounds = Vec::new();
        for index in 0..TRACKS {
            let id = Id::numbered(100 + u64::from(index));
            sounds.push(audio(self.input, index));
            song.sounds.push(project::Sound {
                id,
                rate: self.input,
                channels: 2,
                frames: u64::from(FRAMES),
                hash: format!("{:02x}", index + 1).repeat(32),
                file: format!("track-{index}.wav"),
                ..project::Sound::default()
            });
            song.clips.push(self.clip(index, id));
            let placement = Placement {
                id: Id::numbered(300 + u64::from(index)),
                clip: index,
                length: at(OUTPUT * 60),
                ..Placement::default()
            };
            song.tracks.push(Track {
                id: Id::numbered(400 + u64::from(index)),
                placements: vec![placement],
                ..Track::default()
            });
        }
        (song, sounds)
    }

    /// For aligned cases, separate callbacks that contain the seam from plain reading.
    fn region(self, start: usize, block: usize) -> usize {
        let period = self.period as usize;
        if !period.is_multiple_of(block)
            || self
                .join
                .is_some_and(|(cut, _)| !(cut as usize).is_multiple_of(block))
        {
            return 3;
        }
        let age = if self.transport { start - 256 } else { start } % period;
        if age < usize::from(headless::SOUND_FADE) {
            1
        } else if self
            .join
            .is_some_and(|(cut, fade)| (cut as usize..(cut + fade) as usize).contains(&age))
        {
            2
        } else {
            0
        }
    }
}

fn live(case: Profile, project: &Project, sounds: &[Sound]) -> (Player, Stage) {
    let find = |id: u64| {
        sounds
            .get(usize::try_from(id.checked_sub(100)?).ok()?)
            .cloned()
    };
    let rig = build_for(project, OUTPUT, None, (&|_, _| None, &find))
        .expect("live rig")
        .rig;
    assert_eq!(rig.reels.len(), TRACKS as usize);
    let setup = Setup {
        ahead: OUTPUT / 20,
        looping: if case.transport {
            Loop::new(at(256), at(256 + case.period))
        } else {
            None
        },
        warm_up: Some(OUTPUT * 10),
        ..Setup::default()
    };
    let (player, stage) =
        Player::live(project.song(OUTPUT).expect("valid"), rig, setup).expect("live");
    assert_eq!(player.wait().get(), 0);
    assert_eq!(player.from().get(), 0);
    (player, stage)
}

fn elapsed(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_nanos()).expect("short measurement")
}

fn signature(mut value: u64, samples: &[Frame]) -> u64 {
    for side in samples.iter().flatten() {
        assert!(side.is_finite());
        value = value.rotate_left(5) ^ u64::from(side.to_bits());
        value = value.wrapping_mul(0x100_0000_01b3);
    }
    value
}

fn profile(case: Profile, block: usize, groups: usize, project: &Project, sounds: &[Sound]) -> u64 {
    let start = Instant::now();
    let (mut player, mut stage) = live(case, project, sounds);
    let preparation = elapsed(start);
    let mut output = vec![[0.0; 2]; block];
    let mut observed = 0;
    let count = groups * 1024 / block;
    let mut times: [Vec<u64>; 5] = std::array::from_fn(|_| Vec::with_capacity(count));
    for frame in (0..WARM + groups * 1024).step_by(block) {
        let clock = Instant::now();
        player.keep_up().expect("on time");
        let scheduling = elapsed(clock);
        let clock = Instant::now();
        stage.play(black_box(&mut output));
        let duration = elapsed(clock);
        assert!(
            output.iter().flatten().any(|&sample| sample != 0.0),
            "missing audio at {frame}"
        );
        observed = signature(observed, &output);
        if frame >= WARM {
            times[case.region(frame, block)].push(duration);
            times[4].push(scheduling);
        }
    }
    assert_eq!(player.health(), engine::Health::default());
    assert_eq!(player.refused(), None);
    let labels = ["steady", "restart", "join", "mixed", "scheduler"];
    for (mut series, where_) in times.into_iter().zip(labels) {
        if series.is_empty() {
            continue;
        }
        series.sort_unstable();
        let n = series.len();
        let percentile = |p: usize| series[(n * p).div_ceil(100) - 1];
        let overruns = series
            .iter()
            .filter(|&&ns| ns * u64::from(OUTPUT) > block as u64 * 1_000_000_000)
            .count();
        println!(
            "{},{block},{where_},{n},{},{},{},{},{overruns},{preparation},{observed:016x}",
            case.name,
            percentile(50),
            percentile(95),
            percentile(99),
            series[n - 1]
        );
    }
    observed
}

fn main() {
    let mut args = env::args().skip(1);
    let groups = args
        .next()
        .map_or(32, |s| s.parse::<usize>().expect("group count"));
    assert!((1..=2_000).contains(&groups));
    let only = args.next();
    println!("case,block,region,n,median_ns,p95_ns,p99_ns,max_ns,overruns,setup_ns,signature");
    for &case in PROFILES {
        if only.as_deref().is_some_and(|name| name != case.name) {
            continue;
        }
        let (project, sounds) = case.song();
        // Exclude cold bank construction from both callback and warm setup.
        drop(live(case, &project, &sounds));
        let play = |block| profile(case, block, groups, &project, &sounds);
        assert_eq!(play(64), play(256), "{}", case.name);
    }
}
