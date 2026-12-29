//! Edits, keys and faders while the song plays.

use engine::ScheduleError;
use headless::{Frame, Moment, Player, Quantize, SessionError, Setup, Stage, jam};
use model::{Action, ClipId, NoteEvent, Scene, Song};
use timing::{Loop, Occurrence, ProjectFrame, Quarters, Tempo, TempoMap};

use crate::{LIVE, SHORTER, TOUCHED, is_loud, loudest, q, song};

#[test]
fn an_edit_is_heard_while_the_song_plays_and_so_is_undoing_it() {
    let (mut player, mut stage) = Player::live(song(), jam([0, 0]), LIVE).unwrap();
    assert!(loudest(&mut player, &mut stage, 60_000) > 0.1);
    let empty = Song::new(song().tempo(), song().clips().to_vec(), vec![vec![]; 2]).unwrap();
    player.edit(empty).unwrap();
    // The bass was in the middle of a note.
    loudest(&mut player, &mut stage, 72_000);
    assert!(loudest(&mut player, &mut stage, 24_000) < 1e-3);
    // Even while devices are being changed.
    player.change(SHORTER.rig()).unwrap();
    player.edit(song()).unwrap();
    loudest(&mut player, &mut stage, 60_000);
    assert!(!player.is_changing());
    assert!(loudest(&mut player, &mut stage, 24_000) > 0.1);
    assert_eq!(player.health(), engine::Health::default());
    let until = song().tempo().quarters_at(ProjectFrame::new(200_000));
    assert_eq!(player.capture(until).unwrap(), song());

    let slower = Song::new(
        TempoMap::steady(Tempo::new(48_000, 170, 1).unwrap()).unwrap(),
        song().clips().to_vec(),
        vec![vec![]; 2],
    );
    let refused = player.edit(slower.unwrap());
    assert_eq!(refused, Err(SessionError::CannotFollow));
    assert_eq!(player.song(), &song());
}

#[test]
fn where_a_scene_would_land_is_known_without_launching_it() {
    let (mut player, mut stage) = Player::live(song(), jam([0, 0]), LIVE).unwrap();
    loudest(&mut player, &mut stage, 100_000);
    let drop = Scene(
        [2, 3]
            .map(|clip| Action::Launch(ClipId::new(clip)))
            .to_vec(),
    );
    let before = player.performance().clone();
    let asked = player.would_land(&drop, Quantize::Bar).unwrap();
    assert_eq!(player.performance(), &before);
    assert_eq!(player.launch(&drop, Quantize::Bar), Ok(asked));
}

/// Keys are heard on the instrument at once, and captured where the song was
/// when they were pressed, however long the devices take.
#[test]
fn keys_played_by_hand_are_heard_and_captured() {
    for from in [Quarters::ZERO, q(16, 1)] {
        let setup = Setup { from, ..LIVE };
        let silent = Song::new(song().tempo(), vec![], vec![vec![]; 2]).unwrap();
        let silent = silent.with_controls(vec![vec![]]).unwrap();
        let (mut player, mut stage) = Player::live(silent, jam([0, 0]), setup).unwrap();
        assert_eq!(loudest(&mut player, &mut stage, 96_000), 0.0);
        let pressed = player.heard().unwrap();
        let key = 40;
        player.press(1, NoteEvent::on(key), None).unwrap();
        // It has to go through the whole chain first.
        assert_eq!(loudest(&mut player, &mut stage, 5_760), 0.0);
        assert!(loudest(&mut player, &mut stage, 9_600) > 0.05);
        // Devices can change while a key is down.
        player.change(SHORTER.rig()).unwrap();
        assert!(loudest(&mut player, &mut stage, 48_000) > 0.05);
        assert!(!player.is_changing());
        assert!(loudest(&mut player, &mut stage, 48_000) > 0.05);
        let released = player.heard().unwrap();
        player.press(1, NoteEvent::off(key), None).unwrap();
        loudest(&mut player, &mut stage, 24_000);
        assert!(loudest(&mut player, &mut stage, 24_000) < 1e-3);
        assert_eq!(player.health(), engine::Health::default());

        let beat = |frame: Occurrence| song().tempo().quarters_at(ProjectFrame::new(frame.get()));
        let taken = player.capture(beat(player.heard().unwrap())).unwrap();
        let placed = taken.track(1)[0];
        let note = taken.clip(placed.clip).unwrap().notes()[0];
        let from = placed.at.plus(note.at).unwrap();
        assert_eq!((from, note.key), (beat(pressed), key));
        assert_eq!(from.plus(note.length).unwrap(), beat(released));
    }
}

/// While two engines are there, both are asked for room before either is told.
#[test]
fn a_key_that_there_is_no_room_for_leaves_no_trace() {
    let silent = Song::new(song().tempo(), vec![], vec![vec![]; 2]).unwrap();
    let silent = silent.with_controls(vec![vec![]]).unwrap();
    let (mut player, mut stage) = Player::live(silent, jam([0, 0]), LIVE).unwrap();
    loudest(&mut player, &mut stage, 9_600);
    player.change(SHORTER.rig()).unwrap();
    let mut strikes = (0..1 << 18).map(|_| NoteEvent::on(40));
    let refused = strikes.find_map(|strike| player.press(1, strike, None).err());
    let full = SessionError::Schedule(ScheduleError::Full);
    assert_eq!(refused, Some(full.clone()));
    let before = player.performance().clone();
    let touched = TOUCHED.get();
    let refused = player.press(1, NoteEvent::on(41), None);
    assert_eq!(TOUCHED.get(), touched);
    assert_eq!(refused, Err(full));
    assert_eq!(player.performance(), &before);
    // Whatever is down can always come up.
    assert_eq!(player.press(1, NoteEvent::off(40), None), Ok(()));
}

/// The moment a key was pressed is known better than when anyone got round to it.
#[test]
fn a_key_sounds_a_fixed_time_after_it_was_pressed() {
    let silent = Song::new(song().tempo(), vec![], vec![vec![]; 2]).unwrap();
    let silent = silent.with_controls(vec![vec![]]).unwrap();
    let first_sound = |pressed: i64, from| {
        let setup = Setup { from, ..LIVE };
        let (mut player, mut stage) = Player::live(silent.clone(), jam([0, 0]), setup).unwrap();
        let mut heard = vec![[0.0; 2]; 96_000];
        let mut done = 0;
        let mut waiting = Some(pressed);
        for block in heard.chunks_mut(480) {
            // It is dealt with whenever the block it happened in is over.
            if let Some(moment) = waiting.take_if(|moment| *moment < done) {
                let moment = Moment {
                    sound: moment,
                    margin: 480,
                };
                let kick = NoteEvent::on(36);
                player.press(0, kick, Some(moment)).unwrap();
            }
            player.keep_up().unwrap();
            stage.play(block);
            done += 480;
        }
        let first = heard.iter().position(|&frame| is_loud(frame)).unwrap();
        i64::try_from(first).unwrap() - pressed
    };
    let after = first_sound(20_000, Quarters::ZERO);
    for pressed in [20_001, 20_100, 20_159, 20_160, 20_161, 20_479] {
        let sounds = first_sound(pressed, Quarters::ZERO);
        assert_eq!(sounds, after, "pressed at {pressed}");
    }
    assert_eq!(first_sound(20_100, q(50, 3)), after);
}

/// A bass that never stops, on a rig with a mixer.
fn drone() -> project::Project {
    let device = |kind: &str| project::Device::new(kind, project::Settings::new());
    let whole = Quarters::whole(4);
    let clip = project::Clip {
        length: whole,
        notes: vec![project::Note {
            at: Quarters::ZERO,
            length: whole,
            key: 40,
            ..project::Note::default()
        }],
        ..Default::default()
    };
    let placed = project::Placement {
        clip: 0,
        at: Quarters::ZERO,
        length: Quarters::whole(400),
        offset: Quarters::ZERO,
        ..project::Placement::default()
    };
    let track = |kind| project::Track {
        devices: vec![device(kind)],
        placements: vec![placed],
        ..Default::default()
    };
    project::Project {
        clips: vec![clip].into(),
        tracks: vec![track("bass"), track("bass")].into(),
        ..Default::default()
    }
}

fn playing(song: &project::Project) -> (Player, Stage) {
    let rig = headless::build(song, 48_000).expect("it can be built").rig;
    Player::live(song.song(48_000).expect("it plays"), rig, LIVE).expect("it fits")
}

#[test]
fn looking_up_a_mixers_traces_does_not_touch_the_heap() {
    let project = drone();
    let (player, _stage) = playing(&project);
    let track = project.tracks[0].id.get();
    let before = TOUCHED.get();
    for _ in 0..8 {
        let traces = player.traces();
        assert!(traces.of(Some(track)).is_some());
        assert!(traces.of(None).is_some());
    }
    assert_eq!(TOUCHED.get(), before);
}

#[test]
fn a_traced_device_plays_its_first_block_without_touching_the_heap() {
    let project = drone();
    let (mut player, mut stage) = playing(&project);
    let bass = project.tracks[0].devices[0].id.get();
    player.traces().behind(bass).unwrap().watch(true);
    player.keep_up().expect("nothing goes wrong");
    let mut block = [[0.0; 2]; 480];
    let before = TOUCHED.get();
    stage.play(&mut block);
    assert_eq!(TOUCHED.get(), before);
    assert!(block.into_iter().any(is_loud));
}

/// A scope remembers where the sound was that is still in the device before it. A loop this
/// short comes back more often than it can remember.
#[test]
fn a_late_device_in_a_short_loop_is_traced_without_touching_the_heap() {
    let mut project = drone();
    let mut settings = project::Settings::new();
    settings.insert("frames".into(), 40_000.into());
    let late = project::Device::new("lookahead", settings);
    project.tracks[0].devices.push(late.clone());
    let rig = headless::build(&project, 48_000)
        .expect("it can be built")
        .rig;
    let setup = Setup {
        looping: Loop::new(Quarters::ZERO, q(1, 60)),
        ..LIVE
    };
    let song = project.song(48_000).expect("it plays");
    let (mut player, mut stage) = Player::live(song, rig, setup).expect("it fits");
    let tap = |player: &Player, is_watched| {
        let traces = player.traces();
        traces.behind(late.id.get()).unwrap().watch(is_watched);
    };
    for block in 0..300 {
        tap(&player, block % 100 > 50);
        player.keep_up().expect("nothing goes wrong");
        let before = TOUCHED.get();
        stage.play(&mut [[0.0; 2]; 480]);
        assert_eq!(TOUCHED.get(), before, "in block {block}");
    }
    assert_eq!(player.health(), engine::Health::default());
}

/// Gains for the tracks and the mix of a project, in that order.
fn gains(project: &project::Project, gains: &[Frame]) -> Vec<(project::Strip, Frame)> {
    let names = project.mixed().into_iter().map(|(name, _)| name);
    names.zip(gains.iter().copied()).collect()
}

#[test]
fn tracks_are_turned_down_while_they_play_without_a_click() {
    let drone = drone();
    let (mut player, mut stage) = playing(&drone);
    let before = loudest(&mut player, &mut stage, 48_000);
    assert!(before > 0.1);
    let mut levels = player.levels();
    assert!(levels.iter().all(|level| level[0] > 0.05), "{levels:?}");
    let mut play = |player: &mut Player, blocks: usize| -> Vec<Frame> {
        let mut heard = vec![];
        for _ in 0..blocks {
            player.keep_up().expect("nothing goes wrong");
            let mut block = [[0.0; 2]; 480];
            stage.play(&mut block);
            heard.extend(block);
        }
        heard
    };
    let steepest = |heard: &[Frame]| {
        let steps = heard.windows(2).map(|pair| (pair[1][0] - pair[0][0]).abs());
        steps.fold(0.0, f32::max)
    };
    let usual = steepest(&play(&mut player, 20));
    player.mix(&gains(&drone, &[[0.0; 2], [0.0; 2], [1.0; 2]]));
    let heard = play(&mut player, 20);
    let steps = steepest(&heard);
    assert!(steps < usual * 1.05, "a click: {steps} against {usual}");
    assert!(heard[1_000..].iter().all(|&frame| !is_loud(frame)));
    drop(player.levels());
    loudest(&mut player, &mut stage, 4_800);
    levels = player.levels();
    assert_eq!(levels, [[0.0; 2]; 3], "and the meters show it");

    player.mix(&gains(&drone, &[[1.0, 0.0], [0.0; 2], [1.0; 2]]));
    loudest(&mut player, &mut stage, 4_800);
    drop(player.levels());
    loudest(&mut player, &mut stage, 4_800);
    levels = player.levels();
    assert!(levels[0][0] > 0.05 && levels[2][0] > 0.05, "{levels:?}");
    assert_eq!(
        (levels[0][1], levels[1], levels[2][1]),
        (0.0, [0.0; 2], 0.0)
    );
    assert_eq!(player.health(), engine::Health::default());
}

/// Nothing comes after the mix's own strip, so it can be followed exactly.
#[test]
fn a_change_of_the_mix_begins_at_once_and_takes_five_milliseconds() {
    let block = |(player, stage): &mut (Player, Stage)| {
        let mut heard = vec![[0.0; 2]; 480];
        player.keep_up().unwrap();
        stage.play(&mut heard);
        heard
    };
    let drone = drone();
    let (mut plain, mut mixed) = (playing(&drone), playing(&drone));
    for _ in 0..100 {
        assert!(block(&mut plain) == block(&mut mixed));
    }
    mixed
        .0
        .mix(&gains(&drone, &[[1.0; 2], [1.0; 2], [0.5, 1.0]]));
    let pairs = [block(&mut plain), block(&mut mixed)];
    let mut left = 1.0_f32;
    for (before, after) in pairs[0].iter().zip(&pairs[1]) {
        left = (left - 1.0 / 240.0).max(0.5);
        assert!((after[0] - before[0] * left).abs() < 1e-6, "{left}");
        assert_eq!(after[1].to_bits(), before[1].to_bits());
    }
    assert!(pairs[0].iter().any(|&frame| is_loud(frame)));
}

#[test]
fn a_unit_of_gain_takes_five_milliseconds_at_each_rate() {
    let check = |rate| {
        let song = drone();
        let rig = headless::build(&song, rate).unwrap().rig;
        let (mut player, mut stage) = Player::live(song.song(rate).unwrap(), rig, LIVE).unwrap();
        assert!(loudest(&mut player, &mut stage, 48_000) > 0.1);
        player.mix(&gains(&song, &[[1.0; 2], [1.0; 2], [0.0, 1.0]]));
        player.keep_up().unwrap();
        let mut sound = [[0.0; 2]; 640];
        stage.play(&mut sound);
        let first_silent = sound.iter().rposition(|s| s[0] != 0.0).unwrap() + 2;
        assert!(sound.iter().all(|s| s[1] != 0.0));
        first_silent
    };
    let ends = [44_100, 48_000, 96_000].map(check);
    for (actual, exact) in ends.into_iter().zip([221, 240, 480]) {
        assert!(actual.abs_diff(exact) <= 1, "{ends:?}");
    }
}

#[test]
fn an_automated_strip_can_be_touched_and_soloed_without_touching_the_heap() {
    use project::{Address, Control, Send, Step, Track, What};

    let mut song = drone();
    song.tracks[1] = Track::default();
    song.tracks.push(Track::default());
    let first = Send {
        to: 1,
        ..Send::default()
    };
    let second = Send {
        to: 2,
        before_volume: true,
        ..Send::default()
    };
    song.tracks[0].sends = vec![first, second];
    for part in [song.tracks[0].id, first.id, second.id] {
        song.controls.push(Control {
            turns: Address::new(part, What::VOLUME),
            steps: vec![
                Step::line(Quarters::ZERO, -18.0),
                Step::new(Quarters::whole(1), 0.0),
            ],
            ..Control::default()
        });
    }
    let (mut player, mut stage) = playing(&song);
    for i in 0..50 {
        song.tracks[0].mix.pan = if i % 2 == 0 { -0.5 } else { 0.5 };
        song.tracks[1].mix.soloed = i % 3 == 1;
        song.tracks[2].mix.soloed = i % 3 == 2;
        player.set_bases(&headless::Bases::of(&song));
        player.keep_up().unwrap();
        let mut block = [[0.0; 2]; 480];
        let before = TOUCHED.get();
        stage.play(&mut block);
        assert_eq!(TOUCHED.get(), before);
        assert!(block.into_iter().any(is_loud));
    }
    assert_eq!(player.health(), engine::Health::default());
}
