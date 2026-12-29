//! The room sings along with the song. Its voice must come back on the same frames.

use super::{
    BEAT, Command, Folder, Frame, RIGHT, Studio, VOCALS, passes, read,
    takes::{capture_by, ids, kept, killed, run},
    until, wrong,
};

fn nudge(studio: &mut Studio, microseconds: i64) {
    studio.act(Command::Nudge {
        track: VOCALS,
        microseconds,
    });
    assert_eq!(studio.problem(), None);
}

fn voice(studio: &mut Studio, folder: &Folder) -> Vec<Frame> {
    until(studio, |studio| studio.reads() == 0);
    studio.act(Command::Export(folder.0.clone()));
    until(studio, |studio| studio.exporting().is_none());
    assert_eq!(studio.problem(), None);
    let made = studio.exported().expect("the stems are ready");
    read(&made.join("2 Vocals.wav"))
}

#[test]
fn a_voice_on_a_nudged_track_comes_back_when_it_was_sung() {
    for (microseconds, before, after) in [(10_000, 0, -480), (-10_000, 480, 480)] {
        let folder = Folder::new("nudged");
        let (mut studio, room) = kept(&folder);
        nudge(&mut studio, microseconds);
        run(&mut studio, &room, &folder, 0);
        capture_by(&mut studio, Command::Capture);
        let heard = voice(&mut studio, &folder);
        // All stems begin early together if one track is early.
        let sung = 480_usize..4 * BEAT;
        assert_eq!(
            wrong(&heard, before + sung.start, sung.clone()),
            RIGHT,
            "{microseconds}"
        );
        nudge(&mut studio, 0);
        let moved = voice(&mut studio, &folder);
        assert_eq!(
            wrong(&moved, sung.start.checked_add_signed(after).unwrap(), sung),
            RIGHT
        );
    }
}

#[test]
fn each_nudged_pass_keeps_its_own_voice_after_recovery() {
    for (microseconds, before) in [(10_000, 0), (-10_000, 480)] {
        let folder = Folder::new("nudged-passes");
        let (mut studio, room) = kept(&folder);
        nudge(&mut studio, microseconds);
        let first = passes::loop_along(&mut studio, &room, &folder);
        assert!(studio.settle());
        let (mut next, _room) = killed(studio, &folder, "next");
        let take = ids(&next)[0];
        let sung = passes::voice();
        for (pass, start) in [(1, 8), (2, 12)] {
            capture_by(&mut next, Command::CapturePass { take, pass });
            let heard = voice(&mut next, &folder);
            // Compare the whole interval common to both placements.
            // At the edges the track has already returned or has yet to return.
            let expected = first + start * BEAT;
            let actual = before + 4 * BEAT;
            let different = (480..4 * BEAT - 480).find(|&i| {
                heard[actual + i].map(f32::to_bits) != sung[expected + i].map(f32::to_bits)
            });
            assert_eq!(different, None, "{microseconds}, pass {pass}");
            next.act(Command::Undo);
        }
    }
}

#[test]
fn both_engines_play_a_reopened_voice_on_the_frames_that_were_sung() {
    use headless::{Session, Setup, Which, build_for};
    use studio::Rehearsal;

    let rate = Rehearsal::SAMPLE_RATE;
    for (microseconds, starts) in [(10_000, 480), (-10_000, 0)] {
        let folder = Folder::new("nudged-reopen");
        let (mut studio, room) = kept(&folder);
        nudge(&mut studio, microseconds);
        run(&mut studio, &room, &folder, 0);
        capture_by(&mut studio, Command::Capture);
        let path = folder.at("Voice.song");
        studio.act(Command::SaveAs(path.clone()));
        until(&mut studio, |s| s.path() == Some(&path) && !s.is_unsaved());
        let mut project = project::open(&path).unwrap().project;
        project.tracks[super::SONG].mix.muted = true;
        let song = project.song(rate).unwrap();
        let sounds: Vec<_> = project
            .sounds
            .iter()
            .map(|file| {
                let frames = read(&folder.at("Sounds").join(&file.file));
                (file.id.get(), sound::Sound::new(rate, frames))
            })
            .collect();
        let find = |id| {
            sounds
                .iter()
                .find(|(key, _)| *key == id)
                .map(|(_, file)| file.clone())
        };
        for engine in [Which::Live, Which::Reference] {
            for block in [32, 64, 128, 256, 512, 1_024] {
                let rig = build_for(&project, rate, None, (&|_, _| None, &find))
                    .unwrap()
                    .rig;
                let setup = Setup {
                    engine,
                    ..Setup::default()
                };
                let mut session = Session::new(song.clone(), rig, setup).unwrap();
                let wait = session.wait().get() as usize;
                let mut rendered = 0;
                while rendered < wait + 4 * BEAT {
                    session.render(block).unwrap();
                    rendered += block as usize;
                }
                // The original song fades in over the first 64 frames.
                let first = starts.max(64);
                let heard = session.heard();
                assert_eq!(
                    wrong(&heard, wait + first, first..4 * BEAT),
                    RIGHT,
                    "{microseconds} microseconds, {engine:?}, {block}"
                );
            }
        }
    }
}

/// More than the two seconds of extra audio normally kept around a cut.
#[test]
fn even_a_long_nudge_keeps_the_voice_before_beat_zero_in_the_file() {
    let folder = Folder::new("nudged-lead");
    let (mut studio, room) = kept(&folder);
    nudge(&mut studio, 2_100_000);
    run(&mut studio, &room, &folder, 0);
    capture_by(&mut studio, Command::Capture);
    let (_, _, from, _) = super::vocals(&studio);
    let start = from.checked_sub(100_800).expect("the whole lead-in");
    let file = read(&folder.files("vault", "wav")[0]);
    assert_eq!(wrong(&file, start + 64, 64..4 * BEAT), RIGHT);
}
