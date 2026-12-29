//! Tracks that come and go while the song plays, with nobody listening.

mod common;

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use common::{jam, q};
use engine::Outside;
use project::{Chain, Device, Does, Edit, Format, LaneEdit, Memory, Project, Settings, Step};
use studio::{
    Command, Condition, Controller, Gesture, GivenUp, Heard, Listed, Mark, Midi, Rack, Rehearsal,
    Studio, Understudies, Wanted,
};
use touch::Velocity;

fn studio(song: Project) -> (Studio, Rehearsal) {
    let room = Rehearsal::default();
    let rack = Understudies::of(&[("Sweep", false), ("Voice", true)], &[]);
    let studio = Studio::new(song, Box::new(room.clone())).with(Box::new(rack));
    (studio, room)
}

/// Let some time pass, until new devices have taken over.
fn wait(studio: &mut Studio, room: &Rehearsal) {
    let is_changing = |studio: &Studio| studio.now().is_some_and(|now| now.changing);
    for waited in 0..2_000 {
        if waited > 30 && !is_changing(studio) {
            break;
        }
        room.wait(480);
        studio.look();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!is_changing(studio), "they never took over");
}

/// Let the bar go by that a launch waits for.
fn until_it_plays(studio: &mut Studio, room: &Rehearsal, track: usize, row: usize) {
    let plays = |studio: &Studio| studio.mark(track, row) == Mark::Playing;
    for _ in 0..500 {
        if plays(studio) {
            break;
        }
        room.wait(480);
        studio.look();
    }
    assert!(plays(studio), "it never played");
}

fn names(studio: &Studio) -> Vec<&str> {
    let tracks = studio.project().tracks.iter();
    tracks.map(|track| track.name.as_str()).collect()
}

#[test]
fn tracks_are_added_and_deleted_while_the_song_plays() {
    let (mut studio, room) = studio(jam());
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    until_it_plays(&mut studio, &room, 1, 0);
    assert_eq!([studio.mark(0, 0), studio.mark(1, 0)], [Mark::Playing; 2]);
    // The bass moves up, and everything that is known of it with it.
    studio.act(Command::Edit(Edit::RemoveTrack(0)));
    assert_eq!(studio.problem(), None);
    assert_eq!(names(&studio), ["Bass"]);
    assert_eq!(studio.mark(0, 0), Mark::Playing, "before anyone looks");
    wait(&mut studio, &room);
    assert!(studio.is_playing());
    assert_eq!(studio.mark(0, 0), Mark::Playing);
    assert_eq!(studio.now().unwrap().tracks.len(), 1);
    studio.act(Command::Edit(Edit::AddTrack));
    wait(&mut studio, &room);
    assert_eq!(studio.now().unwrap().tracks.len(), 2);
    assert_eq!(
        [studio.mark(0, 0), studio.mark(1, 0)],
        [Mark::Playing, Mark::Empty]
    );
    // Undo brings the drums back, and they play what was launched on them.
    for _ in 0..2 {
        studio.act(Command::Undo);
    }
    wait(&mut studio, &room);
    assert_eq!(names(&studio), ["Drums", "Bass"]);
    assert_eq!([studio.mark(0, 0), studio.mark(1, 0)], [Mark::Playing; 2]);
    assert_eq!(studio.problem(), None);
    assert!(studio.is_playing());
}

/// The track that keys play is the same one, whatever comes and goes around it. A key
/// that is held then goes up where it went down.
#[test]
fn keys_stay_with_their_track() {
    let (mut studio, room) = studio(jam());
    studio.act(Command::Play);
    wait(&mut studio, &room);
    studio.act(Command::PlayOn(Some(1)));
    let pads = studio.controller();
    let on = |key| Midi::NoteOn {
        channel: 0,
        key,
        velocity: Velocity::from_7_bits(100),
    };
    let off = |key| Midi::NoteOff {
        channel: 0,
        key,
        velocity: Velocity::NONE,
    };
    pads.say(on(50));
    room.wait(24_000);
    studio.act(Command::Edit(Edit::RemoveTrack(0)));
    assert_eq!(studio.plays_on(), Some(0));
    wait(&mut studio, &room);
    pads.say(off(50));
    pads.say(on(52));
    room.wait(12_000);
    pads.say(off(52));
    wait(&mut studio, &room);
    studio.act(Command::Capture);
    wait(&mut studio, &room);
    let song = studio.project();
    let placed = song.tracks[0].placements.iter();
    let notes = placed.flat_map(|placed| &song.clips[placed.clip as usize].notes);
    let by_hand: Vec<_> = notes.filter(|note| [50, 52].contains(&note.key)).collect();
    assert_eq!(by_hand.len(), 2, "{by_hand:?}");
    assert!(
        by_hand
            .iter()
            .all(|note| note.length > q(1, 4) && note.length < q(16, 1))
    );

    // Nobody plays it any more once it is gone, and it is there again after an undo.
    studio.act(Command::Edit(Edit::RemoveTrack(0)));
    assert_eq!(studio.plays_on(), None);
    pads.say(on(50));
    wait(&mut studio, &room);
    assert_eq!(studio.problem(), None);
    studio.act(Command::Undo);
    assert_eq!(studio.plays_on(), Some(0));
}

#[test]
fn a_meter_moves_with_its_track() {
    let mut song = jam();
    song.tracks[0].mix.muted = true;
    let (mut studio, room) = studio(song);
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    wait(&mut studio, &room);
    drop(studio.take_levels());
    wait(&mut studio, &room);
    // Nobody has looked at the levels since, and they are still those of the bass.
    studio.act(Command::Edit(Edit::RemoveTrack(0)));
    let levels = studio.take_levels();
    assert_eq!(levels.len(), 2);
    assert!(levels[0][0] > 0.01, "{levels:?}");
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % sides as u64).expect("less than the sides")
    }
}

/// Whatever somebody does while the song plays, it plays on, nothing goes wrong, and
/// nobody is told to stop first.
#[test]
fn anything_can_be_done_while_the_song_plays() {
    if cfg!(target_family = "wasm") {
        // It has no threads, and takes its time.
        return (1..=2).for_each(do_anything);
    }
    std::thread::scope(|scope| {
        for seed in 1..=8 {
            scope.spawn(move || do_anything(seed));
        }
    });
}

fn do_anything(seed: u64) {
    let mut dice = Dice(seed);
    let (mut studio, room) = studio(jam());
    let pads = studio.controller();
    studio.act(Command::Perform(Gesture::LaunchScene(0)));
    for step in 0..60 {
        let tracks = studio.project().tracks.len();
        let track = dice.below(tracks.max(1));
        let (does, scenes) = (dice.below(19), studio.project().scenes.len());
        let row = dice.below(scenes.max(1));
        let command = match does {
            0 | 1 => Command::Edit(Edit::AddTrack),
            2 | 3 if tracks > 0 => Command::Edit(Edit::RemoveTrack(track)),
            4 => Command::Edit(Edit::AddReturn),
            5 if tracks > 1 => Command::Edit(Edit::Group(vec![track])),
            6 => Command::Undo,
            7 => Command::Redo,
            8 => Command::Perform(Gesture::LaunchScene(dice.below(4))),
            14 if tracks > 0 && scenes > 0 => Command::Edit(Edit::NewClip { track, row }),
            15 | 16 if tracks > 0 => Command::Perform(Gesture::LaunchSlot { track, row }),
            17 => Command::Edit(Edit::AddScene),
            18 if scenes > 0 => Command::Edit(Edit::RemoveScene(row)),
            9 if tracks > 0 => {
                let device = match dice.below(3) {
                    0 => Device::plugin(Format::Clap, "test.Sweep", "Sweep", false),
                    1 => Device::new("drive", Settings::new()),
                    _ => Device::new("gate", Settings::new()),
                };
                let change = Chain::Add {
                    at: 9,
                    device,
                    control: None,
                };
                Command::Edit(Edit::Chain { track, change })
            }
            10 if tracks > 0 => {
                let plugged = (0..8).find(|&at| !studio.settings(track, at).is_empty());
                let device = plugged.unwrap_or(0);
                let setting = [1, 10, 11][dice.below(3)];
                Command::Automate {
                    track,
                    device,
                    setting,
                }
            }
            11 if !studio.project().controls.is_empty() => {
                let controls = &studio.project().controls;
                let control = controls[dice.below(controls.len())].id;
                let at = q(i64::try_from(dice.below(64)).expect("a few"), 1);
                let edit = LaneEdit::Add(Step::line(at, 0.5));
                Command::Edit(Edit::Lane { control, edit })
            }
            12 => Command::PlayOn((tracks > 0).then_some(track)),
            _ => Command::Edit(Edit::Send {
                track,
                to: dice.below(tracks.max(1)),
                volume: Some(-6.0),
                before_volume: dice.below(2) == 0,
            }),
        };
        studio.act(command.clone());
        pads.say(Midi::NoteOn {
            channel: 0,
            key: 40 + step % 12,
            velocity: Velocity::from_7_bits(90),
        });
        for _ in 0..dice.below(12) {
            room.wait(480);
            studio.look();
        }
        pads.say(Midi::NoteOff {
            channel: 0,
            key: 40 + step % 12,
            velocity: Velocity::NONE,
        });
        let what = format!("seed {seed}, step {step}: {command:?}");
        assert_eq!(studio.problem(), None, "{what}");
        assert!(studio.is_playing(), "{what}");
        let now = studio.now().map_or(0, |now| now.tracks.len());
        assert!(now == 0 || now == studio.project().tracks.len(), "{what}");
    }
    wait(&mut studio, &room);
    assert_eq!(studio.problem(), None);
    let late = studio.now().map(|now| now.late);
    assert_eq!(late, Some(0), "seed {seed}");
    studio.act(Command::Capture);
    wait(&mut studio, &room);
    assert_eq!(studio.problem(), None);
    studio.act(Command::Stop);
    // And then without a song, in the same way.
    for _ in 0..4 {
        let does = [Edit::AddTrack, Edit::RemoveTrack(0), Edit::AddReturn];
        studio.act(Command::Edit(does[dice.below(3)].clone()));
        for _ in 0..20 {
            room.wait(480);
            studio.look();
        }
    }
    assert_eq!(studio.problem(), None);
}

/// Pads that do something on a track stay with it.
#[test]
fn a_pad_launches_the_slot_that_it_was_given() {
    let (mut studio, room) = studio(jam());
    studio.act(Command::Play);
    let does = Does::LaunchSlot { track: 1, row: 0 };
    studio.act(Command::Learn(Some(does)));
    let pad = Midi::NoteOn {
        channel: 0,
        key: 36,
        velocity: Velocity::from_7_bits(100),
    };
    studio.controller().say(pad);
    studio.look();
    studio.act(Command::Edit(Edit::RemoveTrack(0)));
    studio.controller().say(pad);
    wait(&mut studio, &room);
    assert_eq!(studio.problem(), None);
    assert_eq!(studio.mark(0, 0), Mark::Playing);
}

fn pad(key: u8) -> Midi {
    Midi::NoteOn {
        channel: 9,
        key,
        velocity: Velocity::from_7_bits(100),
    }
}

fn map(studio: &mut Studio, does: Does, key: u8) {
    studio.act(Command::Learn(Some(does)));
    studio.controller().say(pad(key));
    studio.look();
    assert_eq!(studio.trigger(does), Some(pad(key).trigger()));
}

#[test]
fn a_pad_learns_what_was_pressed_wherever_that_has_gone() {
    let (mut studio, _) = studio(jam());
    let bass = |track| Some(Does::LaunchSlot { track, row: 0 });
    studio.act(Command::Learn(bass(1)));
    studio.act(Command::Edit(Edit::RemoveTrack(0)));
    assert_eq!(studio.learning(), bass(0));
    studio.act(Command::Undo);
    assert_eq!(studio.learning(), bass(1));
    studio.act(Command::Edit(Edit::RemoveTrack(1)));
    assert_eq!(studio.learning(), None);
}

/// It is touched just before a track goes, and heard of just after.
#[test]
fn a_pad_is_about_the_song_that_it_was_pressed_in() {
    let mut song = jam();
    song.apply(&Edit::AddTrack);
    let (mut studio, _) = studio(song);
    map(&mut studio, Does::Mute(Some(1)), 36);
    studio.controller().say(pad(36));
    studio.act(Command::Edit(Edit::RemoveTrack(0)));
    studio.look();
    let muted: Vec<_> = studio.project().tracks.iter().collect();
    let muted: Vec<_> = muted.iter().map(|on| (&*on.name, on.mix.muted)).collect();
    assert_eq!(muted, [("Bass", true), ("Track 3", false)]);
}

/// Presses a pad whenever it is told which plugins to run, which is in the middle of an
/// edit.
#[derive(Clone, Default)]
struct Meddler {
    pads: Arc<Mutex<Option<Controller>>>,
}

impl Rack for Meddler {
    fn plugins(&self) -> Arc<[Listed]> {
        Arc::default()
    }

    fn given_up(&self) -> Vec<GivenUp> {
        vec![]
    }

    fn look_again(&mut self) {}

    fn is_looking(&self) -> bool {
        false
    }

    fn run(&mut self, _: Vec<Wanted>) {
        if let Some(pads) = &*self.pads.lock().expect("nobody has failed") {
            pads.say(pad(36));
        }
    }

    fn find(&self, _: u64) -> Option<Arc<Outside>> {
        None
    }

    fn condition(&self, _: u64) -> Condition {
        Condition::Missing
    }

    fn start_again(&mut self, _: u64) {}

    fn has_editor(&self, _: u64) -> bool {
        false
    }

    fn show(&mut self, _: u64, _: &str) {}

    fn is_showing(&self) -> bool {
        false
    }

    fn missed(&self, _: u64) -> u32 {
        0
    }

    fn news(&mut self) -> Vec<Heard> {
        vec![]
    }

    fn recall(&mut self, _: Duration) -> (Vec<(u64, Memory)>, Vec<u64>) {
        (vec![], vec![])
    }

    fn offline(&self) -> Box<dyn Rack + Send> {
        Box::new(Self::default())
    }
}

#[test]
fn a_pad_that_is_pressed_during_an_edit_launches_what_it_says() {
    let mut song = jam();
    song.apply(&Edit::AddTrack);
    let (room, meddler) = (Rehearsal::default(), Meddler::default());
    let studio = Studio::new(song, Box::new(room.clone()));
    let mut studio = studio.with(Box::new(meddler.clone()));
    map(&mut studio, Does::LaunchSlot { track: 1, row: 0 }, 36);
    studio.act(Command::Play);
    wait(&mut studio, &room);
    *meddler.pads.lock().unwrap() = Some(studio.controller());
    studio.act(Command::Edit(Edit::RemoveTrack(0)));
    *meddler.pads.lock().unwrap() = None;
    assert_eq!(names(&studio), ["Bass", "Track 3"]);
    until_it_plays(&mut studio, &room, 0, 0);
    studio.act(Command::Undo);
    assert_eq!(studio.mark(0, 0), Mark::Ready, "nothing else was launched");
}

#[test]
fn an_unrelated_device_change_cannot_start_a_note_drawn_in_the_past() {
    use studio::{Buffer, Venue};
    let mut failures = vec![];
    for buffer in Buffer::ALL {
        for change in [false, true] {
            let mut song = jam();
            song.master.devices.clear();
            song.controls.clear();
            song.clips[0].notes.clear();
            song.tracks[0].devices = vec![Device::new("bass", Settings::new())];
            song.tracks[1].placements.clear();
            song.tracks[1].devices.clear();
            let mut room = Rehearsal::default();
            room.set_buffer(buffer);
            let mut studio = Studio::new(song, Box::new(room.clone()));
            studio.act(Command::Play);
            room.wait(32_768);
            studio.look();
            assert_eq!(studio.audio_health().frames, buffer.frames());
            studio.act(Command::Edit(Edit::Notes {
                clip: 0,
                remove: vec![],
                add: vec![project::Note {
                    key: 60,
                    at: q(0, 1),
                    length: q(3, 1),
                    ..project::Note::default()
                }],
            }));
            room.wait(16_384);
            studio.look();
            assert_eq!(studio.project().clips[0].notes.len(), 1);
            if change {
                studio.act(Command::Edit(Edit::Chain {
                    track: 1,
                    change: Chain::Add {
                        at: 0,
                        device: Device::new("drive", Settings::new()),
                        control: None,
                    },
                }));
            }
            room.wait(32_768);
            studio.look();
            assert_eq!(studio.problem(), None);
            assert_eq!(
                studio.project().tracks[1].devices.len(),
                usize::from(change)
            );
            let heard = room.heard();
            let peak = heard.iter().flatten().map(|v| v.abs()).fold(0.0, f32::max);
            if let Some(first) = heard.iter().position(|v| v[0] != 0.0) {
                failures.push((buffer.frames(), change, first, peak));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}
