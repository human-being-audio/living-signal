//! Where frames were lost, and what only looks as if they were. The test decides what comes
//! in and when, so it knows by itself where a gap has to be.

use super::{
    BUFFER, Folder, Path, Recorder, SAME, SONG, Shape, Tape, TapeError, Track, World, ear, fs,
    is_silent, mono, read, recorded, second,
};
use tape::{Ear, Gap, Lost};

/// How many places are kept for each tape.
const MOST: usize = 4_096;

const fn gap(first: i64, frames: u64) -> Gap {
    Gap { first, frames }
}

/// An input whose buffers come when the test says so.
struct Card {
    ear: Ear,
    recorder: Recorder,
    rate: u32,
    /// How many frames were in the air until now, whether they arrived or not.
    passed: u64,
}

impl Card {
    fn new(rate: u32) -> Self {
        let (ear, inlet) = ear(Shape { rate, channels: 1 });
        let recorder = Recorder::new(inlet, |_| None);
        Self {
            ear,
            recorder,
            rate,
            passed: 0,
        }
    }

    fn start(&self, path: &Path) {
        self.recorder.start(mono(path.into()));
        self.recorder.settle();
    }

    /// These frames arrive, but their time is off by so many nanoseconds.
    fn come_late(&mut self, frames: u32, level: f32, late: u64) {
        let nanos = 1_000_000 + self.passed * 1_000_000_000 / u64::from(self.rate) + late;
        self.ear.hear(&vec![level; frames as usize], nanos);
        self.passed += u64::from(frames);
        // The writer never has more than a second to catch up with.
        if self.passed % u64::from(self.rate) < u64::from(frames) {
            self.recorder.settle();
        }
    }

    fn come(&mut self, frames: u32) {
        self.come_late(frames, 0.5, 0);
    }

    /// These don't.
    const fn lose(&mut self, frames: u32) {
        self.passed += frames as u64;
    }

    /// The gaps of a tape, as the recorder has them and as they are on the disk. Both have
    /// to be the same.
    fn gaps(&self, path: &Path) -> Vec<Gap> {
        self.recorder.settle();
        let state = self.recorder.state();
        assert_eq!(state.problem, None);
        let known = state.gaps.get(path);
        let known = known.map_or(vec![], |gaps| gaps.places().to_vec());
        let tape = Tape::open(path).expect("it is a tape");
        assert_eq!(tape.gaps().places(), known);
        known
    }

    /// How many frames were lost, and in how many places.
    fn lost(&self) -> (u64, u64) {
        self.recorder.settle();
        let state = self.recorder.state();
        (state.lost, state.places)
    }

    /// The same for all recordings that are over.
    fn lost_until_now(&self) -> (u64, u64) {
        self.recorder.settle();
        let state = self.recorder.state();
        (state.lost_until_now, state.places_until_now)
    }
}

#[test]
fn what_was_lost_is_added_up_once_for_each_recording_that_is_over() {
    let folder = Folder::new("gap-sums");
    let mut card = Card::new(SONG);
    let (one, other, next) = (folder.at("one"), folder.at("other"), folder.at("next"));
    card.start(&one);
    card.start(&other);
    card.come(480);
    card.lose(96);
    card.come(480);
    assert_eq!(card.lost_until_now(), (0, 0), "both go on");
    card.recorder.end(&one);
    assert_eq!(card.lost_until_now(), (0, 0), "the other one goes on");
    // More than a second, so that the next tape has nothing of this.
    (0..101).for_each(|_| card.come(480));
    // Nobody looks between the end of this one and the beginning of the next.
    card.recorder.end(&other);
    card.start(&next);
    assert_eq!(card.lost_until_now(), (96, 1));
    assert_eq!(card.lost(), (0, 0));
    card.lose(48);
    card.come(480);
    assert_eq!(card.lost_until_now(), (96, 1), "it isn't over yet");
    // Nothing comes for longer than ten seconds, which ends it by itself.
    card.lose(11 * SONG);
    card.come(480);
    assert_eq!(card.lost_until_now(), (96 + 48, 2));
    assert_eq!(card.lost_until_now(), (96 + 48, 2), "and that stays so");
}

#[test]
fn a_gap_is_kept_with_its_place_and_length_even_if_the_program_is_gone() {
    let folder = Folder::new("gap-places");
    let mut card = Card::new(SONG);
    card.start(&folder.at("tape"));
    card.come(256);
    card.lose(256);
    card.come(256);
    card.come(256);
    card.lose(1_000);
    card.come(256);
    let gaps = [gap(256, 256), gap(1_024, 1_000)];
    assert_eq!(card.gaps(&folder.at("tape")), gaps);
    assert_eq!(card.lost(), (1_256, 2));
    // What is on the disk while it still goes on is all that a program leaves behind that
    // never got to finish.
    for (from, to) in [("tape", "found"), ("tape.moments", "found.moments")] {
        fs::copy(folder.at(from), folder.at(to)).unwrap();
    }
    let found = Tape::open(&folder.at("found")).unwrap();
    assert_eq!(found.gaps().places(), gaps);
    assert_eq!((found.gaps().count(), found.gaps().frames()), (2, 1_256));
    let sound = read(&folder.at("found")).frames;
    assert_eq!(sound.len(), 2_280);
    for (at, frame) in sound.iter().enumerate() {
        let is_lost = (256..512).contains(&at) || (1_024..2_024).contains(&at);
        assert_eq!(is_silent(&[*frame]), is_lost, "{at}");
    }
}

#[test]
fn each_tape_has_its_own_places_but_what_is_lost_counts_once() {
    let folder = Folder::new("gap-tapes");
    let mut card = Card::new(SONG);
    let (first, later) = (folder.at("first"), folder.at("later"));
    card.start(&first);
    for _ in 0..100 {
        card.come(480);
    }
    card.lose(480);
    card.come(480);
    // This one has the last second as well, with the gap in it. The first buffer that began
    // at most a second before the last one did is the second one, from frame 480 on.
    card.start(&later);
    card.come(480);
    card.lose(96);
    card.come(480);
    assert_eq!(card.gaps(&first), [gap(48_000, 480), gap(49_440, 96)]);
    let gaps = [gap(48_000 - 480, 480), gap(49_440 - 480, 96)];
    assert_eq!(card.gaps(&later), gaps);
    assert_eq!(card.lost(), (576, 2));
    // One with a name that was there before begins again.
    card.start(&first);
    assert_eq!(card.gaps(&first).len(), 2, "both were in the last second");
    assert_eq!(card.lost(), (576, 2));
}

#[test]
fn what_was_lost_right_before_the_first_tape_counts_too() {
    let folder = Folder::new("gap-before");
    let mut card = Card::new(SONG);
    card.come(480);
    card.lose(48);
    card.come(480);
    card.start(&folder.at("tape"));
    assert_eq!(card.gaps(&folder.at("tape")), [gap(480, 48)]);
    assert_eq!(card.lost(), (48, 1));
    // The next recording has nothing to do with this one.
    card.recorder.end(&folder.at("tape"));
    assert_eq!(card.lost(), (48, 1), "it can still be said");
    for _ in 0..101 {
        card.come(480);
    }
    card.start(&folder.at("next"));
    assert_eq!(card.gaps(&folder.at("next")), []);
    assert_eq!(card.lost(), (0, 0));
    assert!(card.recorder.state().gaps.is_empty());
}

#[test]
fn more_than_24_frames_late_is_a_gap_and_24_are_not() {
    let folder = Folder::new("gap-edge");
    // Buffers that take a whole number of nanoseconds, and the last nanosecond that is not
    // more than 24 frames.
    for (rate, buffer, last) in [
        (44_100, 441, 544_217),
        (48_000, 48, 500_000),
        (96_000, 48, 250_000),
        (192_000, 48, 125_000),
    ] {
        for (late, lost) in [
            (last, 0),
            (last + 1, 24),
            // 25 frames and 32, which is the shortest callback that is written down.
            (25 * 1_000_000_000 / u64::from(rate) + 1, 25),
            (32 * 1_000_000_000 / u64::from(rate) + 1, 32),
        ] {
            let mut card = Card::new(rate);
            let path = folder.at(&format!("{rate}-{late}"));
            card.start(&path);
            card.come(buffer);
            card.come_late(buffer, 0.5, late);
            let gaps = [gap(buffer.into(), lost)];
            assert_eq!(card.gaps(&path), gaps[usize::from(lost == 0)..]);
            let sound = read(&path).frames;
            assert_eq!(sound.len() as u64, 2 * u64::from(buffer) + lost);
        }
    }
}

#[test]
fn silence_that_arrives_is_no_gap_and_does_not_hide_one() {
    let folder = Folder::new("gap-silence");
    let mut card = Card::new(SONG);
    card.start(&folder.at("tape"));
    for buffer in 0..400 {
        if buffer == 300 {
            card.lose(64);
        }
        card.come_late(256, 0.0, 0);
    }
    // Every sample of the tape is the same. Only the clock knows.
    assert!(is_silent(&read(&folder.at("tape")).frames));
    assert_eq!(card.gaps(&folder.at("tape")), [gap(300 * 256, 64)]);
}

#[test]
fn a_clock_that_drifts_is_no_gap_and_does_not_hide_one() {
    let folder = Folder::new("gap-drift");
    // The last one is ten times as wrong as two sound cards that somebody can buy.
    for fast in [-250.0, 250.0, -1_000.0] {
        // After 20 s it is off by 240 frames or 960. The lost callback is the only gap.
        let path = folder.at(&format!("{fast}"));
        let world = World {
            fast_in: fast,
            missing: Some(3_750),
            ..SAME
        };
        let state = recorded(&world, &path, 24);
        let tape = Tape::open(&path).unwrap();
        let [found] = tape.gaps().places()[..] else {
            panic!("{fast}: {:?}", tape.gaps());
        };
        assert_eq!(found.first, i64::from(3_750 * BUFFER), "{fast}");
        // Both of its ends are off by up to a third of a frame, and the last clock makes it a
        // quarter of a frame longer. So one more or less is as close as it gets.
        assert!(found.frames.abs_diff(BUFFER.into()) <= 1, "{found:?}");
        assert_eq!((state.lost, state.places), (found.frames, 1), "{fast}");
    }
}

#[test]
fn callbacks_of_any_size_are_no_gap_and_do_not_hide_one() {
    const SIZES: [u32; 10] = [32, 1_024, 4_096, 37, 500, 1, 2_000, 64, 480, 33];
    let folder = Folder::new("gap-sizes");
    for lost in 0..=SIZES.len() {
        let mut card = Card::new(SONG);
        let path = folder.at(&format!("{lost}"));
        card.start(&path);
        let mut gaps = vec![];
        let mut on_tape = 0;
        for (at, size) in SIZES.into_iter().chain(SIZES).enumerate() {
            // None the last time.
            if at == lost + 5 && lost < SIZES.len() {
                card.lose(size);
                // Those of 24 frames or less can't be told from an unsteady clock.
                if size > 24 {
                    gaps.push(gap(on_tape, size.into()));
                    on_tape += i64::from(size);
                }
            } else {
                card.come(size);
                on_tape += i64::from(size);
            }
        }
        assert_eq!(card.gaps(&path), gaps, "{lost}");
        let sound = read(&path).frames;
        assert_eq!(i64::try_from(sound.len()).unwrap(), on_tape);
    }
}

#[test]
fn after_so_many_places_it_is_only_counted_how_many_more_there_are() {
    let folder = Folder::new("gap-many");
    let mut card = Card::new(SONG);
    let path = folder.at("tape");
    card.start(&path);
    card.recorder.line().heard(0, 1_000_000);
    card.come(32);
    for _ in 0..MOST + 10 {
        card.lose(32);
        card.come(32);
    }
    let gaps = card.gaps(&path);
    let all: Vec<_> = (0..4_096).map(|at| gap(32 + at * 64, 32)).collect();
    assert_eq!(gaps, all);
    assert_eq!(card.lost(), (4_106 * 32, 4_106));
    let tape = Tape::open(&path).unwrap();
    let known = tape.gaps();
    assert_eq!((known.count(), known.frames()), (4_106, 4_106 * 32));
    // Whoever asks for a part is told whether that can be all of it.
    let end = 4_096 * 64;
    for (to, may_have_more) in [(end, false), (end + 1, true)] {
        let gaps = vec![gap(end - 32, 32)];
        let lost = Lost {
            gaps,
            may_have_more,
        };
        assert_eq!(tape.lost((end - 64, to), SONG), Ok(lost));
    }
}

/// A tape of so many frames that nobody recorded, with these words beside it.
fn written(folder: &Folder, frames: usize, beside: &str) -> Tape {
    let path = folder.at("tape");
    fs::write(&path, sound::write(SONG, &vec![[0.5; 2]; frames])).expect("there is room");
    fs::write(folder.at("tape.moments"), beside).expect("there is room");
    Tape::open(&path).expect("it is a tape")
}

#[test]
fn a_tape_from_before_places_were_kept_still_opens() {
    let folder = Folder::new("gap-old");
    let tape = written(&folder, 9_600, "in 0 1000\nout 0 1000\nin 4800 100001000\n");
    assert_eq!((tape.gaps().count(), tape.gaps().places()), (0, &[][..]));
    assert_eq!(tape.lost((0, 9_600), SONG), Ok(Lost::default()));
    let made = tape.make((0, 9_600), SONG, &folder.at("clip")).unwrap();
    assert_eq!((made.first, made.frames), (0, 9_600));
}

#[test]
fn damage_beside_a_tape_cannot_make_up_places_or_take_up_room() {
    let folder = Folder::new("gap-damage");
    let begin = "in 0 1000\nout 0 1000\n";
    let huge = i64::MAX;
    let words = format!(
        "{begin}lost 100 50\nlost 100 50\nlost 120 5\nlost 200 0\nlost 200 -5\nlost -200 5\n\
         lost 200\nlost\nlost a b\nlost 99999999999999999999 1\nlost 200 10\n\
         lost {huge} {huge}\nlost 9000 {huge}\nlost 9500 1\n"
    );
    // The one from 9,000 on ends with the tape, and nothing can come after that.
    let tape = written(&folder, 9_600, &words);
    let left = [gap(100, 50), gap(200, 10), gap(9_000, 600)];
    assert_eq!(tape.gaps().places(), left);
    assert_eq!((tape.gaps().count(), tape.gaps().frames()), (3, 660));
    // A hundred thousand don't take more room than the most that a recorder keeps.
    let many = (0..100_000).map(|at| format!("lost {} 1\n", at * 2));
    let words = begin.to_owned() + &many.collect::<String>();
    let tape = written(&folder, 200_000, &words);
    assert_eq!(tape.gaps().places().len(), MOST);
    assert_eq!(
        (tape.gaps().count(), tape.gaps().frames()),
        (100_000, 100_000)
    );
}

/// The moments say that a second came in, and the file has less. The disk has lost the rest.
#[test]
fn a_tape_that_is_shorter_than_its_moments_says_what_is_gone() {
    let folder = Folder::new("gap-short");
    let words = "in 0 1000\nout 0 1000\nin 24000 500001000\nlost 30000 480\n\
                 in 48000 1000001000\nout 48000 1000001000\n";
    for (left, gone) in [
        (48_000, vec![gap(30_000, 480)]),
        (40_000, vec![gap(30_000, 480), gap(40_000, 8_000)]),
        (30_100, vec![gap(30_000, 100), gap(30_100, 17_900)]),
        (10_000, vec![gap(10_000, 38_000)]),
        (0, vec![gap(0, 48_000)]),
    ] {
        let tape = written(&folder, left, words);
        assert_eq!(tape.gaps().places(), gone, "{left}");
        let _the_last = fs::remove_file(folder.at("clip"));
        let made = tape.make((0, 48_000), SONG, &folder.at("clip")).unwrap();
        assert_eq!((made.first, made.frames), (0, 48_000));
        assert!(made.is_untouched);
        let sound = read(&folder.at("clip")).frames;
        assert!(
            sound[..left]
                .iter()
                .all(|frame| frame[0].to_bits() == 0.5_f32.to_bits())
        );
        assert!(is_silent(&sound[left..]));
        // Two that touch are one place.
        let said = tape.lost_in(&made, SONG).unwrap().gaps;
        let first = gone[0].first;
        let frames = gone.iter().map(|gap| gap.frames).sum();
        let is_one = left < 40_000;
        let expected = if is_one {
            vec![gap(first, frames)]
        } else {
            gone
        };
        assert_eq!(said, expected, "{left}");
    }
}

/// Whoever looks at a tape while it goes on sees one file a little earlier than the other.
/// A block is as short as it can be with a moment of its own, so that some of them are
/// written in between.
#[test]
fn a_tape_that_goes_on_never_looks_as_if_something_was_gone() {
    let folder = Folder::new("gap-live");
    let path = folder.at("tape");
    let mut card = Card::new(1_000);
    card.start(&path);
    card.come(100);
    card.recorder.settle();
    let is_over = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        let looks = scope.spawn(|| {
            let mut looks = 0;
            while !is_over.load(std::sync::atomic::Ordering::SeqCst) {
                assert_eq!(Tape::open(&path).unwrap().gaps().places(), []);
                looks += 1;
            }
            looks
        });
        for _ in 0..10_000 {
            card.come(100);
            card.come(100);
            card.recorder.settle();
        }
        is_over.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(looks.join().expect("it never saw a gap") > 0);
    });
}

/// Damage takes the line that it is in, and leaves the sound.
#[test]
fn a_byte_that_is_no_text_only_takes_its_own_line() {
    let folder = Folder::new("gap-byte");
    let whole = "in 0 1000\nout 0 1000\nlost 100 50\nlost 200 10\nout 4800 100001000\n";
    let _whole = written(&folder, 9_600, whole);
    let mut bytes = whole.as_bytes().to_vec();
    let at = whole.find("100 50").unwrap();
    bytes[at] = 0xFF;
    fs::write(folder.at("tape.moments"), bytes).unwrap();
    let tape = Tape::open(&folder.at("tape")).unwrap();
    assert_eq!(tape.gaps().places(), [gap(200, 10)]);
    let made = tape.make((0, 9_600), SONG, &folder.at("clip")).unwrap();
    assert!(made.is_untouched);
}

#[test]
fn a_last_line_that_was_cut_off_says_nothing() {
    let folder = Folder::new("gap-cut");
    // The rest of the last number is missing: it was 480, and 100001000.
    let begin = "in 0 1000\nout 0 1000\n";
    let tape = written(&folder, 9_600, &format!("{begin}lost 100 48"));
    assert_eq!(tape.gaps().count(), 0);
    let whole = "in 0 1000\nout 0 1000\nout 4800 100001000\n";
    for cut in ["", "out 9600 2000"] {
        let tape = written(&folder, 9_600, &format!("{whole}{cut}"));
        let _the_last = fs::remove_file(folder.at("clip"));
        let made = tape.make((0, 9_600), SONG, &folder.at("clip")).unwrap();
        assert_eq!((made.first, made.frames), (0, 9_600), "{cut}");
        assert!(made.is_untouched);
    }
}

#[test]
fn a_part_of_the_song_is_told_where_its_clip_is_silent() {
    let folder = Folder::new("gap-part");
    let world = World {
        missing: Some(900),
        ..SAME
    };
    recorded(&world, &folder.at("tape"), 8);
    let tape = Tape::open(&folder.at("tape")).unwrap();
    // The song began 16,800 frames in.
    let first = i64::from(900 * BUFFER) - 16_800;
    let end = first + i64::from(BUFFER);
    let lost = |part| tape.lost(part, SONG).unwrap().gaps;
    let hole = gap(first, BUFFER.into());
    assert_eq!(lost((0, second(6))), [hole]);
    // Only what is in the part, up to its very edges.
    assert_eq!(lost((first + 6, second(6))), [gap(first + 6, 250)]);
    assert_eq!(lost((0, first + 6)), [gap(first, 6)]);
    assert_eq!(lost((first + 1, first + 2)), [gap(first + 1, 1)]);
    for part in [(0, first), (end, second(6)), (end, first), (first, first)] {
        assert_eq!(lost(part), [], "{part:?}");
    }
    assert_eq!(lost((i64::MIN, i64::MAX)), [hole]);
    let part = (second(1), second(6));
    let made = tape.make(part, SONG, &folder.at("clip")).unwrap();
    assert!(made.is_untouched);
    let sound = read(&folder.at("clip")).frames;
    let at = |frame: i64| usize::try_from(frame - made.first).unwrap();
    assert!(is_silent(&sound[at(first)..at(end)]));
    assert!(!is_silent(&sound[at(first) - 1..at(first)]));
    assert!(!is_silent(&sound[at(end)..=at(end)]));
}

#[test]
fn with_two_clocks_a_place_is_where_it_was_heard() {
    let folder = Folder::new("gap-clocks");
    let missing = Some(1_500);
    let (fast_in, fast_out) = (230.0, -190.0);
    // The second one is moved by the devices before it, and the third one after it.
    for (name, input, later) in [
        ("alike", SONG, SAME.later),
        ("before", SONG, (5.0, 1_800.0)),
        ("after", SONG, (9.5, 1_800.0)),
        ("rate", 44_100, SAME.later),
    ] {
        let world = World {
            input,
            fast_in,
            fast_out,
            later,
            missing,
        };
        recorded(&world, &folder.at(name), 12);
        let tape = Tape::open(&folder.at(name)).unwrap();
        let lost = tape.lost((0, second(11)), SONG).unwrap();
        assert!(!lost.may_have_more);
        let [found] = lost.gaps[..] else {
            panic!("{name}: {:?}", lost.gaps);
        };
        let when = |buffer: u32| {
            let rate = f64::from(input) * (1.0 + fast_in / 1e6);
            world.heard(f64::from(buffer * BUFFER) / rate)
        };
        #[expect(clippy::cast_precision_loss, reason = "it is a few seconds")]
        let is_near = |frame: i64, heard: f64| (frame as f64 - heard).abs() < 1.0;
        let (first, end) = (when(1_500), when(1_501));
        assert!(is_near(found.first, first), "{name}: {first} {found:?}");
        assert!(is_near(found.end(), end), "{name}: {end} {found:?}");
    }
}

#[test]
fn where_the_song_jumps_a_place_can_be_heard_whole_in_part_twice_or_never() {
    let folder = Folder::new("gap-jump");
    // Half a second in which frame q of the song was heard with frame q of the tape. A fifth
    // of a second later it is another one, for good.
    let lost = |part, then: i64, lost: &str| {
        let words = format!(
            "in 0 0\nin 96000 2000000000\nout 0 0\nout 24000 500000000\n\
             out {then} 700000000\nout {} 1200000000\n{lost}",
            then + 24_000
        );
        written(&folder, 96_000, &words).lost(part, SONG).unwrap()
    };
    let tape = |then, places: &str| lost((0, 60_000), then, places).gaps;
    // 4,800 frames later from now on: from 28,800 on it is the tape 4,800 frames further on,
    // and what is between them was never heard.
    assert_eq!(tape(28_800, "lost 100 50\n"), [gap(100, 50)]);
    assert_eq!(tape(28_800, "lost 29000 100\n"), []);
    assert_eq!(tape(28_800, "lost 33500 200\n"), [gap(28_800, 100)]);
    // One that goes on over the jump is silent all the way.
    assert_eq!(tape(28_800, "lost 28000 8000\n"), [gap(28_000, 3_200)]);
    // 4,800 frames earlier: what came in from 33,600 up to 38,400 is there twice.
    let twice = [gap(34_000, 100), gap(38_800, 100)];
    assert_eq!(tape(38_400, "lost 34000 100\n"), twice);
    // Before the jump the tape gets to where no more places are kept, and after it back to
    // some that are: 596 from 35,000 on, and then 1,296 from 33,600 on.
    let many = (0..4_097).map(|at| format!("lost {} 1\n", 28_000 + at * 2));
    let many = lost((35_000, 60_000), 38_400, &many.collect::<String>());
    assert_eq!((many.gaps.len(), many.may_have_more), (596 + 1_296, true));
    assert_eq!(many.gaps[595..597], [gap(36_190, 1), gap(38_400, 1)]);
}

/// The song is 0.3 of a frame behind at first and 0.7 five seconds later. One shift is close
/// enough for all of that, so the clip has the very frames of the tape. A second after it
/// the song jumps, and that is none of its business.
#[test]
fn a_clip_is_silent_exactly_where_it_says() {
    let folder = Folder::new("gap-exact");
    let gaps = [10_000_usize, 120_000, 230_000];
    let mut sound = vec![[0.5; 2]; 480_000];
    for gap in gaps {
        sound[gap..gap + 100].fill([0.0; 2]);
    }
    fs::write(folder.at("tape"), sound::write(SONG, &sound)).unwrap();
    let words = "in 0 0\nin 480000 10000000000\nout 0 6250\nout 240000 5000014583\n\
                 out 292800 6000000000\nout 340800 7000000000\n";
    let lost = gaps.map(|gap| format!("lost {gap} 100\n")).concat();
    fs::write(folder.at("tape.moments"), format!("{words}{lost}")).unwrap();
    let tape = Tape::open(&folder.at("tape")).unwrap();
    let made = tape.make((second(2), second(3)), SONG, &folder.at("clip"));
    let made = made.unwrap();
    assert!(made.is_untouched);
    assert_eq!((made.first, made.frames), (0, 240_000));
    let sound = read(&folder.at("clip")).frames;
    let silent = (0..).zip(&sound).filter(|(_, frame)| frame[0] == 0.0);
    let silent: Vec<i64> = silent.map(|(at, _)| at).collect();
    assert_eq!(silent.len(), 300);
    let lost = tape.lost_in(&made, SONG).unwrap();
    let said: Vec<_> = lost
        .gaps
        .iter()
        .flat_map(|gap| gap.first..gap.end())
        .collect();
    assert_eq!(said, silent);
}

#[test]
fn nobody_can_say_where_it_was_heard_if_no_song_was() {
    let folder = Folder::new("gap-nobody");
    let mut card = Card::new(SONG);
    card.start(&folder.at("tape"));
    card.come(256);
    card.lose(256);
    card.come(256);
    let gaps = card.gaps(&folder.at("tape"));
    assert_eq!(gaps, [gap(256, 256)]);
    let tape = Tape::open(&folder.at("tape")).unwrap();
    assert_eq!(tape.lost((0, 768), SONG), Err(TapeError::Empty));
}

#[test]
fn both_sides_are_silent_in_the_same_places() {
    let folder = Folder::new("gap-sides");
    let shape = Shape {
        rate: SONG,
        channels: 2,
    };
    let (mut ear, inlet) = ear(shape);
    let recorder = Recorder::new(inlet, |_| None);
    let path = folder.at("tape");
    recorder.start(Track {
        path: path.clone(),
        first: 0,
        is_stereo: true,
    });
    recorder.settle();
    ear.hear(&[0.5; 2 * 96], 1_000);
    ear.hear(&[0.25; 2 * 96], 1_000 + 4_000_000);
    recorder.settle();
    let tape = Tape::open(&path).unwrap();
    assert_eq!(tape.gaps().places(), [gap(96, 96)]);
    let sound = read(&path).frames;
    assert!(is_silent(&sound[96..192]));
    assert_eq!((sound[95], sound[192]), ([0.5; 2], [0.25; 2]));
}
