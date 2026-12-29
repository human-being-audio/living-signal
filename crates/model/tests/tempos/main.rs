//! Performances of songs whose tempo and time signature change, against a list of
//! where every single frame is. The list is what the transport of a device says,
//! which `crates/timing` compares with a playhead that never rounds.

mod changes;

use model::{
    Action, Clip, ClipId, Note, NoteEvent, Performance, Placement, Scene, Song, SongError, Source,
};
use timing::{
    Curve, Loop, Meter, MeterChange, MeterMap, Occurrence, Pulse, Quarters, TempoMap, TempoPoint,
    Transport, TransportHistory,
};

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

const fn at(frame: i64) -> Occurrence {
    Occurrence::new(frame)
}

fn hold(beat: Quarters, speed: i64) -> TempoPoint {
    TempoPoint {
        at: beat,
        speed: q(speed, 1),
        curve: Curve::Hold,
    }
}

fn ramp(beat: Quarters, speed: i64) -> TempoPoint {
    TempoPoint {
        curve: Curve::Ramp,
        ..hold(beat, speed)
    }
}

fn map(sample_rate: u32, points: &[TempoPoint]) -> TempoMap {
    TempoMap::new(sample_rate, points.to_vec()).expect("valid in these tests")
}

fn meters(changes: &[(u32, u8, u8)]) -> MeterMap {
    let change = |&(bar, beats, unit): &_| MeterChange {
        bar,
        meter: Meter::new(beats, unit).expect("a real meter"),
    };
    MeterMap::new(changes.iter().map(change).collect()).expect("valid in these tests")
}

fn clip(length: Quarters, notes: &[(Quarters, Quarters, u8)]) -> Clip {
    let note = |&(at, length, key)| Note {
        at,
        length,
        key,
        ..Note::default()
    };
    Clip::new(length, notes.iter().map(note).collect()).expect("a valid clip")
}

fn placed(clip: u32, at: i64, length: i64) -> Placement {
    Placement {
        rolls: timing::Rolls::default(),
        clip: ClipId::new(clip),
        at: q(at, 1),
        length: q(length, 1),
        offset: Quarters::ZERO,
    }
}

fn launch(clip: u32) -> Action {
    Action::Launch(ClipId::new(clip))
}

type Events = Vec<(Occurrence, NoteEvent)>;

fn play_all(performance: &mut Performance, song: &Song, end: i64) -> Vec<Events> {
    let play = |track| {
        performance
            .play(song, track, at(end))
            .expect("it fits")
            .notes
    };
    (0..song.track_count()).map(play).collect()
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        u32::try_from(self.0 % u64::from(sides)).expect("less than a u32")
    }

    fn eighths(&mut self, sides: u32) -> Quarters {
        q(self.below(sides).into(), 8)
    }

    /// Up to eight tempos from beat 0 on. In a lone one an eighth lasts two frames.
    fn points(&mut self, known: &[TempoPoint]) -> Vec<TempoPoint> {
        let mut points = known.to_vec();
        for _ in 0..=self.below(4) {
            let beat = points.last().map_or(Quarters::ZERO, |last| last.at);
            let later = q(i64::from(1 + self.below(40)), 8);
            let beat = if points.is_empty() {
                beat
            } else {
                beat.plus(later).expect("small")
            };
            let speed = i64::from(40 + self.below(260));
            points.push([hold, ramp][self.below(2) as usize](beat, speed));
        }
        points
    }
}

fn random_song(dice: &mut Dice, tempo: &TempoMap) -> Song {
    let clips = (0..4).map(|_| {
        let length = 2 + dice.below(20);
        let mut notes = vec![];
        for key in 60..60 + u8::try_from(dice.below(3)).expect("small") {
            let mut at = dice.below(4);
            while at < length {
                let long = 1 + dice.below(length - at);
                notes.push((q(at.into(), 8), q(long.into(), 8), key));
                at += long + dice.below(3);
            }
        }
        clip(q(length.into(), 8), &notes)
    });
    let clips: Vec<_> = clips.collect();
    let tracks = (0..3).map(|_| {
        let mut at = q(0, 1);
        let mut placements = vec![];
        for _ in 0..dice.below(6) {
            at = at.plus(dice.eighths(9)).expect("small");
            let length = dice.eighths(40).plus(q(1, 8)).expect("small");
            placements.push(Placement {
                rolls: timing::Rolls::default(),
                clip: ClipId::new(dice.below(4)),
                at,
                length,
                offset: q(dice.below(2).into(), 8),
            });
            at = at.plus(length).expect("small");
        }
        placements
    });
    let tracks = tracks.collect();
    Song::new(tempo, clips, tracks).expect("valid")
}

/// What changed on the way, and from which frame on.
#[derive(Clone)]
enum Change {
    Loop(Option<Loop>),
    Tempo(TempoMap),
}

/// The beat that is played on every frame, and how much of that had been repeated.
struct Walked {
    beats: Vec<Quarters>,
    repeated: Vec<Quarters>,
    passes: Vec<u64>,
}

impl Walked {
    fn new(tempo: &TempoMap, first: Option<Loop>, changes: &[(i64, Change)], frames: i64) -> Self {
        let mut history = TransportHistory::new(at(0), Quarters::ZERO, tempo, first, 4_096)
            .expect("valid in these tests");
        let (mut tempo, mut asked) = (tempo.clone(), first);
        let mut walked = Self {
            beats: vec![],
            repeated: vec![],
            passes: vec![],
        };
        // What it comes back to at the end of the pass that is under way.
        let (mut looping, mut repeated, mut pass) = (first, Quarters::ZERO, 0);
        for frame in 0..frames {
            for (_, change) in changes.iter().filter(|(from, _)| *from == frame) {
                match change {
                    Change::Loop(next) => asked = *next,
                    Change::Tempo(next) => tempo = next.clone(),
                }
                let repeat = asked.map(|on| tempo.repeat(on).expect("long enough"));
                let pulse = Pulse::from(&tempo);
                let told = history.go_on(at(frame), &pulse, repeat.as_ref());
                told.expect("valid in these tests");
            }
            history.record_to(at(frame + 1)).expect("there is room");
            let now = match history.at(at(frame)) {
                Ok(Transport::Rolling(now)) => now,
                other => unreachable!("it rolls: {other:?}"),
            };
            if now.pass > pass {
                assert_eq!(now.pass, pass + 1);
                let length = looping.expect("it came back").length().expect("small");
                (repeated, pass) = (repeated.plus(length).expect("small"), now.pass);
            }
            if changes.iter().any(|(from, _)| *from == frame) {
                looping = asked;
            }
            walked
                .beats
                .push(now.position.plus(repeated).expect("small"));
            walked.repeated.push(repeated);
            walked.passes.push(pass);
        }
        walked
    }

    /// The first frame at or after a beat, by looking at them.
    fn frame_at(&self, beat: Quarters) -> i64 {
        let first = self.beats.partition_point(|there| *there < beat);
        i64::try_from(first).expect("a few frames")
    }

    /// Which keys of a repeating clip sound on one frame, straight from the
    /// definition: some repeat of some note covers it.
    fn covered(&self, song: &Song, clip: ClipId, start: Quarters, frame: i64) -> Vec<u8> {
        let clip = song.clip(clip).expect("a real clip");
        let mut keys = vec![];
        for repeat in 0..400 {
            let base = clip.length().times(repeat).and_then(|by| start.plus(by));
            let base = base.expect("small");
            if self.frame_at(base) > frame {
                break;
            }
            for note in clip.notes() {
                let from = base.plus(note.at).expect("small");
                let to = from.plus(note.length).expect("small");
                if (self.frame_at(from)..self.frame_at(to)).contains(&frame) {
                    keys.push(note.key);
                }
            }
        }
        keys.sort_unstable();
        keys
    }

    /// What the Arrangement sounds on one frame.
    fn arranged(&self, song: &Song, track: usize, frame: i64) -> Vec<u8> {
        let repeated = self.repeated[usize::try_from(frame).expect("a frame")];
        let shifted = |beat: Quarters| self.frame_at(beat.plus(repeated).expect("small"));
        let here = song.track(track).iter().find(|placed| {
            let end = placed.at.plus(placed.length).expect("small");
            (shifted(placed.at)..shifted(end)).contains(&frame)
        });
        here.map_or(vec![], |placed| {
            let start = placed.at.minus(placed.offset);
            let start = start.and_then(|start| start.plus(repeated));
            self.covered(song, placed.clip, start.expect("small"), frame)
        })
    }
}

/// Follow note events frame by frame, insisting that they pair up.
fn sounding(events: &Events, frames: i64) -> Vec<Vec<u8>> {
    let mut events = events.iter().peekable();
    let mut keys: Vec<u8> = vec![];
    let after = |frame| {
        while let Some((_, event)) = events.next_if(|(at, _)| at.get() == frame) {
            match *event {
                NoteEvent::On { key, .. } => {
                    assert!(!keys.contains(&key), "{key} started twice at {frame}");
                    keys.push(key);
                }
                NoteEvent::Off { key, .. } => {
                    let held = keys.iter().position(|&held| held == key);
                    keys.remove(held.expect("a note ends only once"));
                }
            }
        }
        keys.sort_unstable();
        keys.clone()
    };
    let heard = (0..frames).map(after).collect();
    assert_eq!(events.next(), None, "events out of order");
    heard
}

/// Launch something soon, and write down what that means for every track.
fn perform(
    dice: &mut Dice,
    performance: &mut Performance,
    song: &Song,
    frame: i64,
    launched: &mut [Vec<(Quarters, Source)>],
) {
    let mut action = || match dice.below(6) {
        0 => Action::Stop,
        1 => Action::BackToArrangement,
        2 => Action::Leave,
        _ => launch(dice.below(4)),
    };
    let scene = Scene(vec![action(), action(), action()]);
    let now = performance.route().quarters_at(at(frame));
    let eighths = now.and_then(|now| now.whole_steps(q(1, 8)));
    let beat = q(eighths.expect("small") + 1 + i64::from(dice.below(9)), 8);
    performance
        .commit(song, &scene, beat)
        .expect("it is not too late");
    for (launched, action) in launched.iter_mut().zip(&scene.0) {
        let to = match *action {
            Action::Leave => continue,
            Action::Stop => Source::Stopped,
            Action::BackToArrangement => Source::Arrangement,
            Action::Launch(clip) => Source::Launcher(clip),
        };
        launched.retain(|&(at, _)| at < beat);
        launched.push((beat, to));
    }
}

#[test]
fn random_performances_sound_like_their_definition_at_any_tempo() {
    const FRAMES: i64 = 1_200;
    let (mut scenes, mut wraps, mut tempos, mut replays, mut refused) = (0, 0, 0, 0, 0);
    for seed in 1..=300 {
        let mut dice = Dice(seed);
        let mut points = dice.points(&[]);
        let mut song = random_song(&mut dice, &map(100, &points));
        let any_loop = |dice: &mut Dice| {
            let start = dice.eighths(60);
            let end = start.plus(q(4 + i64::from(dice.below(40)), 8)).unwrap();
            Loop::new(start, end)
        };
        let looping = any_loop(&mut dice).filter(|_| seed % 2 == 0);
        let first = song.tempo().clone();
        let mut performance = Performance::new(&song);
        if let Some(looping) = looping {
            performance = performance.in_loop(looping).unwrap();
        }
        let (mut heard, mut frame) = (vec![vec![]; 3], 0);
        let mut changes: Vec<(i64, Change)> = vec![];
        let mut launched: Vec<Vec<(Quarters, Source)>> = vec![vec![]; 3];
        while frame < FRAMES {
            frame = (frame + 1 + i64::from(dice.below(90))).min(FRAMES);
            let events = play_all(&mut performance, &song, frame);
            for (all, new) in heard.iter_mut().zip(events) {
                all.extend(new);
            }
            let from = frame + i64::from(dice.below(20));
            if seed % 3 > 0 && dice.below(5) == 0 {
                let next = any_loop(&mut dice).filter(|_| dice.below(3) > 0);
                performance.change_loop(at(from), next).unwrap();
                changes.retain(|&(at, _)| at < from);
                changes.push((from, Change::Loop(next)));
            } else if dice.below(6) == 0 {
                let now = performance.route().quarters_at(at(from)).unwrap();
                let place = performance.place(now).unwrap();
                let known = points.iter().take_while(|point| point.at <= place).count();
                let next = dice.points(&points[..known]);
                let last_eighth = place.whole_steps(q(1, 8)).unwrap();
                let tempo = map(100, &next);
                let is_later = next
                    .get(known)
                    .is_none_or(|new| new.at > q(last_eighth + 1, 8));
                if is_later && performance.change_tempo(at(from), &tempo).is_ok() {
                    let tracks = (0..3).map(|track| song.track(track).to_vec()).collect();
                    let after = Song::new(&tempo, song.clips().to_vec(), tracks).unwrap();
                    performance.follow(&song, &after, at(0)).unwrap();
                    (song, points) = (after, next);
                    let asked = performance.route().looping();
                    changes.retain(|&(at, _)| at < from);
                    changes.push((from, Change::Loop(asked)));
                    changes.push((from, Change::Tempo(tempo)));
                    tempos += 1;
                }
            }
            if dice.below(2) == 0 {
                perform(&mut dice, &mut performance, &song, frame, &mut launched);
                scenes += 1;
            }
        }
        let walked = Walked::new(&first, looping, &changes, FRAMES);
        wraps += walked.passes.last().unwrap();
        for track in 0..3 {
            let heard = sounding(&heard[track], FRAMES);
            for (frame, heard) in (0..).zip(heard) {
                let begun = |&&(beat, _): &&(Quarters, _)| walked.frame_at(beat) <= frame;
                let expected = match launched[track].iter().rev().find(begun) {
                    None | Some((_, Source::Arrangement)) => walked.arranged(&song, track, frame),
                    Some((_, Source::Stopped)) => vec![],
                    Some(&(beat, Source::Launcher(clip))) => {
                        walked.covered(&song, clip, beat, frame)
                    }
                };
                assert_eq!(heard, expected, "seed {seed}, track {track}, frame {frame}");
            }
        }
        let end = performance.route().quarters_at(at(FRAMES)).unwrap();
        match performance.capture(&song, end) {
            Ok(captured) => {
                let replay = play_all(&mut Performance::new(&captured), &captured, FRAMES);
                assert_eq!(replay, heard, "seed {seed}: replay");
                replays += 1;
            }
            Err(why) => {
                assert_eq!(why, SongError::LoopInRamp, "seed {seed}");
                refused += 1;
            }
        }
    }
    let counts = [scenes, tempos, replays, refused];
    assert!(
        scenes > 2_000 && tempos > 150 && wraps > 500,
        "{counts:?}, {wraps}"
    );
    assert!(replays > 120 && refused > 20, "{counts:?}");
}

/// Everything falls on a frame, so places in the song are frames of it too.
#[test]
fn a_take_has_the_tempos_of_the_song_and_sounds_like_its_pass() {
    const FRAMES: i64 = 1_500;
    let mut all = 0;
    for seed in 1..=150 {
        let mut dice = Dice(seed);
        // At these speeds an eighth of a beat is 12, 6, 4, 3 or 2 frames.
        let mut points = vec![];
        let mut beat = Quarters::ZERO;
        for _ in 0..=dice.below(6) {
            let speed = [60, 120, 180, 240, 360][dice.below(5) as usize];
            points.push(hold(beat, speed));
            beat = beat.plus(q(i64::from(1 + dice.below(40)), 8)).unwrap();
        }
        let tempo = map(96, &points);
        let song = random_song(&mut dice, &tempo);
        let start = dice.eighths(40);
        let end = start.plus(q(8 + i64::from(dice.below(40)), 8)).unwrap();
        let looping = Loop::new(start, end).unwrap();
        let mut performance = Performance::new(&song).in_loop(looping).unwrap();
        for _ in 0..6 {
            let mut action = || match dice.below(5) {
                0 => Action::Stop,
                1 => Action::BackToArrangement,
                2 => Action::Leave,
                _ => launch(dice.below(4)),
            };
            let scene = Scene(vec![action(), action(), action()]);
            let beat = dice.eighths(200);
            performance.commit(&song, &scene, beat).unwrap();
        }
        let live = play_all(&mut performance, &song, FRAMES);
        let live: Vec<_> = live.iter().map(|events| sounding(events, FRAMES)).collect();
        let walked = Walked::new(&tempo, Some(looping), &[], FRAMES);
        let until = performance.route().quarters_at(at(FRAMES)).unwrap();
        let takes = performance.takes(&song, until).unwrap();
        for take in &takes {
            assert_eq!(take.song.pulse(), song.pulse());
        }
        let heard: Vec<Vec<_>> = takes
            .iter()
            .map(|take| {
                let heard = play_all(&mut Performance::new(&take.song), &take.song, 4_000);
                heard.iter().map(|events| sounding(events, 4_000)).collect()
            })
            .collect();
        for frame in 0..usize::try_from(FRAMES).unwrap() {
            let place = walked.beats[frame].minus(walked.repeated[frame]).unwrap();
            let there = tempo.frame_at(place).unwrap();
            assert_eq!(tempo.quarters_at(there), place, "it falls on a frame");
            let (there, pass) = (usize::try_from(there.get()).unwrap(), walked.passes[frame]);
            let take = &heard[usize::try_from(pass).unwrap()];
            for track in 0..3 {
                let here = (&take[track][there], &live[track][frame]);
                assert_eq!(here.0, here.1, "seed {seed}, pass {pass}, frame {frame}");
            }
        }
        all += takes.len();
    }
    assert!(all > 600, "only {all}");
}
