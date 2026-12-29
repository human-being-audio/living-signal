//! Sounds in clips, through the devices and the engines that play them.

use headless::{
    Frame, Player, Quantize, Rig, Session, SessionError, Setup, Stage, Which, build_for,
};
use model::{Cue, Performance};
use project::{
    Chain, Clip, Cut, Device, Edit, Exact, Id, Note, Placement, Project, Reading, Row, Settings,
    Slot, Track,
};
use sound::Sound;
use timing::{Loop, NodeId, Occurrence, Quarters};

const RATE: u32 = 48_000;

/// At 120 beats in a minute.
const BEAT: usize = 24_000;

/// How long it takes a sound to come in part way, and to stop.
const FADE: usize = 64;

#[path = "sounds/ages.rs"]
mod ages;
#[path = "sounds/anchors.rs"]
mod anchors;
#[path = "sounds/slicing.rs"]
mod slicing;

#[path = "sounds/held.rs"]
mod held;

#[path = "sounds/windows.rs"]
mod windows;

#[path = "sounds/indexed.rs"]
mod indexed;

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        u32::try_from(self.0 % u64::from(sides)).expect("less than a u32")
    }

    /// Something like noise, which no two places in it have in common. It has as many
    /// digits as there can be, so that nothing can be done to it without a trace.
    fn noise(&mut self, frames: usize) -> Sound {
        let mut side = || {
            let steps = f64::from(self.below(1 << 30)) / f64::from(1 << 30);
            #[expect(clippy::cast_possible_truncation, reason = "to as many as fit")]
            let side = (steps - 0.5) as f32;
            side
        };
        Sound::new(RATE, (0..frames).map(|_| [side(), side()]).collect())
    }
}

/// Some sounds, and a song that plays them.
struct Band {
    project: Project,
    sounds: Vec<(Id, Sound)>,
}

impl Band {
    /// One track with nothing on it, for each of these.
    fn new(tracks: usize, sounds: Vec<Sound>) -> Self {
        let sounds: Vec<_> = sounds.into_iter().map(|one| (Id::new(), one)).collect();
        let described = |(id, one): &(Id, Sound)| project::Sound {
            id: *id,
            rate: RATE,
            frames: one.length() as u64,
            channels: 2,
            ..project::Sound::default()
        };
        let tracks = (0..tracks).map(|_| Track {
            id: Id::new(),
            ..Track::default()
        });
        let project = Project {
            sounds: sounds.iter().map(described).collect(),
            tracks: tracks.collect(),
            ..Project::default()
        };
        Self { project, sounds }
    }

    /// A clip of so many beats that has a sound from its first beat on.
    fn clip(&mut self, sound: usize, beats: i64) -> u32 {
        let cut = Cut {
            reading: Reading::new(self.sounds[sound].0, 0),
            ..Cut::default()
        };
        let clip = Clip {
            id: Id::new(),
            length: q(beats, 1),
            sounds: vec![cut],
            ..Clip::default()
        };
        self.project.clips.push(clip.numbered());
        u32::try_from(self.project.clips.len() - 1).expect("few clips")
    }

    fn place(&mut self, track: usize, clip: u32, at: Quarters, length: Quarters) {
        self.project.tracks[track].placements.push(Placement {
            rolls: None,
            id: Id::new(),
            clip,
            at,
            length,
            offset: Quarters::ZERO,
            continues: false,
        });
    }

    fn rig(&self) -> Rig {
        let find = |id: u64| {
            let known = self.sounds.iter().find(|(known, _)| known.get() == id);
            known.map(|(_, sound)| sound.clone())
        };
        let built = build_for(&self.project, RATE, None, (&|_, _| None, &find));
        built.expect("it plays").rig
    }

    /// What is heard from the first frame of the song on, in blocks of any length.
    fn heard(&self, engine: Which, looping: Option<Loop>, frames: usize) -> Vec<Frame> {
        let song = self.project.song(RATE).expect("it plays");
        let setup = Setup {
            engine,
            looping,
            ..Setup::default()
        };
        let mut session = Session::new(song, self.rig(), setup).expect("it fits");
        let wait = session.wait().get() as usize;
        let (mut dice, mut left) = (Dice(7), frames + wait);
        while left > 0 {
            let block = (dice.below(1_000) + 1).min(u32::try_from(left).unwrap_or(u32::MAX));
            session.render(block).expect("nothing goes wrong");
            left -= block as usize;
        }
        session.heard()[wait..wait + frames].to_vec()
    }
}

/// As long as so many frames of the rate that is played.
fn lasts(frames: u32) -> Exact {
    Exact::new(frames.into(), RATE.into()).expect("part of a second")
}

/// From one frame of a file to just before another.
fn between(sound: Id, from: u32, to: u32) -> Reading {
    Reading {
        to: Some(Exact::whole(to.into())),
        ..Reading::new(sound, from.into())
    }
}

fn bits(frames: &[Frame]) -> Vec<[u32; 2]> {
    frames.iter().map(|frame| frame.map(f32::to_bits)).collect()
}

#[track_caller]
fn assert_same(heard: &[Frame], expected: &[Frame]) {
    let differs = bits(heard)
        .iter()
        .zip(bits(expected))
        .position(|(heard, expected)| *heard != expected);
    let shown = differs.map(|at| (at, heard[at], expected[at]));
    assert_eq!(shown, None, "the first that differs, and what it should be");
    assert_eq!(heard.len(), expected.len());
}

#[test]
fn a_missing_reel_node_is_refused_before_playback() {
    let mut band = Band::new(1, vec![Dice(3).noise(128)]);
    let clip = band.clip(0, 1);
    band.place(0, clip, Quarters::ZERO, q(1, 1));
    for engine in [Which::Live, Which::Reference] {
        let song = band.project.song(RATE).expect("a valid song");
        let mut rig = band.rig();
        rig.reels[0].node = NodeId::new(u32::MAX);
        let setup = Setup {
            engine,
            ..Setup::default()
        };
        let session = Session::new(song, rig, setup);
        assert_eq!(session.err(), Some(SessionError::WrongTracks), "{engine:?}");
    }
}

#[test]
fn a_sound_comes_out_as_it_is_in_its_file() {
    let mut band = Band::new(1, vec![Dice(3).noise(50_000)]);
    let clip = band.clip(0, 4);
    // Longer than the sound, so that there is silence after it, and then once more.
    band.place(0, clip, q(1, 1), q(8, 1));
    let frames = band.sounds[0].1.whole().expect("it is in memory").to_vec();
    let mut expected = vec![[0.0; 2]; 9 * BEAT];
    for begins in [BEAT, 5 * BEAT] {
        expected[begins..begins + frames.len()].copy_from_slice(&frames);
    }
    for engine in [Which::Live, Which::Reference] {
        assert_same(&band.heard(engine, None, 9 * BEAT), &expected);
    }
}

/// A sound that is cut off ends without a click, and right after its last whole frame.
/// Whoever duplicates everything in a clip hears the same as before, sounds and all, until
/// something is changed.
#[test]
fn a_clip_that_is_duplicated_sounds_as_it_did() {
    let mut band = Band::new(1, vec![Dice(5).noise(3 * BEAT)]);
    let clip = band.clip(0, 2);
    let note = |at, key| Note {
        at: q(at, 4),
        length: q(1, 4),
        key,
        ..Note::default()
    };
    let notes = [note(0, 36), note(3, 36), note(6, 36)];
    band.project.tracks[0].devices = vec![Device::new("kick", Settings::new())];
    let on = &mut band.project.clips[clip as usize];
    on.notes = notes.to_vec();
    // It is cut off by the end of the clip, and comes in late.
    on.sounds[0].at = q(1, 2);
    band.place(0, clip, q(0, 1), q(7, 1));
    let before = band.heard(Which::Live, None, 9 * BEAT);
    let again = band.project.again(clip as usize, &notes, q(1, 4));
    band.project.apply(&again.expect("there are some"));
    assert_eq!(band.project.clips[clip as usize].length, q(4, 1));
    assert_same(&band.heard(Which::Live, None, 9 * BEAT), &before);
    assert!(before.iter().any(|frame| frame[0].abs() > 0.1));
}

#[test]
fn a_sound_that_is_cut_off_fades() {
    let mut band = Band::new(1, vec![Dice(3).noise(50_000)]);
    let clip = band.clip(0, 4);
    band.place(0, clip, q(0, 1), q(1, 1));
    let heard = band.heard(Which::Live, None, 2 * BEAT);
    let frames = band.sounds[0].1.whole().expect("it is in memory");
    assert_same(&heard[..BEAT], &frames[..BEAT]);
    for past in 0..FADE {
        #[expect(clippy::cast_precision_loss, reason = "it is less than 64")]
        let level = (FADE - 1 - past) as f32 / 64.0;
        // It is added to silence, so there is no less than nothing.
        let expected = frames[BEAT + past].map(|side| side * level + 0.0);
        assert_same(&[heard[BEAT + past]], &[expected]);
    }
    assert_same(&heard[BEAT + FADE..], &vec![[0.0; 2]; BEAT - FADE]);
}

/// A sound is in time with everything else, whatever that has to wait for, and a nudged
/// track is as far off as it is meant to be.
#[test]
fn a_sound_waits_for_what_takes_longer() {
    let noise = Dice(3).noise(1_000);
    let mut band = Band::new(2, vec![noise.clone()]);
    let clip = band.clip(0, 4);
    band.place(0, clip, q(1, 1), q(4, 1));
    band.place(1, clip, q(2, 1), q(4, 1));
    let slow = |frames: u32| {
        let mut settings = Settings::new();
        settings.insert("frames".into(), frames.into());
        Device::new("lookahead", settings)
    };
    band.project.tracks[1].devices = vec![slow(777), slow(100)];
    for (micros, frames) in [(0, 0_isize), (1_000, 48), (-10_000, -480)] {
        band.project.tracks[0].nudge_microseconds = micros;
        let mut expected = vec![[0.0; 2]; 4 * BEAT];
        let nudged = BEAT.checked_add_signed(frames).unwrap();
        for begins in [nudged, 2 * BEAT] {
            expected[begins..begins + 1_000]
                .copy_from_slice(noise.whole().expect("it is in memory"));
        }
        for engine in [Which::Live, Which::Reference] {
            assert_same(&band.heard(engine, None, 4 * BEAT), &expected);
        }
    }
}

fn number(frames: i64) -> f64 {
    f64::from(i32::try_from(frames).expect("a short time"))
}

fn index(frame: i64) -> usize {
    usize::try_from(frame).expect("not before the song")
}

/// What a track sounds like that is told this, frame by frame. The song says what is
/// heard when, which `model` tests, and this is how it is heard.
fn told(cues: &[(Occurrence, Cue)], sounds: &[(Id, Sound)], frames: usize) -> Vec<Frame> {
    let mut out = vec![[0.0_f64; 2]; frames];
    let ends = cues.iter().skip(1).map(|&(on, _)| on.get());
    let ends = ends.chain([i64::MAX]);
    for (&(on, cue), end) in cues.iter().zip(ends) {
        let Cue::Sound { sound, at, begins } = cue else {
            continue;
        };
        let known = sounds.iter().find(|(id, _)| id.get() == sound);
        let (_, sound) = known.expect("it is there");
        let first = index(on.get());
        for (now, out) in (on.get()..).zip(out[first..].iter_mut()) {
            // Of 64 steps, one is taken on every frame.
            let up = if begins {
                64.0
            } else {
                number(now - on.get() + 1).min(64.0)
            };
            let level = if now < end {
                up
            } else {
                let most = if begins {
                    64.0
                } else {
                    number((end - on.get()).min(64))
                };
                most - number(now - end + 1)
            };
            if level <= 0.0 {
                break;
            }
            let place = index(at + now - on.get());
            let Some(frame) = sound.whole().expect("it is in memory").get(place) else {
                break;
            };
            for (out, side) in out.iter_mut().zip(frame) {
                *out += f64::from(*side) * (level / 64.0);
            }
        }
    }
    #[expect(clippy::cast_possible_truncation, reason = "that is what is compared")]
    let narrow = |frame: [f64; 2]| frame.map(|side| side as f32);
    out.into_iter().map(narrow).collect()
}

#[track_caller]
fn assert_close(heard: &[Frame], expected: &[Frame]) {
    for (at, (heard, expected)) in heard.iter().zip(expected).enumerate() {
        for (heard, expected) in heard.iter().zip(expected) {
            let off = (heard - expected).abs();
            assert!(off < 1e-6, "frame {at}: {heard} and not {expected}");
        }
    }
}

/// Both engines play what the song says, whatever is placed and wherever it comes back to.
#[test]
fn both_engines_play_what_the_song_says() {
    let mut faded = 0;
    for seed in 1..=12 {
        let mut dice = Dice(seed);
        let mut band = Band::new(1, vec![dice.noise(60_000), dice.noise(9_000)]);
        for _ in 0..3 {
            let (sound, beats) = (dice.below(2) as usize, 1 + i64::from(dice.below(3)));
            let clip = band.clip(sound, beats) as usize;
            band.project.clips[clip].sounds[0].reading.from =
                Exact::whole(dice.below(5_000).into());
        }
        let mut at = q(0, 1);
        for _ in 0..6 {
            let clip = dice.below(3);
            at = at.plus(q(i64::from(dice.below(3)), 4)).unwrap();
            let length = q(1 + i64::from(dice.below(12)), 4);
            band.place(0, clip, at, length);
            let whole = band.project.clips[clip as usize].length;
            let offset = q(i64::from(dice.below(2)), 2);
            if offset < whole {
                let last = band.project.tracks[0].placements.last_mut();
                last.unwrap().offset = offset;
            }
            at = at.plus(length).unwrap();
        }
        let looping = Loop::new(q(i64::from(dice.below(5)), 3), q(5, 1));
        let looping = looping.filter(|_| dice.below(2) == 0);
        let song = band.project.song(RATE).unwrap();
        let mut performance = Performance::new(&song);
        if let Some(looping) = looping {
            performance = performance.in_loop(looping).unwrap();
        }
        let frames = 8 * BEAT;
        let end = Occurrence::new(i64::try_from(frames).unwrap());
        let cues = performance.play(&song, 0, end).unwrap().sounds;
        let part_way = |(_, cue): &&(_, Cue)| matches!(cue, Cue::Sound { begins: false, .. });
        faded += cues.iter().filter(part_way).count();
        let expected = told(&cues, &band.sounds, frames);
        let live = band.heard(Which::Live, looping, frames);
        assert_close(&live, &expected);
        assert_same(&band.heard(Which::Reference, looping, frames), &live);
    }
    assert!(faded > 5, "{faded}");
}

/// The program, with a stage that is played and a player that is asked for things.
struct Stand {
    player: Player,
    stage: Stage,
    heard: Vec<Frame>,
    wait: usize,
}

impl Stand {
    fn new(band: &Band) -> Self {
        let song = band.project.song(RATE).expect("it plays");
        let setup = Setup {
            ahead: RATE / 50,
            warm_up: Some(RATE * 10),
            ..Setup::default()
        };
        let (player, stage) = Player::live(song, band.rig(), setup).expect("it fits");
        let wait = player.wait().get() as usize;
        Self {
            player,
            stage,
            heard: vec![],
            wait,
        }
    }

    fn play(&mut self, blocks: usize) {
        for _ in 0..blocks {
            self.player.keep_up().expect("nothing goes wrong");
            let mut block = [[0.0; 2]; 480];
            self.stage.play(&mut block);
            self.heard.extend(block);
        }
        assert_eq!(self.player.health(), engine::Health::default());
        assert!(self.player.refused().is_none());
    }

    fn change(&mut self, band: &Band) {
        let song = band.project.song(RATE).expect("it plays");
        self.player.edit(song).expect("it can be followed");
        self.player.change(band.rig()).expect("nothing else is");
        let mut blocks = 0;
        while self.player.is_changing() {
            self.play(1);
            blocks += 1;
            assert!(blocks < 3_000, "they never took over");
        }
    }

    fn song(&self) -> &[Frame] {
        &self.heard[self.wait..]
    }
}

/// An edit around it is nothing to a sound that is playing, not even for one frame.
#[test]
fn a_sound_plays_on_while_others_come_and_go() {
    let mut band = Band::new(2, vec![Dice(3).noise(20 * BEAT), Dice(4).noise(5_000)]);
    let long = band.clip(0, 40);
    band.place(0, long, q(1, 2), q(40, 1));
    let expected = band.heard(Which::Live, None, 18 * BEAT);
    let mut stand = Stand::new(&band);
    stand.play(60);
    // A device after it, another track, and one that goes. It stays the same sound.
    let mut edits = vec![Edit::AddTrack, Edit::RemoveTrack(1), Edit::AddTrack];
    for at in [1, 2] {
        let change = Chain::Add {
            at,
            device: Device::new("gate", Settings::new()),
            control: None,
        };
        edits.push(Edit::Chain { track: 1, change });
        let change = Chain::Remove(1);
        edits.push(Edit::Chain { track: 1, change });
    }
    for edit in &edits {
        band.project.apply(edit);
        stand.change(&band);
        stand.play(50);
    }
    let length = stand.song().len().min(expected.len());
    assert!(length > 8 * BEAT, "{length}");
    assert_same(&stand.song()[..length], &expected[..length]);
}

/// Whatever is done to its own clip is heard from then on, as if it had always been so.
#[test]
fn a_sound_that_is_moved_is_heard_where_it_is_then() {
    let mut band = Band::new(1, vec![Dice(3).noise(20 * BEAT), Dice(4).noise(20 * BEAT)]);
    let (one, two) = (band.clip(0, 40), band.clip(1, 40));
    band.place(0, one, q(0, 1), q(40, 1));
    let mut stand = Stand::new(&band);
    let before = band.heard(Which::Live, None, 9 * BEAT);
    stand.play(100);
    // Twice in the same rig, and then with a sound that wasn't there before.
    for (clip, at) in [
        (one, q(1, 4)),
        (one, q(1, 3)),
        (two, q(1, 2)),
        (one, q(0, 1)),
    ] {
        band.project.tracks[0].placements.clear();
        band.place(0, clip, at, q(39, 1));
        let from = stand.song().len();
        stand.change(&band);
        stand.play(60);
        let to = stand.song().len();
        let after = band.heard(Which::Live, None, to);
        let last = (from..to)
            .rev()
            .find(|&at| bits(&stand.song()[at..=at]) != bits(&after[at..=at]));
        let changed = last.map_or(from, |last| last + 1);
        assert!(changed < to - BEAT, "{changed} of {to}");
    }
    assert_same(&stand.song()[..40_000], &before[..40_000]);
}

/// A stopped song is silent, and then nothing is worked out any more.
#[test]
fn a_sound_ends_when_the_song_stops() {
    let mut band = Band::new(1, vec![Dice(3).noise(20 * BEAT)]);
    let long = band.clip(0, 40);
    band.place(0, long, q(0, 1), q(40, 1));
    let mut stand = Stand::new(&band);
    stand.play(100);
    stand.player.stop();
    stand.play(1_100);
    let last = stand
        .heard
        .iter()
        .rposition(|frame| bits(&[*frame]) != [[0; 2]]);
    let last = last.expect("something was heard");
    assert!(last < 100 * 480 + RATE as usize / 10, "{last}");
    assert!(stand.player.is_asleep());
}

/// Launched by hand it begins on the beat, over whatever was playing.
#[test]
fn a_launched_sound_begins_on_its_beat() {
    let mut band = Band::new(1, vec![Dice(3).noise(20 * BEAT), Dice(4).noise(7_000)]);
    let (long, short) = (band.clip(0, 40), band.clip(1, 1));
    band.place(0, long, q(0, 1), q(40, 1));
    let slots = vec![Slot::Clip(short)];
    let row = Row {
        slots,
        ..Row::default()
    };
    band.project.scenes = vec![row].into();
    let mut stand = Stand::new(&band);
    stand.play(100);
    let scene = band.project.scene(0).unwrap();
    stand.player.launch(&scene, Quantize::Beats(1)).unwrap();
    stand.play(200);
    let frames = band.sounds[1].1.whole().expect("it is in memory");
    let begins = |beat: usize| {
        let from = beat * BEAT + FADE;
        bits(&stand.song()[from..from + 6_000]) == bits(&frames[FADE..FADE + 6_000])
    };
    let first = (0..6).find(|&beat| begins(beat)).expect("it was launched");
    assert!(first >= 2 && begins(first + 1), "{first}");
    let before = &stand.song()[..first * BEAT];
    assert_same(
        before,
        &band.sounds[0].1.whole().expect("it is in memory")[..first * BEAT],
    );
}

/// One that isn't there is silent, and everything else goes on.
#[test]
fn a_sound_that_is_missing_is_silent() {
    let mut band = Band::new(1, vec![Dice(3).noise(1_000), Dice(4).noise(1_000)]);
    let (one, two) = (band.clip(0, 1), band.clip(1, 1));
    band.place(0, one, q(0, 1), q(1, 1));
    band.place(0, two, q(1, 1), q(1, 1));
    let there = band.sounds.remove(0).1;
    let heard = band.heard(Which::Live, None, 2 * BEAT);
    assert_same(&heard[..BEAT], &vec![[0.0; 2]; BEAT]);
    assert_same(
        &heard[BEAT..BEAT + 1_000],
        band.sounds[0].1.whole().expect("it is in memory"),
    );
    drop(there);
}

#[path = "sounds/edits.rs"]
mod edits;

#[path = "sounds/long.rs"]
mod long;

#[path = "sounds/starts.rs"]
mod starts;

#[path = "sounds/launched.rs"]
mod launched;

#[path = "sounds/crossfades.rs"]
mod crossfades;

#[path = "sounds/speed.rs"]
mod speed;

#[path = "sounds/gain.rs"]
mod gain;
