//! What a long sound costs: how soon it can be played, and whether the disk keeps up while a
//! song plays it as fast as somebody would hear it. Nothing is heard.
//!
//! `cargo run --release -p studio --example long -- FILE [SECONDS] [--anchors | --pitch | --pitch=CENTS]`
//! With anchors, follow a recording at 85 BPM in a song at 174.
//! With pitch, also run the search and measure playing at a fixed tuning.
//! Supply at least twenty minutes of stereo audio in either case.
#![expect(clippy::print_stdout, reason = "it is a tool for a terminal")]

use std::{
    env,
    error::Error,
    path::PathBuf,
    time::{Duration, Instant},
};

use project::{AnchorDraft, Onto, Project, Track};
use studio::{Buffer, Command, Pitch, Reading, Rehearsal, Studio, Venue};
use timing::Quarters;

/// How many tracks play it at once, each from another place.
const TRACKS: u32 = 16;
/// As many frames as a sound card often asks for.
const BLOCK: usize = Buffer::Frames256.frames() as usize;

fn analyse(studio: &mut Studio, draft: &mut AnchorDraft, cents: i16) -> Result<(), Box<dyn Error>> {
    let now = Instant::now();
    draft.keep_pitch(Some(cents))?;
    loop {
        match studio.prepare_pitch(draft)? {
            Pitch::Ready => break,
            Pitch::Loading => {
                std::thread::sleep(Duration::from_millis(1));
                studio.look();
            }
            Pitch::Measuring(mut search) => loop {
                if let Some(done) = search.finish(draft) {
                    done?;
                    break;
                }
                std::thread::sleep(Duration::from_millis(1));
            },
        }
    }
    println!("{:.2?} for the search at {cents} cents", now.elapsed());
    Ok(())
}

fn follow(studio: &mut Studio, pitch: Option<i16>) -> Result<(), Box<dyn Error>> {
    let mut draft = studio.project().beat_anchors(0, 0)?;
    // Twenty minutes at 85 BPM. Extrapolate for a longer file too.
    let frames = u64::from(draft.file().rate) * 1_200;
    draft.set(1, Quarters::whole(1_700), frames)?;
    let clips: Vec<_> = (0..studio.project().clips.len()).collect();
    draft.link(&clips)?;
    let ids = draft.originals();
    while !studio.prepare_originals(&ids)? {
        std::thread::sleep(Duration::from_millis(1));
        studio.look();
    }
    if let Some(cents) = pitch {
        analyse(studio, &mut draft, cents)?;
    }
    studio.act(Command::Edit(draft.edit()?));
    if let Some(why) = studio.problem() {
        return Err(why.into());
    }
    if studio.project().maps.len() != 1 || draft.readings() != TRACKS as usize {
        return Err("not all the tracks follow the same recording".into());
    }
    if let Some(cents) = pitch {
        let guide = studio.project().maps[0]
            .stretch
            .as_ref()
            .ok_or("no guide")?;
        if guide.cents != cents {
            return Err("wrong pitch".into());
        }
        println!(
            "{} attacks forward, {} in reverse",
            guide.forward.len(),
            guide.reverse.len()
        );
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let path = PathBuf::from(args.next().ok_or("which file?")?);
    let mut seconds: u32 = 20;
    let mut anchors = false;
    let mut pitch = None;
    for arg in args {
        if arg == "--anchors" {
            anchors = true;
        } else if arg == "--pitch" {
            pitch = Some(0);
        } else if let Some(cents) = arg.strip_prefix("--pitch=") {
            pitch = Some(cents.parse()?);
        } else {
            seconds = arg.parse()?;
        }
    }
    anchors |= pitch.is_some();
    let mut room = Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let project = Project {
        tracks: vec![Track::default(); TRACKS as usize].into(),
        speed: Quarters::whole(if anchors { 174 } else { 120 }),
        ..Project::default()
    };
    let mut studio = Studio::new(project, Box::new(room.clone()));

    let began = Instant::now();
    for track in 0..TRACKS {
        // Each begins eight beats after the one before.
        let (path, at) = (path.clone(), Quarters::whole(track * 8));
        let track = track as usize;
        let onto = Onto::At { track, at };
        studio.act(Command::AddSound { path, onto });
        while studio.reads() > 0 {
            std::thread::sleep(Duration::from_millis(1));
            studio.look();
        }
        if track == 0 {
            println!("{:.2?} until it can be played", began.elapsed());
        }
    }
    if let Some(problem) = studio.problem() {
        return Err(problem.into());
    }

    if anchors {
        let now = Instant::now();
        follow(&mut studio, pitch)?;
        println!(
            "{:.2?} to link the tracks at 85 BPM and play at 174",
            now.elapsed()
        );
    }

    // Jump every two seconds, and play as fast as a sound card would.
    let block = Duration::from_secs(1) * u32::try_from(BLOCK)? / Rehearsal::SAMPLE_RATE;
    let (began, mut due) = (Instant::now(), Instant::now());
    let mut times = Vec::new();
    let mut slowest_jump = Duration::ZERO;
    let (mut jumps, mut blocks, mut silent) = (0, 0, 0);
    while began.elapsed() < Duration::from_secs(seconds.into()) {
        let jumps_now = began.elapsed() >= Duration::from_secs(2) * jumps;
        if jumps_now {
            // Leave room at both ends for all sixteen tracks.
            let span = if anchors { 1_500 } else { 2_200 };
            let beat = TRACKS * 8 + jumps * 1_543 % span;
            studio.act(Command::PlayFrom(Quarters::whole(beat)));
            jumps += 1;
        }
        let one = Instant::now();
        room.wait(BLOCK);
        // Here a jump is made ready while the block waits. In the program another thread
        // does that, and the sound card goes on.
        if jumps_now {
            slowest_jump = slowest_jump.max(one.elapsed());
            due = Instant::now();
        } else {
            times.push(one.elapsed());
        }
        studio.look();
        // A song that doesn't play misses nothing either.
        blocks += 1;
        silent += u32::from(room.heard().iter().flatten().all(|side| *side == 0.0));
        due += block;
        std::thread::sleep(due.saturating_duration_since(Instant::now()));
    }
    let cut = &studio.project().clips[0].sounds[0];
    let Some(Reading::Ready(sound)) = studio.reading(cut) else {
        return Err("it went missing".into());
    };
    println!("{jumps} jumps in {seconds} s on {TRACKS} tracks");
    println!("{silent} of {blocks} blocks were silent");
    println!("{} frames were not there in time", sound.missed());
    println!("{slowest_jump:.2?} for the slowest jump");
    times.sort_unstable();
    if let Some(slowest) = times.last() {
        let p99 = times[times.len() * 99 / 100];
        let late = times.iter().filter(|&&t| t > block).count();
        println!("{slowest:.2?} for the slowest other block of {BLOCK} frames");
        println!("{p99:.2?} at the 99th percentile and {late} blocks over budget");
    }
    if let Some(problem) = studio.problem() {
        println!("{problem}");
    }
    Ok(())
}
