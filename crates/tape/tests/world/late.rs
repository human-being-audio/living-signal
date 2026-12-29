//! The thread that writes can be late, because a disk makes it wait or the computer is busy.
//! What it does then is up to the test here, which holds it back and lets it go.

use std::sync::mpsc::{Receiver, Sender, channel};

use super::{Folder, Path, Recorder, SONG, Shape, ear, mono, read};
use tape::Ear;

/// A tenth of a second.
const TENTH: usize = SONG as usize / 10;

/// An input that says in every frame which tenth of a second it is from.
struct Late {
    ear: Ear,
    recorder: Recorder,
    /// The writer waits for this whenever it asks how much room there is.
    go: Sender<()>,
    waits: Receiver<()>,
}

impl Late {
    fn new() -> Self {
        let (ear, inlet) = ear(Shape {
            rate: SONG,
            channels: 1,
        });
        let (go, may_go) = channel();
        let (says, waits) = channel();
        let recorder = Recorder::new(inlet, move |_| {
            let _nobody_asks = says.send(());
            let _it_can_go = may_go.recv();
            None
        });
        Self {
            ear,
            recorder,
            go,
            waits,
        }
    }

    /// The writer begins this tape and then does nothing until somebody lets it go.
    fn hold(&self, path: &Path) {
        self.recorder.start(mono(path.into()));
        self.waits.recv().expect("it asks for room");
    }

    fn come(&mut self, tenths: std::ops::Range<u16>) {
        for tenth in tenths {
            let nanos = u64::from(tenth) * 100_000_000 + 1;
            self.ear.hear(&vec![f32::from(tenth); TENTH], nanos);
        }
    }

    /// From now on nothing holds it up.
    fn let_go(self) -> (Ear, Recorder) {
        drop(self.go);
        self.recorder.settle();
        (self.ear, self.recorder)
    }
}

/// A tape has every frame from this tenth on. Before that there can be a part of the one
/// that was just coming in, and nothing older.
fn begins_with(path: &Path, tenth: u16) {
    let heard: Vec<_> = read(path).frames.iter().map(|frame| frame[0]).collect();
    let came: Vec<_> = (tenth..60)
        .flat_map(|tenth| vec![f32::from(tenth); TENTH])
        .collect();
    let early = heard.len().saturating_sub(came.len());
    let missing = came.len().saturating_sub(heard.len());
    assert_eq!(missing, 0, "so many frames are missing");
    let (early, heard) = heard.split_at(early);
    let is_from = |tenth: u16| move |side: &f32| side.to_bits() == f32::from(tenth).to_bits();
    assert!(early.iter().all(is_from(tenth - 1)), "it begins earlier");
    assert!(early.len() <= TENTH, "{} frames", early.len());
    assert!(
        heard
            .iter()
            .zip(&came)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
}

#[test]
fn a_tape_begins_a_second_before_it_was_said_however_late_that_is_heard() {
    let folder = Folder::new("late");
    let mut late = Late::new();
    late.hold(&folder.at("other"));
    late.come(0..30);
    late.recorder.start(mono(folder.at("tape")));
    late.come(30..60);
    let (_ear, recorder) = late.let_go();
    // It was said after three seconds, and a second before that is where tenth 20 begins.
    begins_with(&folder.at("tape"), 20);
    assert_eq!(recorder.state().lost, 0);
    assert_eq!(recorder.state().gaps.len(), 0);
}

/// Whatever was said before it takes in everything that has come. A start behind it still
/// needs what is old by then.
#[test]
fn what_was_said_before_a_start_takes_nothing_from_it() {
    let folder = Folder::new("late-behind");
    for (name, says) in [
        (
            "end",
            (|recorder, other| recorder.end(other)) as fn(&Recorder, &Path),
        ),
        ("stop", |recorder, _| recorder.stop()),
        ("heard", |recorder, _| recorder.line().heard(0, 1)),
    ] {
        let (other, tape) = (folder.at(&format!("{name}-other")), folder.at(name));
        let mut late = Late::new();
        late.hold(&other);
        late.come(0..30);
        says(&late.recorder, &other);
        late.recorder.start(mono(tape.clone()));
        late.come(30..60);
        let (_ear, recorder) = late.let_go();
        begins_with(&tape, 20);
        assert_eq!(recorder.state().lost, 0, "{name}");
    }
}

/// Each has its own second, and not that of the one before it.
#[test]
fn two_that_wait_begin_where_each_was_said() {
    let folder = Folder::new("late-two");
    let mut late = Late::new();
    late.hold(&folder.at("other"));
    late.come(0..30);
    late.recorder.start(mono(folder.at("first")));
    late.come(30..45);
    late.recorder.start(mono(folder.at("second")));
    late.come(45..60);
    let _all = late.let_go();
    begins_with(&folder.at("first"), 20);
    begins_with(&folder.at("second"), 35);
}

/// Eleven seconds fit on the way. It was said after thirteen, and all of what came in the
/// two seconds after that had no room, so nobody can keep it. But it is said.
#[test]
fn what_no_longer_fits_is_said_even_if_a_tape_would_begin_with_it() {
    let folder = Folder::new("late-full");
    let mut late = Late::new();
    late.hold(&folder.at("other"));
    late.come(0..130);
    late.recorder.start(mono(folder.at("tape")));
    late.come(130..150);
    late.recorder.end(&folder.at("other"));
    let (mut ear, recorder) = late.let_go();
    ear.hear(&vec![150.0; TENTH], 15_000_000_001);
    recorder.settle();
    let gaps = recorder.state().gaps;
    let gaps = gaps.get(&folder.at("tape")).expect("it is said");
    let lost: u64 = gaps.places().iter().map(|gap| gap.frames).sum();
    assert!(lost >= 2 * u64::from(SONG), "only {lost} frames are said");
    let tape = read(&folder.at("tape"));
    assert_eq!(tape.frames.last().map(|frame| frame[0]), Some(150.0));
}

/// 1,024 frames don't go into a second evenly. It is never less than a second then, and at
/// most two callbacks more.
#[test]
fn the_second_before_is_never_short_of_a_part_of_a_callback() {
    let folder = Folder::new("late-callbacks");
    let mut late = Late::new();
    late.hold(&folder.at("other"));
    let mut come = |callbacks: std::ops::Range<u16>, level: f32| {
        for callback in callbacks {
            let nanos = u64::from(callback) * 1_024 * 1_000_000_000 / u64::from(SONG);
            late.ear.hear(&[level; 1_024], nanos);
        }
    };
    come(0..100, 0.25);
    late.recorder.start(mono(folder.at("tape")));
    come(100..200, 0.5);
    let _all = late.let_go();
    let tape = read(&folder.at("tape"));
    let is_before = |frame: &&sound::Frame| frame[0].to_bits() == 0.25_f32.to_bits();
    let before = tape.frames.iter().take_while(is_before).count();
    assert!((48_000..=50_048).contains(&before), "{before} frames");
    assert_eq!(tape.frames.len() - before, 102_400);
}
