//! Tracks that are nudged, exports, and songs that start part way.

use engine::{Frame, Inputs, Now, Outputs, Processor};
use headless::{Quantize, Session, SessionError, Setup, Which, export, jam};
use model::{NoteEvent, Placement, Song, Step};
use timing::{Loop, NodeId, Occurrence, Quarters};

use crate::{
    BAR, BASS, KICK, LEAD, OVERSAMPLING, RATE, drop_scene, first_sound, is_loud, mono, perform, q,
    render_to, song,
};

/// The bass on its own, with the kick track empty.
pub(crate) fn bass_only() -> Song {
    let song = song(RATE, 120, true);
    let tracks = vec![vec![], song.track(BASS).to_vec()];
    Song::new(song.tempo(), song.clips().to_vec(), tracks).expect("valid")
}

pub(crate) fn heard(song: Song, nudges: [i32; 2], frames: i64) -> Vec<Frame> {
    let mut session = Session::new(song, jam(nudges), Setup::default()).expect("it fits");
    render_to(&mut session, frames, 512);
    session.heard()
}

#[test]
fn a_track_nudged_late_is_the_same_sound_later_gate_and_all() {
    let plain = heard(bass_only(), [0, 0], 2 * BAR);
    let late = heard(bass_only(), [0, 1_440], 2 * BAR);
    assert!(
        late[1_440..] == plain[..plain.len() - 1_440],
        "it moved by 30 ms and nothing else"
    );
    assert!(late[..1_440].iter().all(|&frame| !is_loud(frame)));
}

#[test]
fn a_track_nudged_early_moves_against_the_others() {
    let kick_only = || {
        let song = song(RATE, 120, true);
        let tracks = vec![song.track(KICK).to_vec(), vec![]];
        Song::new(song.tempo(), song.clips().to_vec(), tracks).expect("valid")
    };
    // The song waits 480 frames, so that the bass has somewhere to go.
    let plain = heard(kick_only(), [0, 0], BAR);
    let waited = heard(kick_only(), [0, -480], BAR);
    assert!(waited[480..] == plain[..plain.len() - 480]);
    assert!(heard(bass_only(), [0, -480], BAR) == heard(bass_only(), [0, 0], BAR));
}

#[test]
fn an_early_track_has_less_time_to_follow_a_launch() {
    let landed = |next: i64| {
        let mut session =
            Session::new(song(RATE, 120, false), jam([0, -480]), Setup::default()).unwrap();
        render_to(&mut session, next, 500);
        let launch = session.launch(&drop_scene(), Quantize::Bar).unwrap();
        (launch.position, launch.held_by, launch.frame.get())
    };
    // With 480 frames of run-up, song frame f is played at f + 480, and the
    // bass plays it 480 earlier than that.
    assert_eq!(landed(BAR), (q(4, 1), None, BAR + 480 + LEAD));
    assert_eq!(landed(BAR + 1), (q(8, 1), Some(BASS), 2 * BAR + 480 + LEAD));
}

#[test]
fn a_nudged_performance_replays_to_the_same_samples() {
    for nudges in [[0, 1_440], [-700, 300], [-240, -960]] {
        let mut live = Session::new(song(RATE, 120, true), jam(nudges), Setup::default()).unwrap();
        perform(&mut live, 480);
        let take = live.capture(q(24, 1)).unwrap();
        let mut replay = Session::new(take, jam(nudges), Setup::default()).unwrap();
        render_to(&mut replay, 6 * BAR, 1_024);
        assert!(live.heard() == replay.heard(), "nudged by {nudges:?}");
    }
}

#[test]
fn an_export_is_what_was_heard_without_the_wait() {
    let exported = export(&song(RATE, 120, true), jam([0, 0]), q(12, 1)).unwrap();
    let live = heard(song(RATE, 120, true), [0, 0], 4 * BAR);
    let (bars, lead) = (
        usize::try_from(3 * BAR).unwrap(),
        usize::try_from(LEAD).unwrap(),
    );
    assert_eq!(first_sound(&exported.mix), 0, "beat 1 is the first sample");
    assert!(exported.mix[..bars] == live[lead..lead + bars]);
    assert_eq!(exported.run_up, 0);
}

#[test]
fn stems_add_up_to_what_went_into_the_master() {
    for nudges in [[0, 0], [-480, 300]] {
        let exported = export(&song(RATE, 120, true), jam(nudges), q(16, 1)).unwrap();
        let [kick, bass] = &exported.stems[..] else {
            panic!("one stem for each track")
        };
        assert_eq!([kick.len(), bass.len()], [exported.mix.len(); 2]);
        let sum = bass
            .iter()
            .zip(kick)
            .map(|(bass, kick)| [0, 1].map(|side| libm::tanhf(bass[side] + kick[side])));
        assert!(sum.eq(exported.mix.iter().copied()), "nudged by {nudges:?}");
    }
}

#[test]
fn a_stem_keeps_what_the_other_tracks_do_to_it() {
    let together = export(&song(RATE, 120, true), jam([0, 0]), q(8, 1)).unwrap();
    let alone = export(&bass_only(), jam([0, 0]), q(8, 1)).unwrap();
    let loudness = |stem| mono(stem).iter().map(|sample| sample * sample).sum::<f32>();
    let (ducked, free) = (
        loudness(&together.stems[BASS]),
        loudness(&alone.stems[BASS]),
    );
    assert!(
        ducked < free * 0.9,
        "the kick still ducks the bass: {ducked} against {free}"
    );
}

#[test]
fn an_export_lets_the_last_sound_ring_out_and_then_ends() {
    // The last kick is struck a sixteenth before the end.
    let exported = export(&song(RATE, 120, true), jam([0, 0]), q(11, 4)).unwrap();
    let end = 11 * 6_000;
    let tail = &mono(&exported.mix)[end..];
    assert!(
        tail.len() > 10_000 && tail.len() < 96_000,
        "{} frames",
        tail.len()
    );
    assert!(tail[..1_000].iter().any(|sample| sample.abs() > 0.1));
    assert!(
        tail[tail.len() - 100..]
            .iter()
            .all(|sample| sample.abs() < 0.001)
    );
    assert!(!exported.rings_on);
}

#[test]
fn an_export_of_silence_is_as_long_as_was_asked_for() {
    let exported = export(&song(RATE, 120, false), jam([0, 0]), q(4, 1)).unwrap();
    assert_eq!(exported.mix, vec![[0.0; 2]; usize::try_from(BAR).unwrap()]);
}

#[test]
fn an_early_track_keeps_its_first_note_in_the_export() {
    let exported = export(&song(RATE, 120, true), jam([-480, 0]), q(4, 1)).unwrap();
    assert_eq!(exported.run_up, 480, "beat 1 of the song is this far in");
    assert_eq!(first_sound(&exported.stems[KICK]), 0);
    assert!(first_sound(&exported.stems[BASS]) >= 480);
}

/// Clicks on certain frames, whatever it is told to play.
struct Clicks(fn(i64) -> bool);

impl Processor for Clicks {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for (frame, out) in (now.occurrence.get()..).zip(outputs.audio(0)) {
            *out = [if (self.0)(frame) { 0.5 } else { 0.0 }; 2];
        }
    }
}

fn export_clicks(clicks: fn(i64) -> bool) -> headless::Export {
    let mut rig = jam([0, 0]);
    rig.devices[KICK] = Box::new(Clicks(clicks));
    export(&song(8_000, 120, false), rig, q(1, 1)).expect("it fits")
}

#[test]
fn an_echo_with_a_gap_is_not_cut_off() {
    let exported = export_clicks(|frame| frame == 0 || frame == 19_500);
    assert_eq!((exported.mix.len(), exported.rings_on), (19_501, false));
    // Something that stays away for longer than two seconds has ended.
    let ended = export_clicks(|frame| frame == 0 || frame == 60_000);
    assert_eq!((ended.mix.len(), ended.rings_on), (4_000, false));
}

#[test]
fn an_echo_gets_exactly_two_seconds_even_when_its_stem_is_ahead_of_the_mix() {
    // The song lasts 4,000 frames and two seconds are 16,000 more. The kick
    // stem has already written another 31 frames when the mix gets there.
    let before = export_clicks(|frame| frame == 19_999);
    assert_eq!((before.mix.len(), before.rings_on), (20_000, false));
    let after = export_clicks(|frame| frame == 20_000);
    assert_eq!((after.mix.len(), after.rings_on), (4_000, false));
    assert_eq!(after.stems[KICK].len(), 4_000);
}

#[test]
fn a_tail_cannot_reach_past_thirty_seconds_on_any_output() {
    let exported = export_clicks(|_| true);
    assert!(exported.rings_on);
    assert_eq!(exported.mix.len(), 244_000);
    for stem in exported.stems {
        assert_eq!(stem.len(), 244_000);
    }
}

#[test]
fn a_sound_that_never_ends_is_cut_and_says_so() {
    let exported = export_clicks(|frame| frame % 1_000 == 0);
    assert!(exported.rings_on);
    let seconds = exported.mix.len() / 8_000;
    assert!((30..32).contains(&seconds), "{seconds} seconds");
}

/// Nothing plays before beat 17, so nothing of it can be left over either.
/// Puts out nonsense from one frame of the song on, whatever it waits for.
struct Breaks(i64);

impl Processor for Breaks {
    fn process(&mut self, now: &Now, _: &Inputs<'_>, outputs: &mut Outputs<'_>) {
        for (frame, out) in (now.occurrence.get()..).zip(outputs.audio(0)) {
            if frame >= self.0 {
                *out = [f32::NAN; 2];
            }
        }
    }
}

#[test]
fn an_export_says_which_device_failed_and_where_in_the_song() {
    // The last device of the bass. It hears everything 128 ms late.
    let ducker = NodeId::new(6);
    for early in [0, 480] {
        let mut rig = jam([-early, 0]);
        // An early track has everything else begin that much later.
        rig.devices[ducker.index()] = Box::new(Breaks(60_000 + i64::from(early)));
        let failed = export(&song(RATE, 120, true), rig, q(4, 1)).unwrap_err();
        let SessionError::Failed { node, at } = failed else {
            panic!("{failed}")
        };
        assert_eq!(node, ducker);
        // A beat has 24,000 frames, and a block that fails has 1,024 at most.
        let earliest = q(60_000 - 1_024, 24_000);
        assert!(earliest < at && at <= q(60_000, 24_000), "{at:?}");
    }
}

#[test]
fn a_song_started_part_way_is_the_rest_of_it_sample_for_sample() {
    let later = |tempo| {
        let song = song(RATE, tempo, true);
        let placed = |track| {
            let placed: Placement = song.track(track)[0];
            vec![Placement {
                at: q(17, 1),
                ..placed
            }]
        };
        let tracks = vec![placed(0), placed(1)];
        let song = Song::new(song.tempo(), song.clips().to_vec(), tracks).unwrap();
        song.with_controls(vec![vec![]]).unwrap()
    };
    let heard = |engine, nudges, from, frames| {
        let setup = Setup {
            engine,
            from,
            ..Setup::default()
        };
        let mut session = Session::new(later(174), jam(nudges), setup).unwrap();
        render_to(&mut session, frames, 1_000);
        session.heard()
    };
    for (engine, nudges, from) in [
        (Which::Live, [0, 0], q(17, 1)),
        (Which::Live, [-700, 300], q(17, 1)),
        (Which::Reference, [-700, 300], q(50, 3)),
    ] {
        let start = later(174).tempo().frame_at(from).unwrap().get();
        let whole = heard(engine, nudges, Quarters::ZERO, start + BAR);
        let part = heard(engine, nudges, from, start + BAR);
        assert!(first_sound(&part) < 30_000);
        let start = usize::try_from(start).unwrap();
        assert!(part == whole[start..], "{engine:?} from {from:?}");
    }
}

#[test]
fn a_song_started_part_way_is_already_what_it_would_be_there() {
    let on = Step::new(q(8, 1), 1.0);
    let song = song(RATE, 120, true).with_controls(vec![vec![on]]).unwrap();
    let setup = Setup {
        from: q(18, 1),
        ..Setup::default()
    };
    let mut session = Session::new(song, jam([0, 0]), setup).unwrap();
    assert_eq!(session.next().get(), 18 * 24_000);
    render_to(&mut session, 20 * 24_000, 1_000);
    // A note that started half a beat before, and one that comes half a beat
    // after.
    let at = |beats: i64| Occurrence::new(beats * 12_000);
    let bass = &session.played(BASS)[..2];
    let note = [(at(36), NoteEvent::on(32)), (at(39), NoteEvent::off(32))];
    assert_eq!(bass, note);
    assert_eq!(session.played(KICK)[0], (at(37), NoteEvent::on(36)));
    assert_eq!(session.performance().sent(OVERSAMPLING), Some(1.0));
}

#[test]
fn a_song_started_behind_its_loop_never_comes_back_to_it() {
    let landed = |from: i64| {
        let setup = Setup {
            from: q(from, 1),
            looping: Loop::new(q(4, 1), q(10, 1)),
            ..Setup::default()
        };
        let mut session = Session::new(song(RATE, 120, true), jam([0, 0]), setup).unwrap();
        render_to(&mut session, 13 * 24_000 + 1, 1_000);
        let launched = session.launch(&drop_scene(), Quantize::Bar);
        launched.unwrap().position
    };
    // The bar after beat 13 is at 14 when beats 4 to 10 repeat.
    assert_eq!(
        [0, 5, 9, 10, 12].map(landed),
        [14, 14, 14, 16, 16].map(|beat| q(beat, 1))
    );
}
