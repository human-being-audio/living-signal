//! A fader has the same clock as the sound passed to its sends.

use headless::{Bases, Frame, Player, Quantize, Session, Setup, Stage, Which, build, export};
use project::{
    Address, Clip, Control, Device, Id, Note, Placement, Project, Send, Settings, Step, Track,
};
use timing::Quarters;

const RATE: u32 = 48_000;
const Q: usize = 24_000;
const END: usize = Q * 3;

fn beat(n: u32) -> Quarters {
    Quarters::whole(n)
}

fn bass() -> Project {
    let clip = Clip {
        length: beat(4),
        notes: vec![Note {
            key: 42,
            at: beat(0),
            length: beat(4),
            ..Note::default()
        }],
        ..Clip::default()
    };
    let track = Track {
        devices: vec![Device::new("bass", Settings::new())],
        placements: vec![Placement {
            length: beat(4),
            ..Placement::default()
        }],
        ..Track::default()
    };
    Project {
        speed: beat(120),
        tracks: vec![track].into(),
        clips: vec![clip].into(),
        ..Project::default()
    }
}

fn delay(frames: u32) -> Device {
    let mut setting = Settings::new();
    setting.insert("frames".into(), frames.into());
    Device::new("lookahead", setting)
}

fn send(project: &mut Project, to: u32, before_volume: bool) -> Id {
    let share = Send {
        to,
        before_volume,
        ..Send::default()
    };
    project.tracks[0].sends.push(share);
    share.id
}

fn lane(project: &mut Project, part: Id, key: &str, steps: &[(u32, f64)]) {
    let steps = steps.iter().map(|&(at, v)| Step::new(beat(at), v));
    project.controls.push(Control {
        turns: Address::new(part, key),
        name: key.into(),
        steps: steps.collect(),
        ..Control::default()
    });
}

fn session(project: &Project, engine: Which, from: u32) -> Session {
    let rig = build(project, RATE).expect("a rig").rig;
    let song = project.song(RATE).expect("a score");
    Session::new(
        song,
        rig,
        Setup {
            engine,
            from: beat(from),
            ..Setup::default()
        },
    )
    .expect("it fits")
}

fn play(player: &mut Session, mut frames: usize, block: u32) {
    while frames != 0 {
        let now = block.min(u32::try_from(frames).expect("a short song"));
        player.render(now).expect("on time");
        frames -= now as usize;
    }
}

fn heard(project: &Project, engine: Which, from: u32, frames: usize) -> Vec<Frame> {
    let mut playing = session(project, engine, from);
    let skip = playing.latency().get() as usize;
    play(&mut playing, frames + skip, 377);
    playing.heard().split_off(skip)
}

#[track_caller]
fn same(expected: &[Frame], heard: &[Frame]) {
    assert_eq!(expected.len(), heard.len());
    let differs = |(a, b): (&Frame, &Frame)| a.map(f32::to_bits) != b.map(f32::to_bits);
    if let Some(at) = expected.iter().zip(heard).position(differs) {
        assert_eq!(
            expected[at].map(f32::to_bits),
            heard[at].map(f32::to_bits),
            "at {at}: expected {:?}, heard {:?}",
            expected[at],
            heard[at]
        );
    }
}

/// Decrease the indicated channel from unity to silence in 240
/// samples. Gain is accumulated one sample at a time.
fn fades(raw: &[Frame], left: usize, right: usize) -> Vec<Frame> {
    let mut gain = [1.0_f32; 2];
    raw.iter()
        .enumerate()
        .map(|(at, frame)| {
            for (side, first) in [left, right].into_iter().enumerate() {
                if at >= first {
                    gain[side] = (gain[side] - 1.0 / 240.0).max(0.0);
                }
            }
            [frame[0] * gain[0], frame[1] * gain[1]]
        })
        .collect()
}

fn routed() -> Project {
    let mut song = bass();
    let slow = Track {
        devices: vec![delay(6_144)],
        ..Track::default()
    };
    song.tracks.push(slow);
    song.tracks.push(Track::default());
    send(&mut song, 1, false);
    send(&mut song, 2, true);
    song
}

#[test]
fn the_slow_return_and_the_dry_track_move_together() {
    for nudge in [0, 10_000, -10_000] {
        let mut song = routed();
        song.tracks[0].nudge_microseconds = nudge;
        let track = song.tracks[0].id;
        lane(&mut song, track, "pan", &[(1, -1.0)]);
        lane(&mut song, track, "muted", &[(2, 1.0)]);
        let mut alone = bass();
        alone.tracks[0].nudge_microseconds = nudge;
        let raw = heard(&alone, Which::Reference, 0, END);
        let shift = isize::try_from(nudge / 10_000).unwrap() * 480;
        let mute = (2 * Q).checked_add_signed(shift).unwrap();
        let pan = Q.checked_add_signed(shift).unwrap();
        let after = fades(&raw, mute, pan);
        let before = fades(&raw, mute, mute);
        assert_ne!(before[pan], after[pan]);
        let score = song.song(RATE).unwrap();
        let rig = build(&song, RATE).unwrap().rig;
        // Let the note run to its written end. At -10 ms stopping
        // at beat three would shorten it inside the comparison.
        let printed = export(&score, rig, beat(4)).unwrap();
        let skip = printed.run_up as usize;
        assert_eq!(printed.stems.len(), 3);
        for (stem, wanted) in printed.stems.iter().zip([&after, &after, &before]) {
            same(wanted, &stem[skip..skip + END]);
        }
        for engine in [Which::Live, Which::Reference] {
            let out = heard(&song, engine, 0, END);
            same(&printed.mix[skip..skip + END], &out);
        }
    }
}

#[test]
fn sends_to_the_same_return_can_take_turns() {
    let mut song = bass();
    song.tracks.push(Track::default());
    let first = send(&mut song, 1, false);
    let second = send(&mut song, 1, true);
    lane(&mut song, first, "volume", &[(1, -60.0)]);
    lane(&mut song, second, "volume", &[(2, -60.0)]);
    let raw = heard(&bass(), Which::Reference, 0, END);
    let a = fades(&raw, Q, Q);
    let b = fades(&raw, Q * 2, Q * 2);
    let expected = a
        .iter()
        .zip(b)
        .map(|(a, b)| [a[0] + b[0], a[1] + b[1]])
        .collect::<Vec<_>>();
    for _ in 0..2 {
        song.tracks[0].sends.swap(0, 1);
        let opened = Project::from_text(&song.to_text()).unwrap();
        let product = export(
            &opened.song(RATE).unwrap(),
            build(&opened, RATE).unwrap().rig,
            beat(3),
        )
        .unwrap();
        same(&raw, &product.stems[0][..END]);
        same(&expected, &product.stems[1][..END]);
        same(&product.mix[..END], &heard(&opened, Which::Live, 0, END));
    }
}

#[test]
fn a_muted_master_is_silent_from_the_first_sample_even_on_a_seek() {
    for from in [0, 1, 2] {
        let mut song = bass();
        let master = song.master.id;
        lane(&mut song, master, "muted", &[(from, 0.5)]);
        for engine in [Which::Live, Which::Reference] {
            let wet = heard(&song, engine, from, 12_000);
            assert!(wet.iter().flatten().all(|&s| s == 0.0));
        }
    }
}

#[test]
fn the_master_can_move_without_moving_a_stem() {
    let mut song = bass();
    let master = song.master.id;
    lane(&mut song, master, "pan", &[(1, 1.0)]);
    lane(&mut song, master, "volume", &[(2, -60.0)]);
    let heard = heard(&bass(), Which::Reference, 0, END);
    let printed = export(
        &song.song(RATE).unwrap(),
        build(&song, RATE).unwrap().rig,
        beat(4),
    )
    .unwrap();
    same(&fades(&heard, Q, 2 * Q), &printed.mix[..END]);
    same(&heard, &printed.stems[0][..END]);
}

#[test]
fn a_turn_is_captured_once_and_plays_back_on_all_three_paths() {
    let mut song = routed();
    let id = song.tracks[0].id;
    lane(&mut song, id, "pan", &[]);
    lane(&mut song, id, "muted", &[]);
    let mut player = session(&song, Which::Live, 0);
    let latency = player.latency().get() as usize;
    assert_eq!(latency, 6_144);
    play(&mut player, Q, 127);
    assert_eq!(
        player.turn(0, -1.0, Quantize::Off).unwrap().position,
        beat(1)
    );
    play(&mut player, Q, 251);
    assert_eq!(
        player.turn(1, 1.0, Quantize::Off).unwrap().position,
        beat(2)
    );
    play(&mut player, Q + latency, 503);
    let heard = player.heard();
    let take = player.capture(beat(3)).unwrap();
    let saved = song
        .try_with_recorded(&take, &std::collections::HashMap::new())
        .unwrap();
    let opened = Project::from_text(&saved.to_text()).unwrap();
    assert_eq!(opened.controls.len(), 2);
    assert_eq!(opened.controls[0].steps[0].at, beat(1));
    assert_eq!(opened.controls[1].steps[0].at, beat(2));
    let out = export(
        &opened.song(RATE).unwrap(),
        build(&opened, RATE).unwrap().rig,
        beat(3),
    )
    .unwrap();
    same(&heard[latency..], &out.mix[..END]);
    assert!(out.mix[..Q].iter().any(|p| p[0].abs() > 0.1));
    assert!(
        out.mix[2 * Q + 241..END]
            .iter()
            .flatten()
            .all(|&s| s == 0.0)
    );
}

fn live(song: &Project) -> (Player, Stage) {
    let rig = build(song, RATE).expect("a rig").rig;
    let score = song.song(RATE).expect("a score");
    let setup = Setup {
        ahead: RATE / 20,
        warm_up: Some(RATE * 10),
        ..Setup::default()
    };
    Player::live(score, rig, setup).expect("a player")
}

fn blocks((musician, stage): &mut (Player, Stage), n: usize) -> Vec<Frame> {
    let mut frames = vec![[0.0; 2]; n * 480];
    for out in frames.chunks_mut(480) {
        musician.keep_up().expect("room for all changes");
        stage.play(out);
    }
    frames
}

#[test]
fn a_hand_on_pan_leaves_the_automated_volume_alone() {
    let mut song = bass();
    let track = song.tracks[0].id;
    lane(&mut song, track, "volume", &[(1, -60.0)]);
    let mut playing = live(&song);
    let mut out = blocks(&mut playing, 25);
    for pan in [1.0, 0.4, -1.0] {
        song.tracks[0].mix.pan = pan;
        playing.0.set_bases(&Bases::of(&song));
    }
    out.extend(blocks(&mut playing, 75));
    let dry = heard(&bass(), Which::Reference, 0, 2 * Q);
    // The physical output adds the mix to an initially silent bus.
    // Include the addition even where the gain gives negative zero.
    let wanted = fades(&dry, Q, Q / 2)
        .into_iter()
        .map(|p| p.map(|s| 0.0 + s))
        .collect::<Vec<_>>();
    same(&wanted, &out);
    assert_eq!(playing.0.health(), engine::Health::default());
}

#[test]
fn changing_the_delay_of_one_return_does_not_move_a_pan_point() {
    let mut song = routed();
    let track = song.tracks[0].id;
    lane(&mut song, track, "pan", &[(1, 1.0), (2, -1.0)]);
    let mut playing = live(&song);
    let mut out = blocks(&mut playing, 25);
    song.tracks[1].devices[0] = delay(700);
    playing.0.change(build(&song, RATE).unwrap().rig).unwrap();
    out.extend(blocks(&mut playing, 125));
    assert!(playing.0.changed_at().is_some());
    assert!(!playing.0.is_changing());
    let expected = heard(&song, Which::Reference, 0, END);
    same(&expected[..END - 6_144], &out[6_144..]);
    assert_eq!(playing.0.health(), engine::Health::default());
}

#[test]
fn a_mute_opens_from_silence_when_the_loop_returns() {
    let mut song = bass();
    let master = song.master.id;
    let looping = timing::Loop::new(beat(0), beat(2));
    let phrase = |project: &Project, engine| {
        let setup = Setup {
            engine,
            looping,
            ..Setup::default()
        };
        let score = project.song(RATE).expect("a score");
        let rig = build(project, RATE).expect("a rig").rig;
        let mut player = Session::new(score, rig, setup).expect("it fits");
        play(&mut player, END, 511);
        player.heard()
    };
    let dry = phrase(&song, Which::Reference);
    lane(&mut song, master, "muted", &[(1, 1.0)]);
    let mut expected = fades(&dry, Q, Q);
    let mut gain = 0.0_f32;
    for i in Q * 2..END {
        gain = (gain + 1.0 / 240.0).min(1.0);
        expected[i] = dry[i].map(|s| s * gain);
    }
    assert!(expected[Q * 2 + 100][0].abs() > 0.0);
    for engine in [Which::Live, Which::Reference] {
        same(&expected, &phrase(&song, engine));
    }
}

#[test]
fn the_product_of_two_faders_moves_at_one_unit_per_five_milliseconds() {
    // 10^(-6/20) rounded to single precision, once per fader.
    const SIX_DOWN: f32 = 0.501_187_2;
    let mut song = bass();
    song.tracks.push(Track::default());
    let id = song.tracks[0].id;
    let share = send(&mut song, 1, false);
    for part in [id, share] {
        lane(&mut song, part, "volume", &[(1, -6.0)]);
    }
    let raw = heard(&bass(), Which::Reference, 0, END);
    let mut expected = raw.clone();
    let mut gain = 1.0_f32;
    for i in Q..END {
        gain = (gain - 1.0 / 240.0).max(SIX_DOWN * SIX_DOWN);
        expected[i] = raw[i].map(|s| s * gain);
    }
    let out = export(
        &song.song(RATE).unwrap(),
        build(&song, RATE).unwrap().rig,
        beat(4),
    )
    .unwrap();
    same(&expected, &out.stems[1][..END]);
    same(&out.mix[..END], &heard(&song, Which::Live, 0, END));
}

#[test]
fn removing_a_send_closes_it_even_with_a_turn_on_the_way() {
    let mut song = bass();
    song.tracks.push(Track::default());
    song.tracks[1].mix.soloed = true;
    let first = send(&mut song, 1, false);
    send(&mut song, 1, true);
    song.tracks[0].sends[1].volume = -60.0;
    lane(&mut song, first, "volume", &[(0, -60.0), (1, 0.0)]);
    let mut player = live(&song);
    // Two blocks before the point, inside the five that were planned.
    let silent = |frames: &[Frame]| frames.iter().flatten().all(|&s| s == 0.0);
    assert!(silent(&blocks(&mut player, 48)));
    song.tracks[0].sends.remove(0);
    song.controls.clear();
    player.0.set_bases(&Bases::of(&song));
    assert!(silent(&blocks(&mut player, 6)));

    // The next send still controls the same port in the old rig.
    song.tracks[0].sends[0].volume = 0.0;
    player.0.set_bases(&Bases::of(&song));
    let opened = blocks(&mut player, 6);
    let raw = heard(&bass(), Which::Reference, 0, 60 * 480);
    assert!(!silent(&opened[480..]));
    same(&raw[55 * 480..], &opened[480..]);
    assert_eq!(player.0.health(), engine::Health::default());
}

#[test]
fn all_the_lanes_on_one_strip_can_move_together() {
    let mut song = bass();
    song.tracks.push(Track::default());
    song.tracks[1].mix.soloed = true;
    for _ in 0..128 {
        let share = send(&mut song, 1, false);
        lane(&mut song, share, "volume", &[(0, -55.0), (1, -47.0)]);
        song.controls.last_mut().unwrap().steps[0].line = true;
    }
    let mut player = live(&song);
    let out = blocks(&mut player, 55);
    assert!(out.iter().any(|p| p[0].abs() > 0.01));
    let reference = heard(&song, Which::Reference, 0, out.len());
    same(&reference, &out);
    assert_eq!(player.0.health(), engine::Health::default());
    let id = song.tracks[0].id;
    lane(&mut song, id, "pan", &[(0, 0.25)]);
    let Err(problem) = build(&song, RATE) else {
        panic!("a 129th lane should be refused");
    };
    assert_eq!(problem.reason, "too many controls turn one strip");
}

#[test]
fn a_later_turn_cannot_move_a_mute_below_half_on_an_earlier_frame() {
    let mut song = bass();
    let track = song.tracks[0].id;
    lane(&mut song, track, "muted", &[(0, 0.0), (2, 1.0)]);
    song.controls[0].steps[0].line = true;
    for engine in [Which::Live, Which::Reference] {
        let mut player = session(&song, engine, 0);
        play(&mut player, 24_542, 256);
        let turn = player.turn(0, 0.9, Quantize::Off).unwrap();
        assert_eq!(turn.position, Quarters::new(24_542, 24_000).unwrap());
        play(&mut player, END - 24_542, 256);
        let take = player.capture(beat(3)).unwrap();
        let saved = song
            .try_with_recorded(&take, &std::collections::HashMap::new())
            .unwrap();
        let opened = Project::from_text(&saved.to_text()).unwrap();
        let printed = export(
            &opened.song(RATE).unwrap(),
            build(&opened, RATE).unwrap().rig,
            beat(3),
        )
        .unwrap();
        let live = player.heard();
        assert!(live[Q - 128..Q].iter().any(|s| s[0].abs() > 0.01));
        assert!(live[Q + 240..END].iter().all(|p| p[0] == 0.0));
        same(&live[..END], &printed.mix[..END]);
    }
}

#[test]
fn a_hand_landing_beyond_the_lookahead_cannot_delay_a_mute() {
    let mut song = bass();
    let track = song.tracks[0].id;
    lane(&mut song, track, "muted", &[(0, 0.0), (2, 1.0)]);
    song.controls[0].steps[0].line = true;
    let (mut player, mut stage) = live(&song);
    let mut out = vec![[0.0; 2]; END];
    for (i, block) in out.chunks_mut(256).enumerate() {
        player.keep_up().unwrap();
        if i == 94 {
            let turn = player.turn(0, 0.9, Quantize::Off).unwrap();
            assert_eq!(turn.position, Quarters::new(26_464, 24_000).unwrap());
        }
        stage.play(block);
    }
    let captured = player.capture(beat(3)).unwrap();
    let saved = song
        .try_with_recorded(&captured, &std::collections::HashMap::new())
        .unwrap();
    let reopened = Project::from_text(&saved.to_text()).unwrap();
    let printed = export(
        &reopened.song(RATE).unwrap(),
        build(&reopened, RATE).unwrap().rig,
        beat(3),
    )
    .unwrap();
    assert!(out[Q - 128..Q].iter().any(|s| s[0].abs() > 0.01));
    assert!(out[Q + 240..END].iter().all(|p| p[0] == 0.0));
    let summed: Vec<_> = printed.mix[..END]
        .iter()
        .map(|p| p.map(|v| 0.0 + v))
        .collect();
    same(&out, &summed);
}
