//! Play the jam live through the speakers.
//!
//! `cargo run --release -p host --example play` listens for what you type.
//! Add `-- demo` to have it perform by itself for half a minute.

#![expect(clippy::print_stdout, reason = "printing is what this example is for")]

use std::{
    error::Error,
    io::{BufRead, stdin},
    sync::mpsc::{self, Receiver, Sender, TryRecvError},
    thread,
    time::Duration,
};

use headless::{FADE, Jam, Player, Quantize, Session, Setup, Which, jam};
use host::{Frame, Output, Report};
use model::{Action, Clip, ClipId, Note, Placement, Scene, Song};
use timing::{Launch, ProjectFrame, Quarters, Tempo, TempoMap};

/// Played at half its level, because nobody knows how loud the speakers are.
const LEVEL: f32 = 0.5;

/// What the demo types, and after how many sixteenths.
const DEMO: &[(i64, &str)] = &[
    (30, "l"),
    (60, "d"),
    (100, "e"),
    (140, "o"),
    (190, "s"),
    (210, "l"),
    (236, "d"),
    (280, "o"),
    (300, "e"),
    (310, "b"),
    (350, "q"),
];

const HELP: &str = "d  drop        s  stop the bass    b  back to the arrangement
o  oversampling on or off            e  echo in or out
l  long lookahead in or out          q  quit
Type a letter and press Return.";

fn sixteenths(count: i64) -> Result<Quarters, Box<dyn Error>> {
    Quarters::new(count, 4).ok_or_else(|| "a sixteenth is a real length".into())
}

fn clip(length: i64, notes: &[(i64, i64, u8)]) -> Result<Clip, Box<dyn Error>> {
    let note = |&(at, length, key)| -> Result<Note, Box<dyn Error>> {
        Ok(Note {
            at: sixteenths(at)?,
            length: sixteenths(length)?,
            key,
            ..Note::default()
        })
    };
    Ok(Clip::new(
        sixteenths(length)?,
        notes.iter().map(note).collect::<Result<_, _>>()?,
    )?)
}

fn song(rate: u32) -> Result<Song, Box<dyn Error>> {
    let clips = vec![
        clip(16, &[(0, 1, 36), (10, 1, 36)])?,
        clip(32, &[(0, 6, 29), (6, 8, 32), (16, 14, 27)])?,
        clip(16, &[(0, 1, 36), (3, 1, 36), (10, 1, 36), (13, 1, 36)])?,
        clip(16, &[(0, 3, 41), (3, 3, 44), (6, 10, 39)])?,
    ];
    // Long enough that nobody reaches the end.
    let whole = |clip| -> Result<_, Box<dyn Error>> {
        let (at, length) = (Quarters::ZERO, sixteenths(1 << 20)?);
        Ok(vec![Placement {
            rolls: timing::Rolls::default(),
            clip: ClipId::new(clip),
            at,
            length,
            offset: Quarters::ZERO,
        }])
    };
    let tempo = Tempo::new(rate, 174, 1).ok_or("a real tempo")?;
    let tempo = TempoMap::steady(tempo)?;
    Ok(Song::new(tempo, clips, vec![whole(0)?, whole(1)?])?.with_controls(vec![vec![]])?)
}

/// Keeps what was played, and hands it back when the sound card lets go.
struct Tape {
    kept: Vec<Frame>,
    back: Sender<Vec<Frame>>,
}

impl Tape {
    fn keep(&mut self, sound: &[Frame]) {
        // It never grows, because this runs on the audio thread.
        let room = self.kept.capacity() - self.kept.len();
        self.kept.extend_from_slice(&sound[..sound.len().min(room)]);
    }
}

impl Drop for Tape {
    fn drop(&mut self) {
        let _nobody_listening = self.back.send(std::mem::take(&mut self.kept));
    }
}

fn typed() -> Receiver<String> {
    let (send, lines) = mpsc::channel();
    thread::spawn(move || {
        for line in stdin().lock().lines().map_while(Result::ok) {
            if send.send(line.trim().to_owned()).is_err() {
                break;
            }
        }
    });
    lines
}

fn landed(name: &str, launch: Launch) -> Result<(), Box<dyn Error>> {
    let sixteenth = launch.position.whole_steps(sixteenths(1)?)?;
    let held = launch
        .held_by
        .map_or("", |_| "  (that bar was already on its way)");
    println!(
        "{name}: bar {}.{}{held}",
        sixteenth / 16 + 1,
        sixteenth % 16 + 1
    );
    Ok(())
}

/// The devices that have played, and from which frame of the song.
type Changes = Vec<(i64, Jam)>;

/// Do what was typed. `false` means stop.
fn act(
    key: &str,
    player: &mut Player,
    on: &mut bool,
    jam: &mut Jam,
) -> Result<bool, Box<dyn Error>> {
    let mut launch = |name, scene: [Action; 2]| {
        landed(name, player.launch(&Scene(scene.to_vec()), Quantize::Bar)?)
    };
    match key {
        "d" => launch("drop", [2, 3].map(|clip| Action::Launch(ClipId::new(clip))))?,
        "s" => launch("bass stops", [Action::Leave, Action::Stop])?,
        "b" => launch("back to the arrangement", [Action::BackToArrangement; 2])?,
        "o" => {
            *on = !*on;
            let (name, value) = if *on { ("on", 1.0) } else { ("off", 0.0) };
            landed(
                &format!("oversampling {name}"),
                player.turn(0, value, Quantize::Beats(1))?,
            )?;
        }
        "e" | "l" => {
            let mut next = *jam;
            if key == "e" {
                // Three sixteenths at 174 BPM.
                next.echo = if jam.echo.is_none() {
                    Some(player.song().tempo().sample_rate() * 75 / 290)
                } else {
                    None
                };
            } else {
                next.spectral = !jam.spectral;
            }
            match player.change(next.rig()) {
                Ok(()) => *jam = next,
                Err(error) => println!("not now: {error}"),
            }
        }
        "q" => return Ok(false),
        _ => println!("{HELP}"),
    }
    Ok(true)
}

/// Say how it went, and check that the take is what was heard.
fn sum_up(
    player: &Player,
    report: Report,
    frames: u32,
    heard: &[Frame],
    changes: &Changes,
) -> Result<(), Box<dyn Error>> {
    println!("\n{} callbacks of {frames} frames", report.callbacks);
    println!(
        "each took {:.0}% of its time (99.9% within {:.0}%, worst {:.1}%)",
        report.median * 100.0,
        report.p999 * 100.0,
        report.worst * 100.0
    );
    let late = player.health().late;
    println!(
        "missed {}, dropouts {}, late notes {late}",
        report.missed, report.dropouts
    );
    println!(
        "over full scale {}, nonsense {}",
        report.caught.over, report.caught.nonsense
    );

    let tempo = player.song().tempo().clone();
    let (wait, frames) = (i64::from(player.wait().get()), i64::try_from(heard.len())?);
    let take = player.capture(tempo.quarters_at(ProjectFrame::new(frames)))?;
    // Every stretch between two changes, against the take on those devices.
    let mut same = true;
    let ends = changes
        .iter()
        .skip(1)
        .map(|&(at, _)| at)
        .chain([frames - wait]);
    for (&(from, jam), to) in changes.iter().zip(ends) {
        let mut replay = Session::new(take.clone(), jam.rig(), Setup::default())?;
        let late = i64::from(replay.wait().get());
        while replay.next().get() < to + late {
            replay.render(1_024)?;
        }
        let from = if from == 0 { 0 } else { from + i64::from(FADE) };
        let part = |start: i64| -> Result<_, std::num::TryFromIntError> {
            Ok(usize::try_from(from + start)?..usize::try_from(to + start)?)
        };
        same &= heard[part(wait)?] == replay.heard()[part(late)?];
    }
    let seconds = frames / i64::from(tempo.sample_rate());
    println!("{} changes of devices", changes.len() - 1);
    println!("{seconds} seconds played, and the take replays them exactly: {same}");
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let demo = std::env::args().nth(1).is_some_and(|arg| arg == "demo");
    let output = Output::chosen()?;
    let rate = output.sample_rate();
    // This side may be busy for 50 ms before a note is late.
    // The demo warms new devices up from the start, so that it can be compared.
    let warm_up = if demo { None } else { Some(rate * 10) };
    let setup = Setup {
        ahead: rate / 20,
        from: Quarters::ZERO,
        looping: None,
        warm_up,
        engine: Which::Live,
    };
    let (mut player, mut sound) = Player::live(song(rate)?, jam([0, 0]), setup)?;
    player.keep_up()?;

    let wait = i64::from(player.wait().get());
    println!(
        "{} at {rate} Hz, {wait} frames of lookahead\n{HELP}\n",
        output.name()
    );
    let (back, tape) = mpsc::channel();
    let minutes = usize::try_from(rate)? * 60 * 10;
    let mut kept = Tape {
        kept: Vec::with_capacity(minutes),
        back,
    };
    let playing = output.play(move |out, request| {
        sound.play_in(out, request.frames, request.began);
        kept.keep(out);
        for side in out.iter_mut().flatten() {
            *side *= LEVEL;
        }
    })?;

    let (typed, mut script, mut on) = (typed(), DEMO.iter().peekable(), false);
    let (mut devices, mut changes) = (Jam::default(), vec![(0, Jam::default())]);
    loop {
        let changing = player.is_changing();
        player.keep_up()?;
        if let Some(refused) = player.refused() {
            println!("the new devices do not work: {refused}");
            devices = changes.last().map_or(devices, |&(_, jam)| jam);
        } else if changing
            && !player.is_changing()
            && let Some(at) = player.changed_at()
        {
            changes.push((at.get(), devices));
            let sixteenth = player
                .song()
                .tempo()
                .quarters_at(ProjectFrame::new(at.get()));
            let sixteenth = sixteenth.whole_steps(sixteenths(1)?)?;
            println!(
                "new devices: bar {}.{}",
                sixteenth / 16 + 1,
                sixteenth % 16 + 1
            );
        }
        if let Some(error) = playing.failed() {
            return Err(error.into());
        }
        if let Some(stopped) = player.health().stopped {
            return Err(stopped.into());
        }
        let asked = if demo {
            let heard = player
                .song()
                .tempo()
                .quarters_at(ProjectFrame::new(player.heard()?.get()));
            let now = heard.whole_steps(sixteenths(1)?)?;
            script
                .next_if(|&&(at, _)| now >= at)
                .map(|&(_, key)| key.to_owned())
        } else {
            match typed.try_recv() {
                Ok(line) => Some(line),
                Err(TryRecvError::Empty) => None,
                // Nobody can type any more.
                Err(TryRecvError::Disconnected) => Some("q".to_owned()),
            }
        };
        if let Some(key) = asked
            && !act(&key, &mut player, &mut on, &mut devices)?
        {
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }

    let (report, frames) = (playing.report(), playing.frames()?);
    drop(playing);
    sum_up(&player, report, frames, &tape.recv()?, &changes)
}
