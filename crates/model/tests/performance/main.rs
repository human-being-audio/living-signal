mod controls;
mod edits;
mod hands;
mod loops;
mod recorded;

use model::{
    Action, Clip, ClipId, NoteEvent, Performance, Placement, Scene, SceneError, Song, Source,
};
use timing::{Loop, Occurrence, ProjectFrame, Quarters, Tempo, TempoMap};

/// One tempo, at so many frames a second.
fn steady(sample_rate: u32, beats_per_minute: u32) -> TempoMap {
    let tempo = Tempo::new(sample_rate, beats_per_minute, 1).expect("a real tempo");
    TempoMap::steady(tempo).expect("a playable tempo")
}

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn clip(length: Quarters, notes: &[(Quarters, Quarters, u8)]) -> Clip {
    let note = |&(at, length, key)| model::Note {
        at,
        length,
        key,
        ..model::Note::default()
    };
    Clip::new(length, notes.iter().map(note).collect()).expect("a valid clip")
}

fn placed(clip: u32, at: i64, length: i64) -> Placement {
    let clip = ClipId::new(clip);
    Placement {
        rolls: timing::Rolls::default(),
        clip,
        at: q(at, 1),
        length: q(length, 1),
        offset: Quarters::ZERO,
    }
}

const KICK: u32 = 0;
const BASS: u32 = 1;
const LONG: u32 = 2;

/// 120 BPM at 100 frames a second, so a quarter note is 50 frames.
fn song(tracks: Vec<Vec<Placement>>) -> Song {
    let clips = vec![
        clip(q(1, 1), &[(q(0, 1), q(1, 4), 36)]),
        clip(q(2, 1), &[(q(0, 1), q(1, 2), 40), (q(3, 2), q(1, 2), 43)]),
        clip(q(8, 1), &[(q(1, 1), q(6, 1), 50)]),
    ];
    let tempo = steady(100, 120);
    Song::new(tempo, clips, tracks).expect("a valid song")
}

fn launch(clip: u32) -> Action {
    Action::Launch(ClipId::new(clip))
}

type Events = Vec<(Occurrence, NoteEvent)>;

fn play_all(performance: &mut Performance, song: &Song, end: i64) -> Vec<Events> {
    let end = Occurrence::new(end);
    let play = |track| performance.play(song, track, end).expect("it fits").notes;
    (0..song.track_count()).map(play).collect()
}

/// Everything one track plays before `end`, as (frame, on, key).
fn played(
    performance: &mut Performance,
    song: &Song,
    track: usize,
    end: i64,
) -> Vec<(i64, bool, u8)> {
    let tracks = play_all(performance, song, end);
    let events = tracks[track].iter().map(|&(frame, event)| match event {
        NoteEvent::On { key, .. } => (frame.get(), true, key),
        NoteEvent::Off { key, .. } => (frame.get(), false, key),
    });
    events.collect()
}

#[test]
fn the_arrangement_plays_until_something_is_launched() {
    let song = song(vec![vec![placed(KICK, 0, 2)]]);
    let mut performance = Performance::new(&song);
    let kicks = [
        (0, true, 36),
        (13, false, 36),
        (50, true, 36),
        (63, false, 36),
    ];
    assert_eq!(played(&mut performance, &song, 0, 400), kicks);
}

#[test]
fn after_many_launches_the_last_release_still_lands_on_the_block_edge() {
    let song = song(vec![vec![placed(KICK, 0, 256)]]);
    let mut performance = Performance::new(&song);
    for beat in 1..=199 {
        let action = if beat % 2 == 0 {
            Action::BackToArrangement
        } else {
            launch(BASS)
        };
        performance
            .commit(&song, &Scene(vec![action]), q(beat, 1))
            .unwrap();
    }
    // The return at beat 199¼ cuts the bass short on frame 9,963,
    // exactly where one block hands off to the next.
    let back = Scene(vec![Action::BackToArrangement]);
    performance.commit(&song, &back, q(797, 4)).unwrap();
    let _past = played(&mut performance, &song, 0, 9_950);
    assert_eq!(
        played(&mut performance, &song, 0, 9_963),
        [(9_950, true, 40)]
    );
    assert_eq!(
        played(&mut performance, &song, 0, 10_001),
        [(9_963, false, 40), (10_000, true, 36)]
    );
}

#[test]
fn a_launch_releases_the_old_note_before_it_plays_the_new_one() {
    let song = song(vec![vec![placed(LONG, 0, 8)]]);
    let mut performance = Performance::new(&song);
    performance
        .commit(&song, &Scene(vec![launch(LONG)]), q(4, 1))
        .unwrap();
    // The first note sounds from beat 1 and would last until beat 7.
    let events = [(50, true, 50), (200, false, 50), (250, true, 50)];
    assert_eq!(played(&mut performance, &song, 0, 300), events);
}

#[test]
fn launching_the_same_key_again_restarts_it() {
    let song = song(vec![vec![]]);
    let mut performance = Performance::new(&song);
    performance
        .commit(&song, &Scene(vec![launch(BASS)]), q(0, 1))
        .unwrap();
    assert_eq!(played(&mut performance, &song, 0, 10), [(0, true, 40)]);
    performance
        .commit(&song, &Scene(vec![launch(BASS)]), q(1, 4))
        .unwrap();
    assert_eq!(
        played(&mut performance, &song, 0, 20),
        [(13, false, 40), (13, true, 40)]
    );
}

#[test]
fn a_stop_silences_one_track_and_leaves_the_others_alone() {
    let tracks = vec![vec![placed(LONG, 0, 8)], vec![placed(KICK, 0, 4)]];
    let song = song(tracks);
    let mut performance = Performance::new(&song);
    performance
        .commit(&song, &Scene(vec![Action::Stop, Action::Leave]), q(2, 1))
        .unwrap();
    let mut alone = Performance::new(&song);
    let whole = play_all(&mut performance, &song, 400);
    let untouched = play_all(&mut alone, &song, 400);
    assert_eq!(whole[0].last().unwrap().0, Occurrence::new(100));
    assert_eq!(whole[1], untouched[1]);
}

#[test]
fn going_back_to_the_arrangement_joins_it_where_it_is_now() {
    let song = song(vec![vec![placed(LONG, 0, 8)]]);
    let mut performance = Performance::new(&song);
    performance
        .commit(&song, &Scene(vec![Action::Stop]), q(2, 1))
        .unwrap();
    performance
        .commit(&song, &Scene(vec![Action::BackToArrangement]), q(4, 1))
        .unwrap();
    // The long note is still under way at beat 4, so it comes back in.
    let events = [
        (50, true, 50),
        (100, false, 50),
        (200, true, 50),
        (350, false, 50),
    ];
    assert_eq!(played(&mut performance, &song, 0, 400), events);
}

#[test]
fn a_scene_that_cannot_be_played_whole_changes_nothing() {
    let song = song(vec![vec![placed(KICK, 0, 4)], vec![placed(BASS, 0, 4)]]);
    let mut performance = Performance::new(&song);
    let before = performance.clone();
    let missing = Scene(vec![launch(BASS), launch(9)]);
    let refused = performance.commit(&song, &missing, q(1, 1));
    assert_eq!(refused, Err(SceneError::MissingClip { track: 1 }));
    let short = performance.commit(&song, &Scene(vec![launch(BASS)]), q(1, 1));
    assert_eq!(short, Err(SceneError::WrongTrackCount));
    assert_eq!(performance, before);
}

#[test]
fn a_scene_cannot_change_what_was_already_played() {
    let song = song(vec![vec![]]);
    let mut performance = Performance::new(&song);
    play_all(&mut performance, &song, 51);
    let scene = Scene(vec![launch(KICK)]);
    assert_eq!(
        performance.commit(&song, &scene, q(1, 1)),
        Err(SceneError::TooLate)
    );
    assert_eq!(performance.commit(&song, &scene, q(51, 50)), Ok(()));
}

#[test]
fn a_scene_that_changes_nothing_is_never_too_late() {
    let song = song(vec![vec![]]);
    let mut performance = Performance::new(&song);
    play_all(&mut performance, &song, 200);
    let before = performance.clone();
    assert_eq!(
        performance.commit(&song, &Scene(vec![Action::Leave]), q(1, 1)),
        Ok(())
    );
    assert_eq!(performance, before);
}

#[test]
fn a_newer_gesture_replaces_one_that_is_still_waiting() {
    let song = song(vec![vec![], vec![]]);
    let mut performance = Performance::new(&song);
    performance
        .commit(&song, &Scene(vec![launch(BASS), launch(BASS)]), q(4, 1))
        .unwrap();
    performance
        .commit(&song, &Scene(vec![launch(KICK), Action::Leave]), q(4, 1))
        .unwrap();
    let waiting = |track| {
        performance
            .queued(track)
            .map(|switch| (switch.at, switch.to))
    };
    let kick = Source::Launcher(ClipId::new(KICK));
    assert_eq!(waiting(0), Some((q(4, 1), kick)));
    assert_eq!(
        waiting(1),
        Some((q(4, 1), Source::Launcher(ClipId::new(BASS))))
    );
    play_all(&mut performance, &song, 200);
    assert_eq!(
        performance.playing(0),
        Source::Arrangement,
        "beat 4 is next, not now"
    );
    assert!(performance.queued(0).is_some());
    play_all(&mut performance, &song, 201);
    assert_eq!(performance.queued(0), None);
    assert_eq!(performance.playing(0), kick);
}

#[test]
fn an_untouched_track_is_captured_exactly_as_it_was() {
    let tracks = vec![vec![placed(KICK, 0, 3), placed(BASS, 5, 7)], vec![]];
    let song = song(tracks);
    let mut performance = Performance::new(&song);
    performance
        .commit(&song, &Scene(vec![Action::Leave, launch(BASS)]), q(2, 1))
        .unwrap();
    let captured = performance.capture(&song, q(6, 1)).unwrap();
    assert_eq!(captured.track(0), song.track(0));
    assert_eq!(captured.track(1), [placed(BASS, 2, 4)]);
    assert_eq!(
        song.track(1),
        [],
        "the original is still there to go back to"
    );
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
}

fn random_song(dice: &mut Dice) -> Song {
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
        for _ in 0..dice.below(5) {
            let clip = dice.below(4);
            let offset = Quarters::new(dice.below(2).into(), 8).expect("an eighth");
            at = at.plus(dice.eighths(9)).expect("small");
            let length = dice.eighths(40).plus(q(1, 8)).expect("small");
            placements.push(Placement {
                rolls: timing::Rolls::default(),
                clip: ClipId::new(clip),
                at,
                length,
                offset,
            });
            at = at.plus(length).expect("small");
        }
        placements
    });
    let tracks = tracks.collect();
    Song::new(steady(100, 174), clips, tracks).expect("valid")
}

/// Which keys of a repeating clip sound on one frame, straight from the
/// definition: some repeat of some note covers it.
fn covered(song: &Song, clip: ClipId, start: Quarters, frame: i64) -> Vec<u8> {
    let clip = song.clip(clip).expect("a real clip");
    let at = |position| song.tempo().frame_at(position).expect("small").get();
    let mut keys = vec![];
    for repeat in 0..400 {
        let base = start
            .plus(clip.length().times(repeat).expect("small"))
            .expect("small");
        if at(base) > frame {
            break;
        }
        for note in clip.notes() {
            let from = base.plus(note.at).expect("small");
            if (at(from)..at(from.plus(note.length).expect("small"))).contains(&frame) {
                keys.push(note.key);
            }
        }
    }
    keys.sort_unstable();
    keys
}

/// A change of the loop, and the frame it is for.
type Change = (i64, Option<Loop>);

/// How often the song has come back by each frame, and how much music it has
/// repeated by then. The playhead is moved a frame at a time.
fn passes(
    tempo: &TempoMap,
    first: Option<Loop>,
    changes: &[Change],
    frames: i64,
) -> Vec<(usize, Quarters)> {
    let (mut looping, mut pass, mut repeated) = (first, 0, Quarters::ZERO);
    let follow = |frame| {
        let beat = tempo.quarters_at(ProjectFrame::new(frame));
        while let Some(on) = looping.filter(|on| beat.minus(repeated).expect("small") >= on.end()) {
            let length = on.length().expect("small");
            (pass, repeated) = (pass + 1, repeated.plus(length).expect("small"));
        }
        for (_, next) in changes.iter().filter(|(from, _)| *from == frame) {
            looping = next.filter(|next| beat.minus(repeated).expect("small") < next.end());
        }
        (pass, repeated)
    };
    (0..frames).map(follow).collect()
}

/// Repeat something else, or nothing, from some frame on.
fn change_loop(
    performance: &mut Performance,
    changes: &mut Vec<Change>,
    dice: &mut Dice,
    from: i64,
) {
    let start = dice.eighths(60);
    let end = start
        .plus(q(2 + i64::from(dice.below(40)), 8))
        .expect("small");
    let looping = Loop::new(start, end).filter(|_| dice.below(3) > 0);
    performance
        .change_loop(Occurrence::new(from), looping)
        .expect("it is not too late");
    changes.retain(|&(frame, _)| frame < from);
    changes.push((from, looping));
}

/// What the Arrangement sounds on one frame, once this much has been repeated.
fn arranged(song: &Song, track: usize, repeated: Quarters, frame: i64) -> Vec<u8> {
    let at = |position| song.tempo().frame_at(position).expect("small").get();
    let shifted = |position: Quarters| at(position.plus(repeated).expect("small"));
    let here = song
        .track(track)
        .iter()
        .find(|p| (shifted(p.at)..shifted(p.at.plus(p.length).expect("small"))).contains(&frame));
    here.map_or(vec![], |p| {
        let start = p.at.minus(p.offset).and_then(|start| start.plus(repeated));
        covered(song, p.clip, start.expect("small"), frame)
    })
}

/// Follow note events frame by frame, insisting that they pair up.
fn sounding(events: &[(Occurrence, NoteEvent)], frames: i64) -> Vec<Vec<u8>> {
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
                    let held = keys.iter().position(|&k| k == key);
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

#[test]
fn random_performances_sound_like_their_definition_and_replay_without_the_launcher() {
    const FRAMES: i64 = 1_000;
    let (mut scenes, mut wraps) = (0, 0);
    for seed in 1..=300 {
        let mut dice = Dice(seed);
        let song = random_song(&mut dice);
        let looping = (seed % 2 == 0).then(|| {
            let start = dice.eighths(20);
            Loop::new(
                start,
                start.plus(q(2 + i64::from(dice.below(40)), 8)).unwrap(),
            )
            .unwrap()
        });
        let mut performance = Performance::new(&song);
        if let Some(looping) = looping {
            performance = performance.in_loop(looping).unwrap();
        }
        let mut heard = vec![vec![]; 3];
        let mut switches: Vec<Vec<(i64, Quarters, Source)>> = vec![vec![]; 3];
        let (mut frame, mut changes) = (0, vec![]);
        while frame < FRAMES {
            frame = (frame + 1 + i64::from(dice.below(90))).min(FRAMES);
            let events = play_all(&mut performance, &song, frame);
            heard
                .iter_mut()
                .zip(events)
                .for_each(|(all, new)| all.extend(new));
            if seed % 3 > 0 && dice.below(5) == 0 {
                let from = frame + i64::from(dice.below(90));
                change_loop(&mut performance, &mut changes, &mut dice, from);
            }
            if dice.below(2) == 0 {
                let mut action = || match dice.below(6) {
                    0 => Action::Stop,
                    1 => Action::BackToArrangement,
                    2 => Action::Leave,
                    _ => launch(dice.below(4)),
                };
                let scene = Scene(vec![action(), action(), action()]);
                // Some land at once and some wait, so newer ones replace older.
                let now = song.tempo().quarters_at(ProjectFrame::new(frame));
                let at = q(
                    now.whole_steps(q(1, 8)).unwrap() + 1 + i64::from(dice.below(9)),
                    8,
                );
                performance.commit(&song, &scene, at).unwrap();
                scenes += 1;
                let from = song.tempo().frame_at(at).unwrap().get();
                for (track, action) in scene.0.iter().enumerate() {
                    let to = match *action {
                        Action::Leave => continue,
                        Action::Stop => Source::Stopped,
                        Action::BackToArrangement => Source::Arrangement,
                        Action::Launch(clip) => Source::Launcher(clip),
                    };
                    switches[track].retain(|&(frame, ..)| frame < from);
                    switches[track].push((from, at, to));
                }
            }
        }
        let end = song.tempo().quarters_at(ProjectFrame::new(FRAMES));
        let captured = performance.capture(&song, end).unwrap();
        let replay = play_all(&mut Performance::new(&captured), &captured, FRAMES);
        let passes = passes(song.tempo(), looping, &changes, FRAMES);
        wraps += passes.last().map_or(0, |&(pass, _)| pass);
        for track in 0..3 {
            assert_eq!(
                heard[track], replay[track],
                "seed {seed}, track {track}: replay"
            );
            let heard = sounding(&heard[track], FRAMES);
            for ((frame, heard), &(_, repeated)) in (0..).zip(heard).zip(&passes) {
                let active = switches[track]
                    .iter()
                    .rev()
                    .find(|&&(from, ..)| from <= frame);
                let expected = match active {
                    None | Some((_, _, Source::Arrangement)) => {
                        arranged(&song, track, repeated, frame)
                    }
                    Some((_, _, Source::Stopped)) => vec![],
                    Some(&(_, at, Source::Launcher(clip))) => covered(&song, clip, at, frame),
                };
                assert_eq!(heard, expected, "seed {seed}, track {track}, frame {frame}");
            }
        }
    }
    assert!(scenes > 2_000, "only {scenes} scenes");
    assert!(wraps > 400, "only {wraps} times round");
}

#[test]
fn a_track_that_is_played_further_ahead_closes_earlier() {
    let song = song(vec![vec![], vec![]]);
    let mut performance = Performance::new(&song);
    performance.play(&song, 0, Occurrence::new(40)).unwrap();
    performance.play(&song, 1, Occurrence::new(51)).unwrap();
    assert_eq!(
        [0, 1].map(|track| performance.played_to(track).get()),
        [40, 51]
    );
    let both = Scene(vec![launch(KICK), launch(BASS)]);
    assert_eq!(
        performance.commit(&song, &both, q(1, 1)),
        Err(SceneError::TooLate)
    );
    let first = Scene(vec![launch(KICK), Action::Leave]);
    assert_eq!(performance.commit(&song, &first, q(1, 1)), Ok(()));
}
