//! What is heard while the song is stopped, with nobody listening.

mod common;

use std::{cell::RefCell, rc::Rc};

use common::{jam, q};
use headless::{Frame, Session, Setup, Which, build};
use project::{Chain, Does, Edit, Project, What};
use studio::{Command, Gesture, Midi, Rehearsal, Show, Sounds, Studio, Venue};
use timing::Quarters;

const RATE: u32 = Rehearsal::SAMPLE_RATE;

/// The jam's latency: the bass and its drive.
const LATENCY: usize = 6_144 + 32;

/// Frames over which something that still sounds gives way to a new start.
const GIVES_WAY: usize = 256;

fn studio_with(project: Project) -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    (Studio::new(project, Box::new(room.clone())), room)
}

/// One that has been open for a moment.
fn studio() -> (Studio, Rehearsal) {
    let (mut studio, room) = studio_with(jam());
    wait(&mut studio, &room, 4_800);
    drop(room.heard());
    (studio, room)
}

/// Let time pass, and see what became of it on the way.
fn wait(studio: &mut Studio, room: &Rehearsal, frames: usize) {
    studio.look();
    for _ in 0..frames / 480 {
        room.wait(480);
        studio.look();
    }
}

/// The same, and what was heard meanwhile.
fn hear(studio: &mut Studio, room: &Rehearsal, frames: usize) -> Vec<Frame> {
    drop(room.heard());
    wait(studio, room, frames);
    room.heard()
}

fn loudest(heard: &[Frame]) -> f32 {
    let sides = heard.iter().flatten();
    sides.fold(0.0, |loudest, side| loudest.max(side.abs()))
}

fn is_silent(heard: &[Frame]) -> bool {
    heard.iter().flatten().all(|&side| side == 0.0)
}

fn on(key: u8) -> Midi {
    Midi::NoteOn {
        channel: 0,
        key,
        velocity: touch::Velocity::from_7_bits(100),
    }
}

fn off(key: u8) -> Midi {
    Midi::NoteOff {
        channel: 0,
        key,
        velocity: touch::Velocity::NONE,
    }
}

/// What a song sounds like from a beat on, worked out by the other engine. It
/// starts with the first frame that is played, which is silent for a while.
fn song_from(project: &Project, from: Quarters, frames: usize) -> Vec<Frame> {
    let setup = Setup {
        engine: Which::Reference,
        from,
        ..Setup::default()
    };
    let rig = build(project, RATE).expect("it can be built").rig;
    let song = project.song(RATE).expect("a valid song");
    let mut session = Session::new(song, rig, setup).expect("it fits");
    for _ in 0..frames.div_ceil(1_000) {
        session.render(1_000).expect("nothing goes wrong");
    }
    session.heard()[..frames].to_vec()
}

#[track_caller]
fn assert_same(heard: &[Frame], expected: &[Frame]) {
    assert_eq!(heard.len(), expected.len());
    assert!(loudest(expected) > 0.1, "there is nothing to compare");
    let bits = |frame: &Frame| frame.map(f32::to_bits);
    let mut pairs = heard.iter().zip(expected);
    let wrong = pairs.position(|(heard, expected)| bits(heard) != bits(expected));
    assert_eq!(wrong, None, "it is something else from that frame on");
}

#[test]
fn a_key_is_heard_while_the_song_is_stopped() {
    let (mut studio, room) = studio();
    let keys = studio.controller();
    assert!(is_silent(&hear(&mut studio, &room, 96_000)), "nobody plays");
    // The bass goes through a gate, which has no beats to open on.
    for (track, key) in [(1, 40), (0, 36)] {
        studio.act(Command::PlayOn(Some(track)));
        room.say(&keys, on(key));
        let heard = hear(&mut studio, &room, 48_000);
        assert!(loudest(&heard) > 0.05, "track {track}");
        let first = heard.iter().position(|frame| frame[0].abs() > 1e-4);
        let due = 480 + 96;
        let first = first.unwrap();
        if track == 1 {
            // The bass has a gradual attack, lookahead and drive.
            assert!(first.abs_diff(due + LATENCY) < 480, "{first} frames");
        } else {
            // The kick starts at full level, one buffer and 2 ms after receipt.
            assert_eq!(first, due);
        }
        keys.say(off(key));
        wait(&mut studio, &room, 960_000);
        assert!(is_silent(&hear(&mut studio, &room, 48_000)));
    }
    assert!(!studio.is_playing());
    assert_eq!(studio.now(), None);
    assert!(!studio.can_capture(), "there was no beat to play it to");
    assert_eq!(studio.problem(), None);
}

/// Whatever was heard before it, and however soon after.
#[test]
fn a_run_is_what_it_would_be_without_anything_before_it() {
    let frames = 96_000;
    let expected = song_from(&jam(), q(0, 1), frames);
    let (mut studio, room) = studio_with(jam());
    studio.act(Command::Play);
    let heard = hear(&mut studio, &room, frames);
    assert_same(&heard, &expected);

    // At once, and then in the middle of its tail.
    for pause in [0, 480, 9_600, 48_000] {
        studio.act(Command::Stop);
        assert!(!studio.is_playing());
        wait(&mut studio, &room, pause);
        studio.act(Command::Play);
        assert!(studio.is_playing());
        let heard = hear(&mut studio, &room, frames);
        let from = GIVES_WAY;
        assert_same(&heard[from..], &expected[..frames - from]);
    }

    // After a rest there is nothing that has to give way.
    studio.act(Command::Stop);
    wait(&mut studio, &room, 480_000);
    studio.act(Command::StartAt(q(8, 1)));
    studio.act(Command::Play);
    let heard = hear(&mut studio, &room, frames);
    assert_same(&heard, &song_from(&jam(), q(8, 1), frames));
}

/// A key that is still down belongs to what was before.
#[test]
fn hands_from_before_a_start_are_no_part_of_the_song() {
    let (mut studio, room) = studio();
    let keys = studio.controller();
    studio.act(Command::PlayOn(Some(1)));
    keys.say(on(41));
    wait(&mut studio, &room, 48_000);
    studio.act(Command::Play);
    let heard = hear(&mut studio, &room, 48_000);
    let expected = song_from(&jam(), q(0, 1), 48_000);
    assert_same(&heard[GIVES_WAY..], &expected[..48_000 - GIVES_WAY]);
    keys.say(off(41));
    wait(&mut studio, &room, 480);
    assert!(!studio.can_capture());
    // One that goes down now is.
    keys.say(on(41));
    wait(&mut studio, &room, 480);
    assert!(studio.can_capture());
    studio.act(Command::Stop);
    // It went up with the song, so nothing is left hanging.
    wait(&mut studio, &room, 480_000);
    assert!(is_silent(&hear(&mut studio, &room, 48_000)));
    keys.say(off(41));
    wait(&mut studio, &room, 480);
    assert!(studio.can_capture());
    assert_eq!(studio.problem(), None);
}

fn echo(beats: &str) -> Command {
    let known = studio::KNOWN.iter().find(|known| known.kind == "echo");
    let mut device = known.expect("there is one").device();
    device.settings.insert("beats".into(), beats.into());
    let change = Chain::Add {
        at: 10,
        device,
        control: None,
    };
    Command::Edit(Edit::Chain { track: 0, change })
}

#[test]
fn tails_ring_out_after_a_stop() {
    let mut drums = jam();
    drums.tracks[1].placements.clear();
    let (mut studio, room) = studio_with(drums);
    studio.act(echo("4"));
    studio.act(Command::Play);
    wait(&mut studio, &room, 4_800);
    studio.act(Command::Stop);
    assert!(room.is_on(), "the sound card stays open");
    // The kick from the first beat comes back every two seconds.
    let heard = hear(&mut studio, &room, 4 * 96_000);
    let steps = heard.windows(2);
    let jump = steps.map(|pair| (pair[1][0] - pair[0][0]).abs());
    // The kick starts at 0.6 at once, and nothing else may.
    let clicks = jump.filter(|jump| *jump > 0.1).count();
    assert!(clicks <= 4, "{clicks}");
    for repeat in 0..3 {
        let at = LATENCY + repeat * 96_000;
        let around = &heard[at.saturating_sub(4_800)..at + 4_800];
        let expected = 0.6 * (0..repeat).fold(1.0, |share, _| share * 0.45);
        assert!(loudest(around) > expected / 2.0, "repeat {repeat}");
    }
    wait(&mut studio, &room, 48_000 * 60);
    assert!(is_silent(&hear(&mut studio, &room, 48_000)));
}

/// Devices, the mix, the tempo and even the tracks.
#[test]
fn what_is_changed_while_stopped_is_heard_on_the_next_key() {
    let (mut studio, room) = studio();
    let keys = studio.controller();
    studio.act(Command::PlayOn(Some(0)));
    let strike = |studio: &mut Studio, frames: usize| {
        keys.say(on(36));
        keys.say(off(36));
        let heard = hear(studio, &room, frames);
        // One strike lasts a second, and an echo of a beat comes after half.
        (loudest(&heard[..24_000]), loudest(&heard[60_000..72_000]))
    };
    let (dry, after) = strike(&mut studio, 96_000);
    assert!(dry > 0.5 && after < 0.001, "{dry} and {after}");
    studio.act(echo("5/2"));
    wait(&mut studio, &room, 96_000);
    let (wet, after) = strike(&mut studio, 96_000);
    assert!((wet - dry).abs() < 0.01 && after > 0.2, "{wet} and {after}");
    studio.act(Command::Undo);
    wait(&mut studio, &room, 480_000);
    assert!(strike(&mut studio, 96_000).1 < 0.001);

    let track = studio.project().tracks[0].id;
    let mute = |on: bool| Command::Edit(Edit::set(track, What::MUTED, on));
    // Which takes 5 ms, as it always does.
    studio.act(mute(true));
    wait(&mut studio, &room, 480);
    assert!(strike(&mut studio, 96_000).0 < 0.001);
    studio.act(mute(false));
    // Neither can change during a run.
    studio.act(Command::Tempo(q(150, 1)));
    studio.act(Command::Edit(Edit::RemoveTrack(1)));
    assert_eq!(studio.problem(), None);
    wait(&mut studio, &room, 9_600);
    let (dry, _) = strike(&mut studio, 96_000);
    assert!(dry > 0.5, "{dry}");
    let mut left = studio.project().clone();
    left.controls.clear();
    studio.act(Command::Play);
    let heard = hear(&mut studio, &room, 48_000);
    let expected = song_from(&left, q(0, 1), 48_000);
    assert_same(&heard[GIVES_WAY..], &expected[..48_000 - GIVES_WAY]);
}

/// New devices come in under it, as they do while the song plays.
#[test]
fn a_key_is_held_while_devices_change() {
    let (mut studio, room) = studio();
    let keys = studio.controller();
    studio.act(Command::PlayOn(Some(1)));
    keys.say(on(40));
    wait(&mut studio, &room, 48_000);
    studio.act(Command::Nudge {
        track: 1,
        microseconds: -5_000,
    });
    for _ in 0..100 {
        let heard = hear(&mut studio, &room, 2_400);
        assert!(loudest(&heard) > 0.05, "it never stops");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    keys.say(off(40));
    wait(&mut studio, &room, 48_000);
    assert!(loudest(&hear(&mut studio, &room, 4_800)) < 1e-3);
    assert_eq!(studio.problem(), None);
}

/// An echo is on its way in when the song stops. It is there for the next key, and
/// the song has nothing more to do with it.
#[test]
fn devices_that_were_on_their_way_come_in_after_the_song_has_stopped() {
    for pause in [0, 480, 4_800] {
        let mut drums = jam();
        drums.tracks[1].placements.clear();
        let (mut studio, room) = studio_with(drums);
        studio.act(Command::Play);
        wait(&mut studio, &room, 48_000);
        studio.act(echo("5/2"));
        wait(&mut studio, &room, pause);
        studio.act(Command::Stop);
        // It repeats 17 times until it is as quiet as −120 dB, 1.25 s apart.
        wait(&mut studio, &room, 1_440_000);
        assert!(!studio.is_sounding());
        studio.act(Command::PlayOn(Some(0)));
        studio.controller().say(on(36));
        let heard = hear(&mut studio, &room, 96_000);
        let after = loudest(&heard[60_000..72_000]);
        assert!(after > 0.2, "{after} after {pause}");
        assert_eq!(studio.problem(), None);
    }
}

/// The show may still be busy with the run before.
#[test]
fn the_place_that_is_shown_is_never_one_of_the_run_before() {
    let (mut studio, room) = studio();
    studio.act(Command::Play);
    wait(&mut studio, &room, 96_000);
    assert!(studio.position() > q(1, 1));
    studio.act(Command::PlayFrom(q(32, 1)));
    studio.look();
    assert!(studio.is_playing());
    assert_eq!((studio.now(), studio.position()), (None, q(32, 1)));
    wait(&mut studio, &room, 48_000);
    assert!(studio.position() > q(33, 1));
}

#[test]
fn a_song_that_could_not_be_played_is_heard_once_it_is_mended() {
    let mut broken = jam();
    let effect = broken.tracks[1].devices[2].clone();
    broken.tracks[0].devices.insert(0, effect);
    broken.controls.clear();
    let (mut studio, room) = studio_with(broken);
    let keys = studio.controller();
    studio.act(Command::PlayOn(Some(0)));
    keys.say(on(36));
    assert!(is_silent(&hear(&mut studio, &room, 48_000)));
    assert_eq!(studio.problem(), None, "nobody has asked it to play");
    let change = Chain::Remove(0);
    studio.act(Command::Edit(Edit::Chain { track: 0, change }));
    keys.say(on(36));
    assert!(loudest(&hear(&mut studio, &room, 48_000)) > 0.5);
}

/// A pad acts on the song as before, and what it can't do by itself wakes the
/// studio.
#[test]
fn a_pad_starts_the_song_from_rest() {
    let (mut studio, room) = studio();
    studio.act(Command::Learn(Some(Does::LaunchScene(0))));
    studio.controller().say(on(50));
    studio.look();
    studio.controller().say(on(50));
    studio.look();
    assert!(studio.is_playing());
    wait(&mut studio, &room, 9_600);
    let bass = studio.now().unwrap().tracks[1];
    assert_eq!((bass.row, bass.since), (Some(0), Some(q(0, 1))));
    studio.act(Command::Stop);
    // Nothing but a launch starts it.
    studio.act(Command::Perform(Gesture::StopAll));
    wait(&mut studio, &room, 480);
    assert!(!studio.is_playing());
}

/// The meters show what is heard, and the window can stop looking after that.
#[test]
fn whoever_draws_knows_whether_anything_sounds() {
    let (mut studio, room) = studio();
    wait(&mut studio, &room, 480_000);
    assert!(!studio.is_sounding());
    drop(studio.take_levels());
    studio.act(Command::PlayOn(Some(0)));
    studio.controller().say(on(36));
    wait(&mut studio, &room, 9_600);
    assert!(studio.is_sounding());
    let levels = studio.take_levels();
    assert!(levels[0][0] > 0.3 && levels[2][0] > 0.3, "{levels:?}");
    assert_eq!(levels[1], [0.0; 2]);
    wait(&mut studio, &room, 480_000);
    assert!(!studio.is_sounding());
    studio.act(Command::Play);
    assert!(studio.is_sounding());
}

/// Sound cards that come and go, and run at other rates.
#[derive(Clone, Default)]
struct Cards(Rc<RefCell<Inside>>);

#[derive(Default)]
struct Inside {
    /// The next one runs at this rate.
    rate: u32,
    on: Vec<(Show, Sounds)>,
    opened: usize,
    /// There is none, for this reason.
    gone: Option<String>,
}

impl Cards {
    fn at(rate: u32) -> Self {
        let cards = Self::default();
        cards.0.borrow_mut().rate = rate;
        cards
    }

    fn opened(&self) -> usize {
        self.0.borrow().opened
    }

    /// Let time pass. Returns what was heard.
    fn play(&self, frames: usize) -> Vec<Frame> {
        let mut inside = self.0.borrow_mut();
        let mut heard = vec![[0.0; 2]; frames];
        for block in heard.chunks_mut(480) {
            inside.on.retain_mut(|(show, sounds)| {
                let goes_on = show.step();
                sounds.fill(block, 0);
                goes_on
            });
        }
        heard
    }

    /// The card that plays is pulled out.
    fn fail(&self, why: &str) {
        for (mut show, _) in self.0.borrow_mut().on.drain(..) {
            show.fail(why.into());
        }
    }
}

impl Venue for Cards {
    fn sample_rate(&self) -> u32 {
        self.0.borrow().rate
    }

    fn begin(&mut self, mut show: Show, sounds: Sounds) {
        let mut inside = self.0.borrow_mut();
        inside.opened += 1;
        match inside.gone.clone() {
            Some(why) => show.fail(why),
            None => inside.on.push((show, sounds)),
        }
    }
}

#[test]
fn a_rejected_capture_leaves_the_stopped_take_for_another_try() {
    let cards = Cards::at(RATE);
    let mut studio = Studio::new(jam(), Box::new(cards.clone()));
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    cards.play(96_000);
    studio.act(Command::Stop);
    cards.play(9_600);
    studio.look();
    assert!(studio.can_capture());
    let before = studio.project().clone();

    cards.0.borrow_mut().rate = 0;
    studio.act(Command::Capture);
    assert!(studio.problem().is_some());
    assert_eq!(studio.project(), &before);
    assert_eq!(studio.undo_name(), None);
    assert!(studio.can_capture());
    studio.act(Command::Open("other.song".into()));
    assert_eq!(studio.problem(), Some("Capture your take first"));
    assert_eq!(studio.problems().len(), 2, "and why it was not captured");
    assert!(studio.can_capture());

    cards.0.borrow_mut().rate = RATE;
    studio.act(Command::Dismiss);
    studio.act(Command::Dismiss);
    studio.act(Command::Capture);
    assert_eq!(studio.problem(), None);
    assert_eq!(studio.undo_name(), Some("Capture"));
    assert_eq!(studio.project().tracks[1].placements[0].clip, 3);
    assert!(!studio.can_capture());
}

#[test]
fn a_key_let_go_before_the_sound_card_returns_does_not_stay_down() {
    let cards = Cards::at(RATE);
    let mut studio = Studio::new(jam(), Box::new(cards.clone()));
    let keys = studio.controller();
    studio.look();
    studio.act(Command::PlayOn(Some(1)));
    cards.play(4_800);
    cards.fail("the sound output is gone");
    studio.look();

    keys.say(on(40));
    keys.say(off(40));
    studio.look();
    assert_eq!(cards.opened(), 2);
    cards.play(960_000);
    assert!(is_silent(&cards.play(48_000)), "the bass kept playing");
}

#[test]
fn a_sound_card_that_goes_away_at_rest_comes_back_with_the_next_key() {
    let cards = Cards::at(48_000);
    let mut studio = Studio::new(jam(), Box::new(cards.clone()));
    let keys = studio.controller();
    studio.look();
    assert_eq!(cards.opened(), 1);
    studio.act(Command::PlayOn(Some(0)));
    cards.play(4_800);
    for (rate, opened) in [(44_100, 2), (96_000, 3)] {
        cards.fail("the sound output is gone");
        cards.0.borrow_mut().rate = rate;
        for _ in 0..10 {
            studio.look();
        }
        assert_eq!(studio.problem(), None, "nobody has missed it");
        assert_eq!(cards.opened(), opened - 1, "and nobody needs it");
        keys.say(on(36));
        studio.look();
        assert_eq!(cards.opened(), opened);
        let heard = cards.play(rate as usize / 2);
        assert!(loudest(&heard) > 0.5, "the key that woke it is heard");
        keys.say(off(36));
        studio.look();
        assert_eq!(studio.problem(), None);
    }

    // The same with play. It is a run like any other.
    cards.fail("the sound output is gone");
    cards.0.borrow_mut().rate = 48_000;
    studio.act(Command::Play);
    assert!(studio.is_playing());
    assert_eq!((cards.opened(), studio.problem()), (4, None));
    let expected = song_from(&jam(), q(0, 1), 48_000);
    assert_same(&cards.play(48_000), &expected);
    studio.look();
    assert!(studio.is_playing());

    // While it plays, somebody has to know.
    cards.fail("the sound output is gone");
    studio.look();
    assert!(!studio.is_playing());
    assert_eq!(studio.problem(), Some("the sound output is gone"));
    assert_eq!(cards.opened(), 4);
}

#[test]
fn a_computer_without_a_sound_card_only_says_so_when_it_matters() {
    let cards = Cards::at(48_000);
    cards.0.borrow_mut().gone = Some("there is no sound output".into());
    let mut studio = Studio::new(jam(), Box::new(cards.clone()));
    let keys = studio.controller();
    for _ in 0..10 {
        studio.look();
    }
    assert_eq!((cards.opened(), studio.problem()), (1, None));
    studio.act(Command::PlayOn(Some(0)));
    keys.say(on(36));
    studio.look();
    studio.look();
    assert_eq!(cards.opened(), 2);
    assert_eq!(studio.problem(), Some("there is no sound output"));
    studio.act(Command::Dismiss);
    studio.act(Command::Play);
    for _ in 0..10 {
        studio.look();
    }
    assert_eq!(cards.opened(), 3);
    assert!(!studio.is_playing());
    assert_eq!(studio.problem(), Some("there is no sound output"));
}

/// The sound card is let go of with the project, even in the middle of a note.
#[test]
fn a_project_that_is_closed_leaves_nothing_running() {
    let (mut studio, room) = studio();
    let keys = studio.controller();
    studio.act(Command::PlayOn(Some(1)));
    keys.say(on(40));
    wait(&mut studio, &room, 48_000);
    assert!(room.is_on());
    studio.act(Command::Stop);
    drop(studio);
    drop(keys);
    let heard = {
        drop(room.heard());
        room.wait(9_600);
        room.heard()
    };
    assert!(!room.is_on(), "nobody can ask for anything any more");
    assert!(is_silent(&heard[1_000..]));
}

#[test]
fn at_every_buffer_size_a_run_still_matches_the_reference_engine() {
    let frames = 98_304;
    let expected = song_from(&jam(), q(0, 1), frames);
    for buffer in studio::Buffer::ALL {
        let (mut studio, room) = studio_with(jam());
        // The room starts at 480 frames. Make an explicit change even at 256.
        if buffer == studio::Buffer::default() {
            studio.act(Command::Buffer(studio::Buffer::Frames64));
            room.wait(640);
            studio.look();
        }
        studio.act(Command::Buffer(buffer));
        room.wait(4096);
        studio.look();
        assert_eq!(studio.audio_health().frames, buffer.frames());
        drop(room.heard());
        studio.act(Command::Play);
        room.wait(frames);
        let heard = room.heard();
        // The engine at rest is still awake. A start lets it fade first.
        assert!(is_silent(&heard[..GIVES_WAY]));
        assert_same(&heard[GIVES_WAY..], &expected[..frames - GIVES_WAY]);
    }
}
