mod changing;
mod editor;
mod hands;
pub(crate) mod keeping;
mod recording;

use std::{
    collections::{BTreeSet, HashMap},
    sync::{Arc, atomic::Ordering::Relaxed},
};

use crate::handover;
use engine::{Controls, Health, Schedule, Share, Sound};
use model::{Performance, Song, Step};
use sound::Patience;
use timing::{Latency, Occurrence, OutOfRange, Pulse, Quarters};

use crate::{
    Rig, SessionError, Setup,
    metronome::Metronome,
    part::{self, Beginning, Part},
    stage::{Joining, Offer, Returned, Stage, Watch},
};
use changing::part;
use keeping::{Keeping, keep};

pub use editor::{EditorChanges, EditorTurn};
pub use hands::Moment;

type Lanes = HashMap<u64, (Option<u64>, Vec<Step>)>;

fn lanes_of(song: &Song) -> Lanes {
    let controls = 0..song.control_count();
    let lane = |control| {
        let start = song.value_at(control, Quarters::ZERO).map(f64::to_bits);
        (
            song.control_id(control),
            (start, song.control(control).to_vec()),
        )
    };
    controls.map(lane).collect()
}

/// A song being performed live. What it plays comes out of a [`Stage`].
#[derive(Debug)]
pub struct Player {
    editors: editor::Editors,
    song: Song,
    setup: Setup,
    now: Part<Controls>,
    coming: Option<Coming>,
    offers: handover::Sender<Offer, 1>,
    returned: handover::Receiver<Returned, 2>,
    /// From the listener's first frame until the song is heard. Changing devices
    /// never changes it.
    wait: Latency,
    /// What went wrong in engines that have been retired.
    past: Health,
    refused: Option<SessionError>,
    stop_error: Option<SessionError>,
    changed_at: Option<Occurrence>,
    /// The song has stopped, or never started. There is nothing on it any more.
    is_at_rest: bool,
    /// Every lane as it was last written, by the id of its control. A song at rest has
    /// none of them.
    lanes: Lanes,
    /// The beat that somebody would start from.
    starts: Quarters,
    watch: Arc<Watch>,
    /// Devices that nobody else listens to any more, and what they wrote in for that.
    listened: Vec<Share>,
}

/// A new set of devices, on its way in.
#[derive(Debug)]
struct Coming {
    part: Part<Controls>,
    /// Here while it warms up, and gone once it has been offered.
    sound: Option<Sound>,
    /// How much later the new engine counts the same moment.
    shift: i64,
    /// Its devices that work somewhere else, or that play on from before.
    remotes: Vec<Joining>,
    keeping: Keeping,
    /// Offers that came too late.
    missed: u32,
    /// When devices were changed the last time before.
    before: Option<Occurrence>,
}

/// The next frame that an engine plays, by its own count.
fn playing(part: &Part<Controls>) -> i64 {
    part.engine.next().get()
}

impl Player {
    /// Set a song up to be played live. The stage belongs on the audio thread.
    /// `setup.ahead` is how long this side may be busy before a note is late.
    ///
    /// # Errors
    /// The rig cannot play this song.
    pub fn live(song: Song, rig: Rig, setup: Setup) -> Result<(Self, Stage), SessionError> {
        let (setup, lanes) = (setup.settled(), lanes_of(&song));
        let mut performance = Performance::new(&song).starting_at(setup.from);
        if let Some(looping) = setup.looping {
            performance = performance.in_loop(looping)?;
        }
        let began = Beginning::of(&song, setup)?;
        let mut rig = rig;
        let keeping = keep::<Controls>(&mut rig, None, (true, 0));
        keeping.listen(true);
        // Until the stage begins, nobody hears it.
        keeping.waits.set(Patience::Brief);
        let (mut now, sound) = part(&song, rig, &began, |ready| {
            let first = ready.start.first;
            Ok((first, ready.entries.picked_up(&performance, &song, first)?))
        })?;
        now.keeps = keeping.keeps;
        // One change at a time, so there is always room.
        let (offers, offered) = handover::channel::<_, 1>();
        let (returns, returned) = handover::channel::<_, 2>();
        let remotes = now.remotes.iter();
        let remotes = remotes.map(|remote| Joining::new(remote.turn.clone(), None));
        let watch = Watch {
            waits: keeping.waits.clone(),
            ..Watch::default()
        };
        let (remotes, watch) = (remotes.collect(), Arc::new(watch));
        let both = (offered, returns);
        let clicks = Metronome::new(song.tempo().sample_rate(), began.from);
        let clicks = (clicks, Arc::clone(&watch));
        let stage = Stage::new(sound, remotes, part::BLOCK, both, clicks);
        let player = Self {
            editors: editor::Editors::default(),
            wait: now.entries.wait,
            song,
            setup,
            now,
            coming: None,
            offers,
            returned,
            past: Health::default(),
            refused: None,
            stop_error: None,
            changed_at: None,
            is_at_rest: false,
            lanes,
            starts: setup.from,
            watch,
            listened: vec![],
        };
        Ok((player, stage))
    }

    /// Set up the devices of a song that doesn't roll, to be played by hand. Its
    /// controls are where the song would start with them.
    ///
    /// # Errors
    /// The rig cannot play this song.
    pub fn at_rest(song: &Song, rig: Rig, setup: Setup) -> Result<(Self, Stage), SessionError> {
        let controls = 0..song.control_count();
        let values = controls.map(|control| song.value_at(control, setup.from));
        let pulse = song.pulse().resting_at(setup.from)?;
        let silent = song.at_rest(&values.collect::<Vec<_>>(), pulse);
        let starts = setup.from;
        let setup = Setup {
            from: Quarters::ZERO,
            looping: None,
            ..setup
        };
        let (mut player, stage) = Self::live(silent, rig, setup)?;
        player.now.engine.stop();
        player.is_at_rest = true;
        (player.lanes, player.starts) = (lanes_of(song), starts);
        Ok((player, stage))
    }

    /// Somebody would start the song from another beat now. That is where the lanes
    /// are read that are edited while it is stopped.
    pub const fn starts_at(&mut self, beat: Quarters) {
        self.starts = beat;
    }

    /// Stop the song as soon as possible, for good. Everything that was played
    /// until then is still heard, keys go up, and tails ring out. From then on
    /// there are only hands, and what they play is no part of the performance.
    ///
    /// New devices that were on their way in may be given up, because they had
    /// played past that moment already. `true` if there were any.
    pub fn stop(&mut self) -> bool {
        if std::mem::replace(&mut self.is_at_rest, true) {
            return false;
        }
        self.editors.stopped();
        let is_changing = self.coming.is_some();
        // The stage has only seen one that was offered.
        if (self.coming.as_ref()).is_some_and(|coming| coming.sound.is_some()) {
            self.give_up();
        }
        let coming = self.coming.as_mut().map(|coming| &mut coming.part);
        for part in [&mut self.now].into_iter().chain(coming) {
            if let Err(error) = part.finish(&self.song, self.setup.ahead) {
                self.stop_error = Some(error);
            }
        }
        let controls = 0..self.song.control_count();
        let values = controls.map(|control| self.control(control));
        // It goes on as fast as it was by then.
        let pulse = self.pulse_now();
        let pulse = pulse.unwrap_or_else(|OutOfRange| self.song.pulse().clone());
        self.song = self.song.at_rest(&values.collect::<Vec<_>>(), pulse);
        let coming = self.coming.as_mut().map(|coming| &mut coming.part);
        for part in [&mut self.now].into_iter().chain(coming) {
            part.engine.stop();
            part.performance = part.performance.at_rest(&self.song);
        }
        is_changing
    }

    /// How the song goes at what is being played now, if it stays that way.
    fn pulse_now(&self) -> Result<Pulse, OutOfRange> {
        let next = self.now.engine.next();
        let next = next.occurrence(self.now.entries.pre_roll())?;
        let route = self.now.performance.route();
        let place = route.place(route.quarters_at(next)?)?;
        self.song.pulse().resting_at(place)
    }

    /// Whether the song has stopped, or never started.
    #[must_use]
    pub const fn is_at_rest(&self) -> bool {
        self.is_at_rest
    }

    /// Whether the stage plays nothing, because nothing can be heard. Whatever
    /// happens to it wakes it.
    #[must_use]
    pub fn is_asleep(&self) -> bool {
        self.watch.is_asleep.load(Relaxed)
    }

    /// Keep it from falling asleep, because somebody is looking at a device.
    pub fn stay_awake(&self, stays_awake: bool) {
        self.watch.stays_awake.store(stays_awake, Relaxed);
    }

    /// Have every beat of the song clicked along with it, or no more of them. A click
    /// that has begun is heard to its end. It is no part of the song: no device, meter
    /// or take ever has it.
    pub fn metronome(&self, is_on: bool) {
        self.watch.has_metronome.store(is_on, Relaxed);
    }

    /// How it is going, over every engine so far.
    #[must_use]
    pub fn health(&self) -> Health {
        self.together(self.now.engine.health())
    }

    fn together(&self, now: Health) -> Health {
        Health {
            stopped: now.stopped,
            silenced: now.silenced.or(self.past.silenced),
            late: now.late.saturating_add(self.past.late),
        }
    }

    /// The frame of the song that is being heard, counted from its first beat.
    /// Until the song is heard it is before where it started.
    ///
    /// # Errors
    /// It does not fit.
    pub fn heard(&self) -> Result<Occurrence, OutOfRange> {
        self.now.heard()
    }

    /// The frame of the song that it started from.
    #[must_use]
    pub const fn from(&self) -> Occurrence {
        self.now.entries.from
    }

    /// The recordings that had to fall silent because the
    /// anchors moved faster than eight file frames per output frame.
    #[must_use]
    pub fn too_fast(&self) -> Arc<BTreeSet<u64>> {
        Arc::clone(&self.now.entries.too_fast)
    }

    /// From the first frame of sound until the song is heard.
    #[must_use]
    pub const fn wait(&self) -> Latency {
        self.wait
    }

    #[must_use]
    pub const fn song(&self) -> &Song {
        &self.song
    }

    #[must_use]
    pub const fn performance(&self) -> &Performance {
        &self.now.performance
    }
}

#[cfg(test)]
mod tests {
    use engine::{Inputs, Now, Outputs, Payload, Processor, ScheduleError};
    use model::{Action, Clip, ClipId, Note, NoteEvent, Scene};
    use project::{Device, Edit, Project, Settings, Track};
    use timing::{Loop, NodeId, RenderFrame, Tempo, TempoMap};

    use super::*;
    use crate::{Jam, Likeness, Own, Quantize, build, stage::Pace};

    const SHORTER: Jam = Jam {
        nudges: [0; 2],
        spectral: false,
        echo: None,
    };

    fn beats(count: i64) -> Quarters {
        Quarters::new(count, 1).expect("a real length")
    }

    fn song() -> Song {
        let note = Note {
            at: Quarters::ZERO,
            length: beats(1),
            key: 36,
            ..Note::default()
        };
        let clip = Clip::new(beats(1), vec![note]).expect("a valid clip");
        let tempo = Tempo::new(48_000, 120, 1).expect("a real tempo");
        let tempo = TempoMap::steady(tempo).expect("a playable tempo");
        Song::new(tempo, vec![clip], vec![vec![]; 2]).expect("valid")
    }

    fn live(setup: Setup) -> (Player, Stage) {
        let setup = Setup {
            ahead: 2_400,
            ..setup
        };
        Player::live(song(), Jam::default().rig(), setup).expect("it fits")
    }

    fn play(player: &mut Player, stage: &mut Stage, blocks: usize) {
        for _ in 0..blocks {
            player.keep_up().expect("nothing goes wrong");
            stage.play(&mut [[0.0; 2]; 480]);
        }
    }

    #[test]
    fn a_full_queue_refuses_a_press_without_recording_it_and_retries_a_release() {
        let (mut player, mut stage) = live(Setup::default());
        play(&mut player, &mut stage, 20);
        player.press(1, NoteEvent::on(41), None).unwrap();
        play(&mut player, &mut stage, 10);
        player.keep_up().unwrap();

        // Fill the live queue on another track, one event per frame so that
        // nothing overflows when the stage plays the next block.
        let engine = &mut player.now.engine;
        let next = engine.next().get();
        for index in 0..=65_536 {
            let at = RenderFrame::new(next + index);
            if engine.play_now(NodeId::new(0), at, Payload::off(36)) == Err(ScheduleError::Full) {
                break;
            }
        }
        let before = player.performance().clone();
        let take = player.take(beats(2)).unwrap();
        let refused = player.press(1, NoteEvent::on(45), None);
        assert_eq!(refused, Err(SessionError::Schedule(ScheduleError::Full)));
        assert_eq!(player.performance(), &before);
        assert_eq!(player.take(beats(2)).unwrap(), take);

        player.press(1, NoteEvent::off(41), None).unwrap();
        let owed = player.now.owed.iter();
        let owed: Vec<_> = owed.map(|&(node, _, what)| (node, what)).collect();
        assert_eq!(owed, [(NodeId::new(1), Payload::off(41))]);
        assert_ne!(player.take(beats(2)).unwrap(), take);
        play(&mut player, &mut stage, 2);
        assert_eq!(player.now.owed, []);
        assert_eq!(player.health(), Health::default());
    }

    #[test]
    fn an_offer_that_comes_too_late_is_warmed_up_further_and_made_again() {
        let (mut player, mut stage) = live(Setup::default());
        play(&mut player, &mut stage, 100);
        player.change(SHORTER.rig()).expect("it fits");
        // As if the audio thread had been a long way ahead of what we knew.
        for missed in 1..=2 {
            let coming = player.coming.as_mut().expect("it was asked for");
            let sound = coming.sound.take().expect("it has not been offered");
            coming.keeping.listen(true);
            assert!(matches!(coming.keeping.waits.get(), Patience::None));
            let offer = Offer {
                sound,
                at: Some(RenderFrame::new(stage.sound.next().get() - 1)),
                shift: 0,
                remotes: vec![],
                pace: Pace::of(&[]),
            };
            assert!(player.offers.try_send(offer).is_ok(), "there is room");
            stage.play(&mut [[0.0; 2]; 480]);
            player.take_back();
            let coming = player.coming.as_ref().expect("it is still wanted");
            assert_eq!(coming.missed, missed);
            assert!(coming.sound.is_some());
            // Nobody hears it for now, so it can wait for a disk again.
            assert!(matches!(coming.keeping.waits.get(), Patience::Brief));
        }
        let playing = player.now.engine.next();
        while player
            .coming
            .as_ref()
            .is_some_and(|coming| coming.sound.is_some())
        {
            player.keep_up().expect("nothing goes wrong");
        }
        // More time is left after every miss: three times as much by now.
        let at = player.changed_at().expect("it was offered").get();
        let left = at + i64::from(player.now.entries.wait.get()) - playing.get();
        assert!((7_200..7_200 + 1_024).contains(&left), "{left} frames");
        play(&mut player, &mut stage, 30);
        assert!(!player.is_changing());
        assert_eq!(player.now.entries.wait.get(), 6_207 - 4_096);
    }

    #[test]
    fn new_devices_start_as_far_back_as_they_were_asked_to() {
        let starts = |warm_up| {
            let (mut player, mut stage) = live(Setup {
                warm_up,
                ..Setup::default()
            });
            play(&mut player, &mut stage, 100);
            player.change(SHORTER.rig()).expect("it fits");
            let coming = player.coming.expect("it was asked for");
            coming.sound.expect("it has not been offered").next().get()
        };
        // Frame 48,000 of the old engine is 4,096 less for the shorter one,
        // which takes 2,111 to be heard.
        assert_eq!(starts(Some(10_000)), 48_000 - 4_096 - 2_111 - 10_000);
        assert_eq!([starts(None), starts(Some(1_000_000))], [0, 0]);
    }

    #[test]
    fn a_song_edit_limits_rewind_to_the_written_keys_the_player_still_knows() {
        for warm_up in [None, Some(480_000)] {
            let (mut player, mut stage) = live(Setup {
                warm_up,
                ..Setup::default()
            });
            play(&mut player, &mut stage, 100);
            player.edit(song()).expect("edit");
            player
                .now
                .performance
                .forget_written_before(Occurrence::new(24_000));
            let changing = player.change(SHORTER.rig());
            if warm_up.is_some() {
                changing.expect("shorter warm-up");
                let next = &player.coming.as_ref().expect("joining").part.performance;
                for track in 0..2 {
                    assert!(next.played_to(track) >= Occurrence::new(24_000));
                }
            } else {
                // A caller asking for the full history must be told.
                changing.expect_err("there is no exact replay");
                assert!(!player.is_changing());
            }
            play(&mut player, &mut stage, 100);
            assert_eq!(player.health(), Health::default());
            assert_eq!(player.refused(), None);
            assert_eq!(player.changed_at().is_some(), warm_up.is_some());
        }
    }

    #[test]
    fn losing_an_ordinary_device_cannot_skip_the_warm_up_of_a_hand_built_rig() {
        let mut old = Jam::default().rig();
        old.owns.push(Own {
            node: NodeId::new(1),
            shift: 0,
            like: Likeness {
                id: 7,
                made_from: "the same".into(),
            },
            on_stage: None,
        });
        let setup = Setup {
            ahead: 2_400,
            ..Setup::default()
        };
        let (mut player, mut stage) = Player::live(song(), old, setup).expect("it fits");
        play(&mut player, &mut stage, 100);
        player.change(SHORTER.rig()).expect("it fits");
        let coming = player.coming.expect("it was asked for");
        assert_eq!(coming.sound.expect("not offered yet").next().get(), 0);
    }

    #[test]
    fn an_input_alone_has_no_past_to_warm_up_for_even_with_no_other_devices_to_share() {
        const RATE: u32 = 48_000;
        for devices in [vec![], vec![Device::new("kick", Settings::new())]] {
            let track = Track {
                devices,
                ..Track::default()
            };
            let project = Project {
                tracks: vec![track].into(),
                ..Project::default()
            };
            let (_ear, inlet) = tape::ear(tape::Shape {
                rate: RATE,
                channels: 1,
            });
            let input = crate::Monitor::new(inlet.live(), 0, false, RATE, Arc::default());
            let inputs = [(project.tracks[0].id.get(), input)].into();
            let rig = |on| {
                if on {
                    crate::build_monitored(&project, RATE, None, (&|_, _| None, &|_| None), &inputs)
                } else {
                    build(&project, RATE)
                }
                .expect("it fits")
                .rig
            };
            let song = project.song(RATE).expect("it plays");
            let setup = Setup {
                ahead: 2_400,
                warm_up: Some(10 * RATE),
                ..Setup::default()
            };
            for on in [true, false] {
                let (mut player, mut stage) =
                    Player::live(song.clone(), rig(!on), setup).expect("it fits");
                play(&mut player, &mut stage, 100);
                player.change(rig(on)).expect("no other change");
                let coming = player.coming.expect("it is under way");
                let at = coming.sound.expect("it has not been offered").next();
                assert_eq!(at.get(), 48_000);
            }
        }
    }

    /// A device that never says anything sensible.
    struct Broken;

    impl Processor for Broken {
        fn process(&mut self, _: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
            outputs.audio(0).fill([f32::NAN; 2]);
        }
    }

    /// The more is warmed up, the later an edit is heard. In a large song it never would
    /// be.
    #[test]
    fn only_what_is_new_is_warmed_up() {
        const RATE: u32 = 48_000;
        let rig = |project: &Project| build(project, RATE).expect("it can be played").rig;
        let track = |kind: &str| Track {
            devices: vec![Device::new(kind, Settings::new())],
            ..Track::default()
        };
        let whole = Project {
            tracks: ["bass", "drive", "kick"]
                .iter()
                .map(|kind| track(kind))
                .collect(),
            ..Project::default()
        };
        let mut less = whole.clone();
        less.apply(&Edit::RemoveTrack(2));
        // The same devices with other ids are other devices.
        let mut other = whole.clone();
        other.tracks = ["bass", "bass", "bass"]
            .iter()
            .map(|kind| track(kind))
            .collect();
        let setup = Setup {
            ahead: 2_400,
            warm_up: Some(RATE * 10),
            ..Setup::default()
        };
        let song = |project: &Project| project.song(RATE).expect("it plays");
        let (mut player, mut stage) =
            Player::live(song(&whole), rig(&whole), setup).expect("it fits");
        play(&mut player, &mut stage, 1_200);
        for (project, back) in [(&less, 0), (&whole, RATE), (&other, RATE * 10)] {
            player.edit(song(project)).expect("it can be followed");
            player.change(rig(project)).expect("nothing else is");
            let coming = player.coming.as_ref().expect("just now");
            let next = coming.part.engine.next().get();
            let wait = i64::from(coming.part.entries.wait.get());
            let ago = playing(&player.now) + coming.shift - next - wait;
            assert_eq!(ago, i64::from(back));
            play(&mut player, &mut stage, 400);
            assert!(!player.is_changing());
        }
    }

    /// It would be silent for good if it was kept.
    #[test]
    fn a_device_that_broke_is_made_again() {
        let own = |mut rig: Rig| {
            let like = Likeness {
                id: 7,
                made_from: "the same".into(),
            };
            let node = NodeId::new(1);
            rig.owns.push(Own {
                node,
                shift: 0,
                on_stage: None,
                like,
            });
            rig
        };
        let mut broken = own(Jam::default().rig());
        broken.devices[1] = Box::new(Broken);
        let setup = Setup {
            ahead: 2_400,
            ..Setup::default()
        };
        for (rig, is_shared) in [(broken, false), (own(Jam::default().rig()), true)] {
            let (mut player, mut stage) = Player::live(song(), rig, setup).expect("it fits");
            play(&mut player, &mut stage, 10);
            player.change(own(Jam::default().rig())).expect("it fits");
            let shares = player
                .coming
                .as_ref()
                .map(|coming| coming.keeping.shares_any());
            assert_eq!(shares, Some(is_shared));
            play(&mut player, &mut stage, 200);
            assert!(!player.is_changing());
            assert_eq!(player.now.engine.health(), Health::default());
        }
    }

    #[test]
    fn what_went_wrong_is_remembered_after_the_devices_have_changed() {
        let mut rig = Jam::default().rig();
        rig.devices[1] = Box::new(Broken);
        let setup = Setup {
            ahead: 2_400,
            ..Setup::default()
        };
        let (mut player, mut stage) = Player::live(song(), rig, setup).expect("it fits");
        play(&mut player, &mut stage, 10);
        let broken = Health {
            silenced: Some(NodeId::new(1)),
            ..Health::default()
        };
        assert_eq!(player.health(), broken);
        player.change(SHORTER.rig()).expect("it fits");
        play(&mut player, &mut stage, 200);
        assert!(!player.is_changing());
        assert_eq!(player.health(), broken);

        // Late notes add up over both.
        player.past.late = 3;
        let now = Health {
            late: 2,
            silenced: Some(NodeId::new(5)),
            stopped: None,
        };
        assert_eq!(player.together(now), Health { late: 5, ..now });
    }

    #[test]
    fn a_player_gives_a_take_for_every_pass() {
        let looping = Loop::new(Quarters::ZERO, beats(4));
        let (mut player, mut stage) = live(Setup {
            looping,
            ..Setup::default()
        });
        play(&mut player, &mut stage, 10);
        let scene = Scene(vec![Action::Launch(ClipId::new(0)), Action::Leave]);
        player.launch(&scene, Quantize::Bar).expect("a valid scene");
        let takes = player.takes(beats(12)).expect("it fits");
        assert_eq!(takes.len(), 3);
        assert_eq!(takes[1].song.track(0).len(), 1);
    }
}
