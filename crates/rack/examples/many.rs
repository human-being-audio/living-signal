//! What many plugins cost, each in a process of its own.
//!
//! ```sh
//! cargo build --release -p plugin-worker
//! cargo run --release -p rack --example many -- /path/to/a/plugin TRACKS EACH
//! ```
//!
//! Every track plays our bass through a few copies of one plugin. A plugin that
//! does next to nothing shows what the processes themselves cost.

#![expect(clippy::print_stdout, reason = "it is a report")]

use std::{
    env,
    error::Error,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use engine::{Crew, Outside};
use headless::{Session, Setup, build_with};
use plugins::{Plugin, Wanted, hurry, scan};
use project::{Clip, Device, Format, Note, Placement, Project, Settings, Track};
use timing::Quarters;

const RATE: u32 = 48_000;
const LONG: Duration = Duration::from_secs(20);

fn main() -> Result<(), Box<dyn Error>> {
    let own = env::current_exe()?;
    let built = own.parent().and_then(Path::parent);
    let worker = built.ok_or("there is no folder")?.join("plugin-worker");
    let mut arguments = env::args().skip(1);
    let path = PathBuf::from(arguments.next().ok_or("which plugin?")?);
    let mut number = || arguments.next().and_then(|text| text.parse::<usize>().ok());
    let (tracks, each) = (number().unwrap_or(8), number().unwrap_or(2));
    let found = scan(&worker, &path, LONG)?;
    let found = found.first().ok_or("there is nothing in it")?;
    let wanted = Wanted {
        path: &path,
        id: &found.id,
        rate: RATE,
        state: None,
        offline: false,
    };
    let start = |_| Plugin::start(&worker, &wanted, LONG);
    let plugins: Result<Vec<_>, _> = (0..tracks * each).map(start).collect();
    let plugins = plugins?;
    println!("{tracks} tracks with {each} of {} each", found.name);

    let song = song(tracks, each);
    let crew = Crew::new(3, 0.0);
    for helper in 0..crew.size() {
        let crew = Arc::clone(&crew);
        thread::spawn(move || {
            let _hurries = hurry(Duration::from_millis(3));
            crew.help(helper);
        });
    }
    let _hurries = hurry(Duration::from_millis(3));
    for block in [64, 128, 256, 512] {
        let outside: Vec<_> = plugins
            .iter()
            .map(|plugin| Arc::new(Outside::new(plugin.link(), 48_000)))
            .collect();
        let find = |track: usize, device: usize| {
            let plugin = device.checked_sub(1)? + track * each;
            outside.get(plugin).map(Arc::clone)
        };
        let rig = build_with(&song, RATE, &find)?.rig;
        let mut session = Session::new(song.song(RATE)?, rig, Setup::default())?;
        session.hire(&crew);
        let period = Duration::from_secs_f64(f64::from(block) / f64::from(RATE));
        let (mut times, mut next) = (vec![], Instant::now());
        for _ in 0..(RATE / block * 3) {
            next = Instant::now().max(next + period);
            thread::sleep(next.saturating_duration_since(Instant::now()));
            let began = Instant::now();
            session.render(block)?;
            times.push(began.elapsed().as_secs_f64() * 1e6);
        }
        // Everything is new to everyone in the first ones.
        let mut times = times.split_off(times.len() / 10);
        times.sort_by(f64::total_cmp);
        let share = |time: f64| time / period.as_secs_f64() / 1e4;
        let (middle, most) = (times[times.len() / 2], times[times.len() - 1]);
        let nearly = times[times.len() * 99 / 100];
        println!(
            "{block:4} frames, {:5} us: {middle:5.0} us ({:3.0}%), 99 in 100 within {nearly:5.0} ({:3.0}%), at most {most:5.0}",
            period.as_micros(),
            share(middle),
            share(nearly),
        );
    }
    Ok(())
}

fn song(tracks: usize, each: usize) -> Project {
    let clip = Clip {
        length: Quarters::whole(4),
        notes: vec![Note {
            length: Quarters::whole(1),
            key: 40,
            ..Note::default()
        }],
        ..Clip::default()
    };
    let track = |_| {
        let mut devices = vec![Device::new("bass", Settings::new())];
        devices.extend((0..each).map(|_| Device::plugin(Format::Clap, "", "", false)));
        Track {
            devices,
            placements: vec![Placement {
                clip: 0,
                at: Quarters::ZERO,
                length: Quarters::whole(64),
                offset: Quarters::ZERO,
                ..Placement::default()
            }],
            ..Track::default()
        }
    };
    Project {
        clips: vec![clip].into(),
        tracks: (0..tracks).map(track).collect(),
        ..Project::default()
    }
}
