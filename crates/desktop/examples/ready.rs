//! How soon a key and a song are heard, and what an open project costs while
//! nobody plays it. Everything goes through the real sound card, without a window.
//!
//! `cargo run --release -p desktop --example ready`, and with `-- crowd` for
//! sixty-four tracks.

#![expect(clippy::print_stdout, reason = "printing is what this example is for")]

use std::{
    error::Error,
    process::{self, Command as Program},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    thread,
    time::{Duration, Instant},
};

use desktop::{crowd, jam};
use host::Output;
use studio::{Command, Midi, Show, Sounds, Studio, Venue};

/// How often a window with plugins looks while nothing moves.
const GLANCE: Duration = Duration::from_millis(100);

/// How long to wait for a sound that may never come.
const NEVER: Duration = Duration::from_secs(2);

/// What reached the sound card, and when.
struct Ear {
    began: Instant,
    /// The next sound is waited for.
    waits: AtomicBool,
    /// When it came, in nanoseconds.
    came: AtomicU64,
    /// How long filling the buffers has taken so far, and how many there were.
    spent: AtomicU64,
    callbacks: AtomicU64,
}

#[derive(Clone)]
struct Listening(Arc<Ear>);

impl Venue for Listening {
    fn sample_rate(&self) -> u32 {
        Output::chosen().map_or(48_000, |output| output.sample_rate())
    }

    fn begin(&mut self, mut show: Show, mut sounds: Sounds) {
        let (ear, rate) = (Arc::clone(&self.0), self.sample_rate());
        let fill = move |out: &mut [[f32; 2]], request: host::Request| {
            let asked = Instant::now();
            sounds.fill_part(
                out,
                request.heard,
                request.began,
                request.frames,
                request.offset,
            );
            let spent = u64::try_from(asked.elapsed().as_nanos()).unwrap_or(u64::MAX);
            ear.spent.fetch_add(spent, Relaxed);
            if request.offset == 0 {
                ear.callbacks.fetch_add(1, Relaxed);
            }
            let sounds = |frame: &[f32; 2]| frame.iter().any(|side| side.abs() > 1e-4);
            if let Some(first) = out.iter().position(sounds)
                && ear.waits.swap(false, Relaxed)
            {
                let first = u32::try_from(first.saturating_add(request.offset)).unwrap_or(u32::MAX);
                let into = Duration::from_secs(first.into()) / rate;
                let came = request.began.duration_since(ear.began) + into;
                let came = u64::try_from(came.as_nanos()).unwrap_or(u64::MAX);
                ear.came.store(came, Relaxed);
            }
        };
        thread::spawn(
            move || match Output::chosen().and_then(|output| output.play(fill)) {
                Ok(_playing) => {
                    while show.step() {
                        show.rest(Duration::from_millis(4));
                    }
                }
                Err(error) => show.fail(error.to_string()),
            },
        );
    }
}

impl Listening {
    /// How long after `act` something was heard, in milliseconds.
    fn after(&self, act: impl FnOnce()) -> Option<f64> {
        let ear = &self.0;
        ear.came.store(u64::MAX, Relaxed);
        ear.waits.store(true, Relaxed);
        let began = ear.began.elapsed();
        act();
        while ear.came.load(Relaxed) == u64::MAX {
            if ear.began.elapsed() > began + NEVER {
                ear.waits.store(false, Relaxed);
                return None;
            }
            thread::sleep(Duration::from_millis(1));
        }
        let came = Duration::from_nanos(ear.came.load(Relaxed));
        Some((came.as_secs_f64() - began.as_secs_f64()) * 1_000.0)
    }
}

/// How many seconds of a processor a program has used so far.
fn used(program: &str) -> Result<f64, Box<dyn Error>> {
    let said = Program::new("ps")
        .args(["-o", "time=", "-p", program])
        .output()?;
    let said = String::from_utf8(said.stdout)?;
    let parts = said.trim().split(':').map(str::parse::<f64>);
    let parts: Vec<f64> = parts.collect::<Result<_, _>>()?;
    Ok(parts.iter().fold(0.0, |sum, part| sum * 60.0 + part))
}

/// The least, the middle and the most.
fn sum_up(what: &str, mut times: Vec<f64>, of: usize) {
    if times.is_empty() {
        println!("{what}: never");
        return;
    }
    times.sort_unstable_by(f64::total_cmp);
    let (least, most) = (times[0], times[times.len() - 1]);
    let middle = times[times.len() / 2];
    println!(
        "{what}: {middle:.1} ms, from {least:.1} to {most:.1}, {} of {of}",
        times.len()
    );
}

/// What it takes to do this for a while.
fn cost(
    what: &str,
    studio: &mut Studio,
    ear: &Listening,
    time: Duration,
) -> Result<(), Box<dyn Error>> {
    let own = process::id().to_string();
    let so_far = || (ear.0.spent.load(Relaxed), ear.0.callbacks.load(Relaxed));
    let (before, began, (spent, callbacks)) = (used(&own)?, Instant::now(), so_far());
    look(studio, time);
    let share = 100.0 * (used(&own)? - before) / began.elapsed().as_secs_f64();
    println!("{what}: {share:.2}% of one core");
    let (spent, callbacks) = (so_far().0 - spent, so_far().1 - callbacks);
    if let Some(each) = spent.checked_div(callbacks) {
        println!("  {callbacks} buffers, {each} ns each");
    }
    Ok(())
}

fn look(studio: &mut Studio, time: Duration) {
    let until = Instant::now() + time;
    while Instant::now() < until {
        studio.look();
        thread::sleep(GLANCE.min(until.saturating_duration_since(Instant::now())));
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let is_crowd = std::env::args().nth(1).is_some_and(|arg| arg == "crowd");
    let ear = Listening(Arc::new(Ear {
        began: Instant::now(),
        waits: AtomicBool::new(false),
        came: AtomicU64::new(u64::MAX),
        spent: AtomicU64::new(0),
        callbacks: AtomicU64::new(0),
    }));
    let song = if is_crowd { crowd() } else { jam() };
    let mut studio = Studio::new(song, Box::new(ear.clone()));
    studio.act(Command::PlayOn(Some(0)));
    println!("{} tracks", studio.project().tracks.len());

    // Whatever has to be opened is open after this, and whatever can sleep sleeps.
    look(&mut studio, Duration::from_secs(5));
    cost("open and quiet", &mut studio, &ear, Duration::from_secs(30))?;

    let latency = f64::from(studio.latency().get()) / f64::from(studio.sample_rate()) * 1_000.0;
    println!("the devices hold everything back by {latency:.1} ms, which is in these:");
    let (keys, mut times) = (studio.controller(), vec![]);
    let key = 36;
    for press in 0..20 {
        // Never in step with the sound card.
        look(
            &mut studio,
            Duration::from_micros(1_600_000 + press * 7_919 % 11_000),
        );
        let down = Midi::NoteOn {
            channel: 0,
            key,
            velocity: touch::Velocity::from_7_bits(100),
        };
        times.extend(ear.after(|| keys.say(down)));
        keys.say(Midi::NoteOff {
            channel: 0,
            key,
            velocity: touch::Velocity::NONE,
        });
        if times.is_empty() && press == 2 {
            break;
        }
    }
    sum_up("from a key to its sound, stopped", times, 20);

    look(&mut studio, Duration::from_secs(5));
    let mut act = |command: Command| {
        let began = Instant::now();
        studio.act(command);
        began.elapsed().as_secs_f64() * 1_000.0
    };
    let (mut times, mut blocked) = (vec![], vec![]);
    for _ in 0..10 {
        times.extend(ear.after(|| blocked.push(act(Command::Play))));
        thread::sleep(Duration::from_millis(500));
        act(Command::Stop);
        thread::sleep(Duration::from_millis(3_500));
    }
    sum_up("from play to the first beat, after a rest", times, 10);
    sum_up("  of which the window waited", blocked, 10);
    studio.act(Command::Play);
    look(&mut studio, Duration::from_secs(1));
    cost("playing", &mut studio, &ear, Duration::from_secs(5))?;
    if let Some(problem) = studio.problem() {
        return Err(problem.into());
    }
    studio.close();
    Ok(())
}
