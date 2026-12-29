//! Tries every plugin on this computer, each in a process of its own, and says
//! how it went. Nothing is played aloud.
//!
//! ```sh
//! cargo build --release -p plugin-worker
//! cargo run --release -p rack --example installed -- [PART OF A NAME] [WHICH] [OF HOW MANY]
//! ```

#![expect(clippy::print_stdout, reason = "it is a report")]

use std::{
    env,
    error::Error,
    path::Path,
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

use engine::{Frame, Piece, Place, Remote, Told, What};
use plugins::{Found, Plugin, Wanted, scan};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
const LONG: Duration = Duration::from_secs(20);

/// How many plugins of one file are tried.
const EACH: usize = 3;

fn main() -> Result<(), Box<dyn Error>> {
    // Examples are built one folder further down.
    let own = env::current_exe()?;
    let built = own.parent().and_then(Path::parent);
    let worker = built.ok_or("there is no folder")?.join("plugin-worker");
    let mut arguments = env::args().skip(1);
    let only = arguments.next().unwrap_or_default().to_lowercase();
    // So that a few of these can share the work: which part, and of how many.
    let mut number = || arguments.next().and_then(|text| text.parse::<usize>().ok());
    let (part, of) = (number().unwrap_or(0), number().unwrap_or(1).max(1));
    let mut files: Vec<_> = rack::folders()
        .iter()
        .flat_map(|f| rack::files(f))
        .collect();
    files.retain(|file| file.to_string_lossy().to_lowercase().contains(&only));
    files.sort();
    files = files.into_iter().skip(part).step_by(of).collect();
    files.reverse();
    let (files, lines) = (Mutex::new(files), Mutex::new(vec![]));
    let next = || files.lock().ok()?.pop();
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(path) = next() {
                    for line in report(&worker, &path) {
                        println!("{line}");
                        lines.lock().expect("nobody panics").push(line);
                    }
                }
            });
        }
    });
    let lines = lines.into_inner()?;
    let bad = lines.iter().filter(|line| line.contains(" ! ")).count();
    println!("{} plugins, {bad} with trouble", lines.len());
    Ok(())
}

fn report(worker: &Path, path: &Path) -> Vec<String> {
    let began = Instant::now();
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let found = match scan(worker, path, LONG) {
        Ok(found) => found,
        Err(why) => return vec![format!("{name:24} ! it can't be read: {why}")],
    };
    let took = began.elapsed().as_millis();
    // Some files have hundreds that are much alike.
    let tried = found.iter().take(EACH).map(|one| {
        let how = tried(worker, path, one).unwrap_or_else(|why| format!(" ! {why}"));
        format!("{:24} read {took:4} ms  {how}", one.name)
    });
    let mut tried: Vec<_> = tried.collect();
    if found.is_empty() {
        tried.push(format!("{name:24} ! there is nothing in it"));
    } else if found.len() > EACH {
        tried.push(format!("{name:24} and {} more", found.len() - EACH));
    }
    tried
}

/// Start it, play it for two seconds, and start another one that is set up the
/// same.
fn tried(worker: &Path, path: &Path, found: &Found) -> Result<String, Box<dyn Error>> {
    let wanted = Wanted {
        path,
        id: &found.id,
        rate: RATE,
        state: None,
        offline: false,
    };
    let began = Instant::now();
    let mut plugin = Plugin::start(worker, &wanted, LONG)?;
    let starts = began.elapsed().as_millis();
    let (peak, mean, most) = play(&plugin, found.is_instrument)?;
    // Every setting where it is, in the plugin's own words.
    let settings = plugin.about().settings.clone();
    let asked: Vec<_> = settings.iter().map(|setting| (setting.id, None)).collect();
    let began = Instant::now();
    let said = plugin.read(&asked, LONG)?;
    let reads = began.elapsed().as_millis();
    let named = settings.iter().zip(&said).filter_map(|(setting, said)| {
        let words = &said.as_ref()?.words;
        let name = [setting.group.as_str(), setting.name.trim()].join(" ");
        (!words.is_empty()).then(|| format!("{}: {words}", name.trim()))
    });
    let named: Vec<_> = named.collect();
    let examples = [3, 2].map(|part| named.get(named.len() / part).cloned());
    let examples: Vec<_> = examples.into_iter().flatten().collect();
    let state = plugin.save(LONG)?;
    let wanted = Wanted {
        state: Some(&state),
        ..wanted
    };
    let mut again = Plugin::start(worker, &wanted, LONG).map_err(|why| format!("again: {why}"))?;
    let (peak_again, ..) = play(&again, found.is_instrument)?;
    let same = if again.save(LONG)? == state {
        "same"
    } else {
        "other"
    };
    let about = plugin.about();
    let kind = if found.is_instrument {
        "plays"
    } else {
        "hears"
    };
    let silent = if peak < 1e-4 || !peak.is_finite() {
        " ! "
    } else {
        ""
    };
    Ok(format!(
        "starts {starts:5} ms  {kind}  late {:5}  settings {:4}  state {:7} {same:5}  peak {peak:.3} {peak_again:.3}  \
         block {mean:5} us, at most {most:5}{silent}  {} of them read in {reads} ms, such as {}",
        about.latency,
        about.settings.len(),
        state.len(),
        named.len(),
        examples.join(", "),
    ))
}

/// The loudest sample, and how long a block took in microseconds: usually, and at
/// most.
fn play(plugin: &Plugin, is_instrument: bool) -> Result<(f32, u128, u128), Box<dyn Error>> {
    let (link, blocks) = (plugin.link(), 2 * RATE as usize / BLOCK);
    let (mut peak, mut times) = (0.0_f32, vec![]);
    let mut noise = 1_u32;
    for block in 0..blocks {
        let heard: Vec<Frame> = (0..BLOCK)
            .map(|_| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let part = f32::from(u16::try_from(noise >> 16).unwrap_or(0)) / 65_536.0;
                if is_instrument {
                    [0.0; 2]
                } else {
                    [(part - 0.5) * 0.5; 2]
                }
            })
            .collect();
        let key = 60;
        let what = match block {
            4 => Some(What::on(key)),
            300 => Some(What::off(key)),
            _ => None,
        };
        let told: Vec<_> = what.map(|what| Told { at: 10, what }).into_iter().collect();
        let frame = u32::try_from(block * BLOCK)?;
        let beat = f64::from(frame) / f64::from(RATE) * 2.0;
        let piece = Piece {
            steady: frame.into(),
            starts_over: block == 0,
            place: Some(Place {
                beat,
                bar: (beat / 4.0).floor() * 4.0,
                bars: 0,
                seconds: beat / 2.0,
            }),
            speed: 120.0,
            ..Piece::default()
        };
        let began = Instant::now();
        let ticket = link.ask(&piece, &heard, &told).ok_or("it takes no sound")?;
        let mut out = vec![[0.0; 2]; BLOCK];
        if !link.answer(ticket, &mut out, Duration::from_secs(5)) {
            return Err("it stopped while it played".into());
        }
        times.push(began.elapsed().as_micros());
        peak = out.iter().flatten().fold(peak, |peak, side| {
            if side.is_finite() {
                peak.max(side.abs())
            } else {
                f32::NAN
            }
        });
    }
    times.sort_unstable();
    Ok((peak, times[times.len() / 2], times[times.len() - 1]))
}
