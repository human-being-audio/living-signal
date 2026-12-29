//! Time both callbacks together, with a simulated input and no audio device.
//! Run with `cargo run --release -p desktop --example buffers`.
//! Add `-- crowd` for the 64-track song or `-- drive` to turn on oversampling
//! in all eight of its Drive devices.
#![expect(clippy::print_stdout, reason = "this example reports its measurements")]

use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

use host::{Meter, guard};
use studio::{Buffer, Command, Input, Listener, Show, Sounds, Studio, Venue};
use tape::{Inlet, Shape, ear};

const RATE: u32 = 48_000;
const SECONDS: u32 = 5;

struct Silent {
    stage: Rc<RefCell<Option<(Show, Sounds)>>>,
    input: Option<Inlet>,
    buffer: Buffer,
}

impl Venue for Silent {
    fn buffer(&self) -> Buffer {
        self.buffer
    }

    fn sample_rate(&self) -> u32 {
        RATE
    }

    fn inputs(&self) -> Vec<Input> {
        vec![Input {
            id: "test".into(),
            name: "Test".into(),
            channels: 2,
        }]
    }

    fn listen(&mut self, _: &str) -> Listener {
        let (listener, opening) = Listener::new();
        opening.open(self.input.take().expect("one input"));
        listener
    }

    fn begin(&mut self, show: Show, sounds: Sounds) {
        self.stage.replace(Some((show, sounds)));
    }
}

fn measure(mut song: project::Project, buffer: Buffer) {
    let track = song.tracks.len();
    song.tracks.push(project::Track::default());
    let (mut ear, input) = ear(Shape {
        rate: RATE,
        channels: 2,
    });
    let stage = Rc::default();
    let room = Silent {
        stage: Rc::clone(&stage),
        input: Some(input),
        buffer,
    };
    let mut studio = Studio::new(song, Box::new(room));
    studio.look();
    let choice = Some(studio.choices()[2].clone());
    studio.act(Command::Listen { track, choice });
    studio.act(Command::Monitor { track, on: true });
    studio.act(Command::Play);
    let (mut show, mut sounds) = stage.take().expect("a running show");
    let frames = buffer.frames();
    let allowed = Duration::from_secs(u64::from(frames)) / RATE;
    let meter = Meter::default();
    let mut out = vec![[0.0; 2]; frames as usize];
    let input = [0.125, -0.0625].repeat(frames as usize);

    // The next input arrives just after the output for the same moment.
    // Keep the player supplied every 4 ms or at every longer callback.
    let mut next = 0;
    for start in (0..RATE * SECONDS).step_by(frames as usize) {
        if start >= next {
            assert!(show.step());
            next = start + RATE / 250;
        }
        let nanos = 1_000_000_000 + u64::from(start) * 1_000_000_000 / u64::from(RATE);
        let began = Instant::now();
        sounds.fill(&mut out, nanos);
        let caught = guard(&mut out);
        ear.hear(&input, nanos);
        meter.record(began.elapsed(), allowed, caught);
    }
    studio.look();
    assert_eq!(studio.problem(), None);
    let (delay, _) = studio.monitor_delay(track).expect("a monitored track");
    let report = meter.report();
    assert_eq!(report.caught.nonsense, 0);
    println!(
        "{frames:>4}    {delay:>6.2} ms    {:>6}    {:>4.0}%    {:>6.1}%    {:>5}",
        report.callbacks,
        report.p999 * 100.0,
        report.worst * 100.0,
        report.missed
    );
}

fn with_drives() -> project::Project {
    use project::{Address, Control, Step, What};
    use timing::Quarters;

    let mut song = desktop::crowd();
    song.controls.clear();
    for effect in song.tracks.iter().flat_map(|strip| &strip.devices) {
        if effect.kind == "drive" {
            song.controls.push(Control {
                name: "Oversampling".into(),
                turns: Address::new(effect.id, What::OVERSAMPLING),
                steps: vec![Step::new(Quarters::ZERO, 1.0)],
                ..Control::default()
            });
        }
    }
    assert_eq!(song.controls.len(), 8, "the demo changed");
    song.name = "Crowd with 8 drives".into();
    song
}

fn main() {
    let song = match std::env::args().nth(1).as_deref() {
        None => desktop::jam(),
        Some("crowd") => desktop::crowd(),
        Some("drive") => with_drives(),
        Some(_) => {
            println!("Usage: buffers [crowd|drive]");
            std::process::exit(2);
        }
    };
    println!(
        "{} + stereo monitor, {RATE} Hz, {SECONDS} s simulated, one audio thread",
        song.name
    );
    println!("Size     Monitor     Calls    99.9%      Worst     Late");
    for buffer in Buffer::ALL {
        measure(song.clone(), buffer);
    }
}
