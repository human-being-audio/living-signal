//! A sound that is on the disk looks the same as one in memory, a moment later.

use std::{
    fs,
    io::Cursor,
    path::PathBuf,
    time::{Duration, Instant},
};

use model::SoundWindow;
use project::{Id, Onto, Track};
use rune::Env;
use sound::{Frame, PAGE, Pages};
use studio::Command;

use super::{super::source::Source, *};

const RATE: u32 = 48_000;

/// Each hit is as loud as nothing around it, so a picture of the wrong place looks different.
fn hits(count: usize) -> Vec<Frame> {
    let mut state = 11_u32;
    let mut frame = |index: usize| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let [.., low, high] = state.to_le_bytes();
        let side = f32::from(u16::from_le_bytes([low, high])) / 65_536.0 - 0.5;
        let loud = if index % 1_511 < 300 { 1.0 } else { 0.1 };
        [side * loud, side * loud / 2.0]
    };
    (0..count).map(&mut frame).collect()
}

/// The same in memory and on the disk, whose pages come when somebody has them brought.
fn both(count: usize) -> (Sound, Sound, Pages) {
    let frames = hits(count);
    let pages = Pages::new(64 * PAGE * size_of::<Frame>());
    let open = |rate| {
        let file = sound::write(rate, &frames);
        let length = file.len() as u64;
        Sound::long(Box::new(Cursor::new(file)), length, rate, &pages).expect("a real file")
    };
    let long = open(RATE).with_original(open(96_000));
    let whole = Sound::new(RATE, frames.clone()).with_original(Sound::new(96_000, frames));
    (whole, long, pages)
}

fn window(first: i64, end: i64, reverse: bool, fade: i64) -> SoundWindow {
    SoundWindow {
        gain: model::ClipGain::UNITY,
        map_rate: None,
        original: None,
        first,
        end,
        reverse,
        fade_in: fade,
        fade_out: fade,
    }
}

/// The same part of the original, at half its speed.
fn slowed(first: u64, end: u64, reverse: bool) -> SoundWindow {
    let frames = i64::try_from(end - first).expect("it is short");
    let original = model::OriginalFrames {
        first,
        end,
        rate: 96_000,
        output: RATE,
        speed: model::Speed::new(2, 3).expect("a speed"),
    };
    SoundWindow {
        map_rate: None,
        original: Some(original),
        ..window(0, frames * 3 / 4, reverse, 900)
    }
}

#[test]
fn a_picture_is_drawn_again_once_its_frames_are_there() {
    let (whole, long, pages) = both(300_000);
    let cases = [
        (None, 1, 100),
        (None, 128, 1),
        (Some(window(20_011, 90_007, false, 5_000)), 4, 3),
        (Some(window(20_011, 90_007, true, 5_000)), 64, 0),
        (Some(window(20_011, 90_007, true, 700)), 256, 0),
        (Some(slowed(20_011, 90_007, false)), 1, 9),
        (Some(slowed(20_011, 90_007, true)), 8, 2),
        (Some(slowed(20_011, 90_007, true)), 64, 0),
    ];
    for (window, step, stretch) in cases {
        let about = format!("{window:?} {step} {stretch}");
        let of = |sound| Source::new(sound, window);
        let mut never = Lacks::default();
        let right = pixels(of(&whole), step, stretch, &mut never);
        assert!(never.is_empty(), "{about}");

        // Another room for each, so that nothing is there yet.
        let waves = Waves::default();
        waves.turn();
        let seen = || waves.picture(of(&long), step, stretch).rgba();
        let draft = seen();
        let is_draft = waves.again().is_some();
        if is_draft {
            assert_eq!(waves.again(), Some(LOOK), "{about}");
            assert_eq!(seen(), draft, "nothing came: {about}");
            waves.turn();
            assert_eq!(seen(), draft, "nothing came: {about}");
            assert_eq!(waves.again(), Some(GLANCE), "{about}");
        }
        while pages.work() {}
        waves.turn();
        assert_eq!(seen(), right.into_flattened(), "{about}");
        assert_eq!(waves.again(), None, "{about}");
        assert!(is_draft || step > 1, "nobody has been there: {about}");
    }
    assert_eq!(long.missed(), 0, "nobody wanted to hear that");
}

#[test]
fn far_out_the_overview_is_enough() {
    let (whole, long, _pages) = both(300_000);
    let mut lacks = Lacks::default();
    let right = pixels(Source::new(&whole, None), 256, 0, &mut lacks);
    let seen = pixels(Source::new(&long, None), 256, 0, &mut lacks);
    assert!(lacks.is_empty());
    assert_eq!(seen, right);
}

#[test]
fn a_draft_that_nobody_looks_at_lets_go_of_its_file() {
    let (_, long, _pages) = both(300_000);
    let waves = Waves::default();
    waves.turn();
    waves.picture(Source::new(&long, None), 1, 0);
    assert!(waves.again().is_some());
    waves.turn();
    assert_eq!(waves.again(), None, "it isn't shown");
    waves.turn();
    assert!(waves.0.borrow().pictures.is_empty());
}

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

/// Each hit is somewhere, whichever column that is.
#[test]
fn far_out_only_the_ends_of_a_sped_cut_need_the_disk() {
    let (whole, long, _pages) = both(300_000);
    for reverse in [false, true] {
        let window = Some(slowed(20_011, 290_007, reverse));
        for step in [256, 1_024] {
            let mut lacks = Lacks::default();
            let [right, seen] = [&whole, &long].map(|sound| {
                let source = Source::new(sound, window);
                let mut peaks = source.peaks(step);
                let columns = (0..source.len()).step_by(step);
                let ends = columns.map(|from| {
                    let end = (from + step).min(source.len());
                    peaks(&mut lacks, from, end)
                });
                ends.collect::<Vec<_>>()
            });
            assert_eq!(right.len(), seen.len());
            // A block of the overview belongs to the column that it begins in. So a peak can
            // be one column early or late, and is never lost.
            let high = |ends: &[[f32; 2]]| ends.iter().fold(0.0, |high, end| end[1].max(high));
            // In a fade a neighbour isn't as loud.
            for at in 5..right.len() - 5 {
                let near = at - 1..at + 2;
                assert!(high(&seen[near.clone()]) >= right[at][1], "{step} {at}");
                assert!(high(&right[near]) >= seen[at][1], "{step} {at}");
            }
            // Each fade is 1,200 frames of the file, and next to it is less than a block.
            let count = lacks.frames();
            assert!((2_400..2 * (1_200 + 256)).contains(&count), "{count}");
        }
    }
}

/// One long sound, so close up that each column has only some frames of a step. Nothing moves
/// and nobody touches anything. So the window has to wake by itself.
#[test]
fn the_window_draws_again_by_itself_until_nothing_is_a_draft() {
    let folder = Folder(std::env::temp_dir().join(format!("waves-long-{}", Id::new())));
    fs::create_dir(&folder.0).expect("a folder");
    let path = folder.0.join("Break.wav");
    fs::write(&path, sound::write(RATE, &hits(1_200_000))).expect("there is room");
    let project = Project {
        tracks: vec![Track::default()].into(),
        ..Project::default()
    };
    let mut window = Window::new(Studio::new(project, Box::new(Rehearsal::default())));
    window.show_arrangement();
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut screen = crate::app(move || window).headless_runtime((1_100.0, 640.0), env);
    *screen.state.arranged.scale().expect("it is shown") = 900.0;
    screen.frame(0.0);
    let onto = Onto::At {
        track: 0,
        at: Quarters::ZERO,
    };
    screen.state.studio.act(Command::AddSound { path, onto });
    // The stretches that are shown now, once none of them is a draft any more.
    let mut settled = |from: usize| {
        let began = Instant::now();
        loop {
            screen.frame(0.02);
            let window = &screen.state;
            let is_read = window.studio.reads() == 0;
            let drawn = window.waves.0.borrow();
            let shown = drawn.pictures.iter();
            let shown = shown.filter(|(_, picture)| picture.last == drawn.views);
            let mut shown: Vec<_> = shown.map(|(key, _)| key.stretch).collect();
            shown.sort_unstable();
            drop(drawn);
            match window.waves.again() {
                Some(_) => {
                    assert!(screen.wake_deadline().is_some(), "it would stay a draft");
                }
                None if is_read && shown.first().is_some_and(|first| *first >= from) => {
                    let cut = &window.studio.project().clips[0].sounds[0];
                    let reading = window.studio.reading(cut);
                    let is_long = |sound: &Sound| sound.whole().is_none();
                    assert!(matches!(reading, Some(Reading::Ready(sound)) if is_long(sound)));
                    assert_eq!(window.studio.problem(), None);
                    screen.wheel_xy(650.0, 200.0, -9_000.0, 0.0);
                    return shown;
                }
                None => {}
            }
            assert!(began.elapsed() < Duration::from_secs(20), "still a draft");
            std::thread::sleep(Duration::from_millis(1));
        }
    };
    // 24,000 frames in 900 points are 26 in each. So a picture has 8,192 frames, and is 307
    // points wide. The whole sound has 147 of them, and three and a half fit on the screen.
    // Before the window is laid out, it could be 2,048 points wide.
    let first = settled(0);
    assert_eq!(first[0], 0);
    assert!((4..=13).contains(&first.len()), "{first:?}");
    // 9,000 points further on there are others.
    let next = settled(20);
    let (from, to) = (next[0], next[next.len() - 1]);
    assert!((24..=29).contains(&from) && to >= 32, "{next:?}");
    assert!(next.len() <= 11, "{next:?}");
}

#[test]
fn the_moving_view_uses_the_original_on_disk_and_refreshes_an_interior_edit() {
    let studio = studio(false);
    let (whole, long, pages) = both(300_000);
    let tempo = studio.tempo_map().unwrap();
    for reverse in [false, true] {
        let waves = Waves::default();
        let mut last = None;
        for (version, hit) in [(1, 119_500), (2, 124_000)] {
            let point = |(beat, frame)| timing::Anchor {
                beat: Quarters::whole(beat),
                frame,
            };
            let points = [(0, 0), (2, hit), (4, 240_000)].map(point);
            let follow = model::Follow {
                phase: None,
                fade_offset: Quarters::ZERO,
                id: 1,
                map: timing::BeatMap::new(96_000, points.into()).unwrap(),
                from: Quarters::ZERO,
                to: Quarters::whole(4),
            };
            let beat = follow.playing(tempo, Quarters::ZERO, reverse).unwrap();
            let mut w = window(0, 240_000, reverse, 300);
            w.map_rate = Some(96_000);
            let of = |sound| Source::new(sound, Some(w)).following(Some(beat), version);
            for (step, stretch) in [(1, 46), (16, 2), (64, 0)] {
                let mut lacks = Lacks::default();
                let expected = pixels(of(&whole), step, stretch, &mut lacks).into_flattened();
                assert!(lacks.is_empty());
                if step == 1 {
                    if let Some(ref first) = last {
                        assert!(first != &expected, "the hit moved");
                    }
                    last = Some(expected.clone());
                }
                waves.turn();
                let seen = || waves.picture(of(&long), step, stretch).rgba();
                let _draft = seen();
                while pages.work() {}
                waves.turn();
                assert!(
                    seen() == expected,
                    "direction {reverse}, step {step}, edit {version}"
                );
                assert_eq!(waves.again(), None);
            }
        }
    }
    assert_eq!(long.original(96_000).unwrap().missed(), 0);
}
