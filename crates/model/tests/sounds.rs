//! Which part of which sound is heard on every frame. The truth here is worked out
//! frame by frame, in sixteenths of a beat and with arithmetic of its own.

use model::{
    Action, Clip, ClipId, Cue, Cut, Note, NoteEvent, Performance, Placement, Played, Scene, Song,
};
use timing::{Curve, Latency, Loop, Occurrence, Quarters, Tempo, TempoMap, TempoPoint};

const fn at(frame: i64) -> Occurrence {
    Occurrence::new(frame)
}

/// Sixteenths of a beat.
fn q(units: i64) -> Quarters {
    Quarters::new(units, 16).expect("a real fraction")
}

/// 700 frames in a second and 130 beats in a minute, which never meet on a beat.
fn tempo() -> TempoMap {
    let tempo = Tempo::new(700, 130, 1).expect("a real tempo");
    TempoMap::steady(tempo).expect("a playable one")
}

const fn hold(at: Quarters, speed: u32) -> TempoPoint {
    TempoPoint {
        at,
        speed: Quarters::whole(speed),
        curve: Curve::Hold,
    }
}

/// The first frame at or after a beat, in sixteenths: 700 × 60 ÷ (130 × 16) for each.
const fn frame(units: i64) -> i64 {
    -((-units * 42_000).div_euclid(2_080))
}

/// Where a sound is on a frame, if there is one: which, and how far into it.
type Heard = Option<(u64, i64)>;

/// A clip's length, and the pieces of sound in it.
#[derive(Clone, Debug)]
struct Loud {
    length: i64,
    cuts: Vec<Piece>,
}

/// Which sound and from which frame, and where in the clip, for how long at most, and
/// what is missing before it.
#[derive(Clone, Copy, Debug)]
struct Piece {
    sound: u64,
    from: i64,
    at: i64,
    length: Option<i64>,
    offset: i64,
}

impl Piece {
    const fn whole(sound: u64, from: i64) -> Self {
        Self {
            sound,
            from,
            at: 0,
            length: None,
            offset: 0,
        }
    }
}

/// Which clip, from where to where, and how far into it.
type Placed = (usize, i64, i64, i64);

#[derive(Clone, Debug)]
struct Truth {
    clips: Vec<Loud>,
    placed: Vec<Placed>,
    looping: Option<(i64, i64)>,
    /// What was launched, and on which beat.
    switches: Vec<(i64, Turn)>,
}

#[derive(Clone, Copy, Debug)]
enum Turn {
    Launch(usize),
    Stop,
    Back,
}

impl Truth {
    fn song(&self) -> Song {
        let clip = |loud: &Loud| {
            let clip = Clip::new(q(loud.length), vec![]).expect("a valid clip");
            let cut = |piece: &Piece| Cut {
                sound: piece.sound,
                from: piece.from,
                window: None,
                follow: None,
                crossfade: None,
                at: q(piece.at),
                length: piece.length.map(q),
                offset: q(piece.offset),
            };
            let cuts = loud.cuts.iter().map(cut).collect();
            clip.with_cuts(cuts).expect("valid cuts")
        };
        let placed = |&(clip, from, to, offset): &Placed| Placement {
            rolls: timing::Rolls::default(),
            clip: ClipId::new(u32::try_from(clip).expect("few clips")),
            at: q(from),
            length: q(to - from),
            offset: q(offset),
        };
        let clips = self.clips.iter().map(clip).collect();
        let lane = self.placed.iter().map(placed).collect();
        Song::new(tempo(), clips, vec![lane]).expect("a valid song")
    }

    /// Which pass a beat is in: where that begins, if it isn't the first, and how much
    /// has been repeated by then.
    fn pass(&self, is_over: impl Fn(i64) -> bool) -> (Option<i64>, i64, i64) {
        let Some((from, to)) = self.looping else {
            return (None, 0, i64::MAX);
        };
        let (mut since, mut later) = (None, 0);
        while is_over(to + later) {
            since = Some(to + later);
            later += to - from;
        }
        (since, later, to + later)
    }

    /// The frame on which something began on the beat `base`, for whoever hears it from the
    /// beat `from` on. If the song came back in between, it is as far along as if that
    /// part of the song had been played to there.
    fn began(&self, base: i64, from: i64) -> i64 {
        let (since, later, _) = self.pass(|end| end <= from);
        match since {
            Some(since) if base < since => {
                frame(since) - (frame(since - later) - frame(base - later))
            }
            _ => frame(base),
        }
    }

    /// What is heard of a clip that repeats from the beat `origin` on, and is only played
    /// from the beat `from` on.
    fn heard(&self, clip: usize, origin: i64, from: i64, now: i64) -> Heard {
        let Loud { length, cuts } = &self.clips[clip];
        let has_come = |beat: i64| beat <= from || frame(beat) <= now;
        let start = (0..).map(|repeat| origin + repeat * length);
        let start = start.take_while(|&start| has_come(start)).last()?;
        let begun = cuts.iter().filter(|cut| has_come(start + cut.at));
        let cut = begun.max_by_key(|cut| cut.at)?;
        let ends = cut.length.map(|length| start + cut.at + length);
        if ends.is_some_and(has_come) {
            return None;
        }
        let first = self.began(start + cut.at - cut.offset, from);
        Some((cut.sound, cut.from + now - first))
    }

    fn on(&self, now: i64) -> Heard {
        let turned = self.switches.iter().rev().find(|(at, _)| frame(*at) <= now);
        match turned {
            Some(&(at, Turn::Launch(clip))) => self.heard(clip, at, at, now),
            Some((_, Turn::Stop)) => None,
            Some((_, Turn::Back)) | None => self.arranged(now),
        }
    }

    fn arranged(&self, now: i64) -> Heard {
        let (since, later, until) = self.pass(|end| frame(end) <= now);
        let since = since.unwrap_or(i64::MIN);
        let here = self.placed.iter().find_map(|&(clip, from, to, offset)| {
            let origin = from + later - offset;
            let (from, to) = ((from + later).max(since), (to + later).min(until));
            let is_here = from < to && frame(from) <= now && now < frame(to);
            is_here.then_some((clip, origin, from))
        });
        let (clip, origin, from) = here?;
        self.heard(clip, origin, from, now)
    }
}

/// Follows what a track is told, and says where that leaves the sound on each frame.
#[derive(Default)]
struct Ear {
    now: Heard,
    heard: Vec<Heard>,
}

impl Ear {
    /// Listen up to `end`. Nobody is told anything that they know.
    fn listen(&mut self, played: &Played, end: i64) {
        let mut cues = played.sounds.iter().peekable();
        while let Some(frame) = i64::try_from(self.heard.len())
            .ok()
            .filter(|&now| now < end)
        {
            while let Some((_, cue)) = cues.next_if(|(on, _)| on.get() == frame) {
                let next = match *cue {
                    Cue::Silence => None,
                    Cue::Sound { sound, at, .. } => Some((sound, at)),
                    Cue::Window { .. }
                    | Cue::Crossfade { .. }
                    | Cue::Continue { .. }
                    | Cue::Motion { .. } => {
                        unreachable!("these clips have no edited intervals")
                    }
                };
                assert_ne!(next, self.now, "nothing new on frame {frame}");
                self.now = next;
            }
            self.heard.push(self.now);
            self.now = self.now.map(|(sound, at)| (sound, at + 1));
        }
        assert!(cues.next().is_none(), "on a frame that was never asked for");
    }
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: i64) -> i64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        i64::try_from(self.0 % sides.unsigned_abs()).expect("less than an i64")
    }

    fn index(&mut self, sides: usize) -> usize {
        let sides = i64::try_from(sides).expect("few sides");
        usize::try_from(self.below(sides)).expect("less than that")
    }

    fn clips(&mut self) -> Vec<Loud> {
        let clip = |_| {
            let length = 1 + self.below(70);
            let mut at = 0;
            let mut cuts = vec![];
            for _ in 0..self.below(4) {
                at += self.below(2) * self.below(40);
                cuts.push(Piece {
                    sound: self.below(2).unsigned_abs(),
                    from: self.below(3) * 40,
                    at,
                    length: (self.below(3) == 0).then(|| 1 + self.below(50)),
                    offset: self.below(2) * self.below(90),
                });
                // The last of two in one place is the one that is heard, and `max_by_key`
                // and a sort that keeps their order agree on that.
            }
            Loud { length, cuts }
        };
        (0..4).map(clip).collect()
    }

    fn placed(&mut self, clips: &[Loud]) -> Vec<Placed> {
        let (mut beat, mut placed) = (0, vec![]);
        for _ in 0..self.below(9) {
            beat += self.below(2) * self.below(40);
            let clip = self.index(clips.len());
            let to = beat + 1 + self.below(100);
            let offset = self.below(2) * self.below(clips[clip].length);
            placed.push((clip, beat, to, offset));
            beat = to;
        }
        placed
    }
}

/// Whatever is placed, looped, launched and edited, every frame has the part of the sound
/// that it is meant to have, however the time is cut up.
#[test]
fn every_frame_has_its_part_of_the_sound() {
    let (mut heard, mut whole) = (0, 0);
    for seed in 1..=600 {
        let mut dice = Dice(seed);
        let clips = dice.clips();
        let from = dice.below(100);
        let mut truth = Truth {
            placed: dice.placed(&clips),
            looping: (dice.below(2) == 0).then(|| (from, from + 1 + dice.below(120))),
            clips,
            switches: vec![],
        };
        let mut song = truth.song();
        let mut performance = Performance::new(&song);
        if let Some((from, to)) = truth.looping {
            let looping = Loop::new(q(from), q(to)).unwrap();
            performance = performance.in_loop(looping).unwrap();
        }
        let (mut ear, mut end) = (Ear::default(), 0);
        for _ in 0..14 {
            match dice.below(6) {
                0 => {
                    truth.placed = dice.placed(&truth.clips);
                    let next = truth.song();
                    performance.follow(&song, &next, at(0)).unwrap();
                    song = next;
                }
                1 => {
                    let mut beat = 0;
                    while frame(beat) < end {
                        beat += 1;
                    }
                    beat += dice.below(30);
                    let (turn, action) = match dice.below(4) {
                        0 => (Turn::Stop, Action::Stop),
                        1 => (Turn::Back, Action::BackToArrangement),
                        _ => {
                            let clip = dice.index(truth.clips.len());
                            let id = ClipId::new(u32::try_from(clip).unwrap());
                            (Turn::Launch(clip), Action::Launch(id))
                        }
                    };
                    truth.switches.retain(|&(at, _)| at < beat);
                    truth.switches.push((beat, turn));
                    let scene = Scene(vec![action]);
                    performance.commit(&song, &scene, q(beat)).unwrap();
                }
                _ => {}
            }
            let begin = end;
            end += dice.below(3) * dice.below(400);
            let played = performance.play(&song, 0, at(end)).unwrap();
            for &(_, cue) in &played.sounds {
                if let Cue::Sound { at, begins, .. } = cue {
                    let mut cuts = truth.clips.iter().flat_map(|clip| &clip.cuts);
                    let known = cuts.any(|cut| cut.from == at);
                    assert!(known || !begins, "seed {seed}: {cue:?}");
                    whole += i64::from(begins);
                }
            }
            ear.listen(&played, end);
            for now in begin..end {
                let on = usize::try_from(now).unwrap();
                assert_eq!(ear.heard[on], truth.on(now), "seed {seed}, frame {now}");
                heard += i64::from(truth.on(now).is_some());
            }
        }
    }
    assert!(heard > 500_000 && whole > 1_000, "{heard} and {whole}");
}

fn one(placed: Vec<Placed>, looping: Option<(i64, i64)>) -> Truth {
    let clip = |cuts| Loud { length: 64, cuts };
    Truth {
        clips: vec![clip(vec![Piece::whole(7, 100)]), clip(vec![])],
        placed,
        looping,
        switches: vec![],
    }
}

fn cues(truth: &Truth, end: i64) -> Vec<(i64, Cue)> {
    let song = truth.song();
    let mut performance = Performance::new(&song);
    if let Some((from, to)) = truth.looping {
        let looping = Loop::new(q(from), q(to)).expect("a real loop");
        performance = performance.in_loop(looping).expect("it fits");
    }
    let played = performance.play(&song, 0, at(end));
    let played = played.expect("it fits").sounds;
    played
        .into_iter()
        .map(|(on, cue)| (on.get(), cue))
        .collect()
}

const fn cue(at: i64, begins: bool) -> Cue {
    let sound = 7;
    Cue::Sound { sound, at, begins }
}

#[test]
fn a_sound_begins_with_its_clip_and_each_repeat_and_ends_with_it() {
    let truth = one(vec![(0, 16, 160, 0)], None);
    let expected = [
        (frame(16), cue(100, true)),
        (frame(80), cue(100, true)),
        (frame(144), cue(100, true)),
        (frame(160), Cue::Silence),
    ];
    assert_eq!(cues(&truth, 10_000), expected);
}

/// Splitting a clip is heard by nobody, not even where the song comes back to it.
#[test]
fn a_clip_that_is_cut_in_two_plays_across_the_cut() {
    for looping in [None, Some((23, 61)), Some((5, 90))] {
        let whole = one(vec![(0, 3, 67, 0)], looping);
        for cut in 4..67 {
            let two = one(vec![(0, 3, cut, 0), (0, cut, 67, cut - 3)], looping);
            assert_eq!(
                cues(&two, 6_000),
                cues(&whole, 6_000),
                "{looping:?} at {cut}"
            );
        }
    }
}

#[test]
fn a_clip_that_begins_part_way_in_is_as_far_into_its_sound() {
    let truth = one(vec![(0, 32, 64, 40)], None);
    let into = 100 + frame(32) - frame(-8);
    let expected = [(frame(32), cue(into, false)), (frame(56), cue(100, true))];
    assert_eq!(cues(&truth, frame(60)), expected);
    // Also at the very start of the song, where there is nothing before.
    let truth = one(vec![(0, 0, 64, 40)], None);
    assert_eq!(cues(&truth, 10), [(0, cue(100 - frame(-40), false))]);
}

/// Whoever joins part way is told where the sound is by then.
#[test]
fn whoever_joins_comes_in_on_the_same_part() {
    let truth = one(vec![(0, 3, 67, 0), (1, 67, 90, 0)], Some((23, 80)));
    let song = truth.song();
    let looping = Loop::new(q(23), q(80)).unwrap();
    let mut all = Performance::new(&song).in_loop(looping).unwrap();
    let mut ear = Ear::default();
    for from in (0..6_000).step_by(89) {
        ear.listen(&all.play(&song, 0, at(from)).unwrap(), from);
        let mut joins = all.picked_up(&[at(from)], &[]);
        let told = joins.play(&song, 0, at(from + 1)).unwrap().sounds;
        let now = truth.on(from);
        let expected = now.map(|(sound, at)| Cue::Sound {
            sound,
            at,
            begins: at == 100,
        });
        let told: Vec<_> = told.into_iter().collect();
        let expected: Vec<_> = expected.map(|cue| (at(from), cue)).into_iter().collect();
        assert_eq!(told, expected, "from {from}");
    }
}

/// A sound runs at its own speed. Another tempo only moves where the next one begins.
#[test]
fn a_sound_goes_on_when_the_tempo_changes() {
    let truth = one(vec![(0, 0, 640, 0)], None);
    let song = truth.song();
    let mut performance = Performance::new(&song);
    performance.play(&song, 0, at(500)).unwrap();
    let later = q(32);
    assert!(frame(32) > 500);
    let points = [hold(q(0), 130), hold(later, 200)];
    let faster = TempoMap::new(700, points.to_vec()).unwrap();
    let song = song.at_pulse((&faster).into());
    performance.change_tempo(at(500), &faster).unwrap();
    // Two beats at 130 and two at 200, which are 42,000 frames ÷ 130 and ÷ 200 each.
    let next = at(1_067);
    let told = performance.play(&song, 0, at(next.get() + 1)).unwrap();
    assert_eq!(told.sounds, [(next, cue(100, true))]);
}

/// In a clip that begins part way in, the beats before it last as long as they do in the
/// song, whatever the tempo does there.
#[test]
fn a_ramp_is_counted_where_it_is() {
    let climbs = TempoPoint {
        curve: Curve::Ramp,
        ..hold(q(0), 60)
    };
    let points = [climbs, hold(q(256), 240)];
    let ramp = TempoMap::new(700, points.to_vec()).unwrap();
    let truth = one(vec![(0, 100, 130, 30)], None);
    let song = truth.song().at_pulse((&ramp).into());
    let mut performance = Performance::new(&song);
    let told = performance.play(&song, 0, at(20_000)).unwrap();
    let from = ramp.frame_at(q(100)).unwrap().get();
    let into = from - ramp.frame_at(q(70)).unwrap().get();
    assert_eq!(told.sounds[0], (at(from), cue(100 + into, false)));
}

/// A clip can have both.
#[test]
fn notes_and_a_sound_begin_together() {
    let note = Note {
        at: q(0),
        length: q(4),
        key: 40,
        ..Note::default()
    };
    let cut = Cut {
        sound: 7,
        ..Cut::default()
    };
    let clip = Clip::new(q(16), vec![note]).unwrap();
    let clip = clip.with_cuts(vec![cut.clone()]).unwrap();
    assert_eq!(clip.cuts(), [cut]);
    let placed = Placement {
        rolls: timing::Rolls::default(),
        clip: ClipId::new(0),
        at: q(16),
        length: q(16),
        offset: q(0),
    };
    let song = Song::new(tempo(), vec![clip], vec![vec![placed]]).unwrap();
    let heard = Performance::new(&song).play(&song, 0, at(400)).unwrap();
    assert_eq!(heard.notes[0].0, at(frame(16)));
    assert_eq!(heard.sounds, [(at(frame(16)), cue(0, true))]);
}

#[test]
fn a_piece_of_a_sound_has_to_be_there() {
    let clip = || Clip::new(q(16), vec![]).unwrap();
    let good = Cut::default;
    clip().with_cuts(vec![good()]).unwrap();
    // One that is past the end is not heard, but a longer clip has it again.
    clip()
        .with_cuts(vec![Cut {
            at: q(20),
            ..good()
        }])
        .unwrap();
    let bad = [
        Cut { from: -1, ..good() },
        Cut {
            at: q(-1),
            ..good()
        },
        Cut {
            offset: q(-1),
            ..good()
        },
        Cut {
            length: Some(q(0)),
            ..good()
        },
    ];
    for cut in bad {
        clip().with_cuts(vec![good(), cut]).unwrap_err();
    }
}

/// Whoever plays along on a track doesn't lose what was on it, wherever that repeats,
/// ends or gives way to something else.
#[test]
fn a_take_sounds_like_what_was_heard() {
    let (mut heard, mut merged) = (0, 0);
    for seed in 1..=150 {
        let mut dice = Dice(seed);
        let clips = dice.clips();
        let mut truth = Truth {
            placed: dice.placed(&clips),
            looping: None,
            clips,
            switches: vec![],
        };
        let song = truth.song();
        let mut performance = Performance::new(&song);
        let mut ear = Ear::default();
        for part in 1..=8 {
            let (from, end) = ((part - 1) * 500, part * 500);
            let mut beat = 0;
            while frame(beat) < from {
                beat += 1;
            }
            beat += dice.below(20);
            if dice.below(3) == 0 {
                let clip = dice.index(truth.clips.len());
                truth.switches.retain(|&(at, _)| at < beat);
                truth.switches.push((beat, Turn::Launch(clip)));
                let clip = ClipId::new(u32::try_from(clip).unwrap());
                let scene = Scene(vec![Action::Launch(clip)]);
                performance.commit(&song, &scene, q(beat)).unwrap();
            }
            if dice.below(2) == 0 {
                let on = at(from + dice.below(200));
                let off = at(on.get() + 1 + dice.below(250));
                performance.press(0, on, Latency::ZERO, NoteEvent::on(60));
                performance.press(0, off, Latency::ZERO, NoteEvent::off(60));
            }
            ear.listen(&performance.play(&song, 0, at(end)).unwrap(), end);
        }
        let take = performance.capture(&song, q(190)).unwrap();
        merged += take.clips()[song.clips().len()..]
            .iter()
            .filter(|clip| clip.cuts().len() > 1)
            .count();
        let mut again = Ear::default();
        let end = frame(190);
        again.listen(
            &Performance::new(&take).play(&take, 0, at(end)).unwrap(),
            end,
        );
        for now in 0..end {
            let on = usize::try_from(now).unwrap();
            assert_eq!(again.heard[on], ear.heard[on], "seed {seed}, frame {now}");
            heard += i64::from(ear.heard[on].is_some());
        }
    }
    assert!(heard > 100_000 && merged > 50, "{heard} and {merged}");
}

fn repeated_cuts(
    count: u32,
    turns: u32,
    offset: Quarters,
    all: bool,
) -> (Performance, Song, Quarters) {
    let one = Quarters::whole(1);
    let map = TempoMap::steady(Tempo::new(48_000, 120, 1).expect("120 BPM")).expect("in range");
    let cuts = (0..count).map(|index| Cut {
        sound: 7,
        at: Quarters::new(i64::from(index), count).expect("within the clip"),
        offset: if all || index + 1 == count {
            offset
        } else {
            Quarters::ZERO
        },
        ..Cut::default()
    });
    let clip = Clip::new(one, vec![])
        .expect("a clip")
        .with_cuts(cuts.collect())
        .expect("ordered cuts");
    let length = Quarters::whole(turns);
    let placed = Placement {
        rolls: timing::Rolls::default(),
        clip: ClipId::new(0),
        at: Quarters::ZERO,
        length,
        offset: Quarters::ZERO,
    };
    let song = Song::new(map, vec![clip], vec![vec![placed]]).expect("one track");
    let region = Loop::new(Quarters::ZERO, length).expect("a long loop");
    let performance = Performance::new(&song).in_loop(region).expect("two passes");
    (performance, song, Quarters::whole(2 * turns))
}

#[test]
fn a_slip_inside_a_turn_never_needs_a_scan_of_all_its_repeats() {
    // The second cut at 1/2 starts 1/4 into the file. It only looks
    // back as far as the first quarter of its own turn.
    let (live, original, end) = repeated_cuts(2, 65_537, q(4), false);
    let song = live.capture(&original, end).unwrap();
    assert_eq!(song.clips().len(), 1);
    assert_eq!(song.track(0).len(), 2);
    assert_eq!(song.track(0)[1].at, Quarters::whole(65_537));
    assert_eq!(song.clips()[0].cuts()[1].offset, q(4));
}

#[test]
fn one_long_slip_does_not_require_the_other_cuts_on_every_turn() {
    let (live, original, end) = repeated_cuts(256, 1_024, Quarters::whole(2_048), false);
    let song = live.capture(&original, end).unwrap();
    assert_eq!(song.clips().len(), 1);
    assert_eq!(song.track(0).len(), 2);
    assert_eq!(song.clips()[0].cuts()[255].offset, Quarters::whole(2_048));
}

#[test]
fn checking_slipped_cuts_is_bounded_even_when_none_needs_a_copy() {
    // All 256 cuts reach far behind the loop return. Both clocks
    // march together, so all the work goes into checking the starts.
    let (live, original, end) = repeated_cuts(256, 1_024, Quarters::whole(2_048), true);
    let result = live.capture(&original, end);
    assert!(matches!(result, Err(model::SongError::OutOfRange)));
}
