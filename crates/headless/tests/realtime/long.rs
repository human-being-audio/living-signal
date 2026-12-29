//! A sound that stays in its file. The audio side finds each page or plays silence, and
//! neither may touch the heap: the disk's own thread does everything else.

use std::io::Cursor;

use headless::{Player, build_for};
use model::Speed;
use project::{Clip, Crossfade, Cut, Exact, Id, Placement, Project, Reading, Track};
use sound::{PAGE, Pages, Sound, write};

use super::{Frame, LIVE, TOUCHED, q};

const FRAMES: u32 = 400_000;
const END: usize = 192_000;

/// Two files, one of which is converted, with a crossfade between them, both ways round.
fn song(files: [(Id, u32); 2]) -> Project {
    let [(plain, _), (converted, _)] = files;
    let whole = |sound, from| Reading {
        to: Some(Exact::whole(FRAMES.into())),
        ..Reading::new(sound, from)
    };
    let join = Cut {
        at: q(4, 1),
        reading: Reading {
            backwards: true,
            speed: Speed::new(3, 2).expect("a speed"),
            fade_in: Exact::new(1, 4).expect("a time"),
            ..whole(converted, 0)
        },
        crossfade: Some(Box::new(Crossfade {
            reading: whole(plain, 0),
            before: q(1, 1),
            unknown: serde_json::Map::new(),
        })),
        ..Cut::default()
    };
    let first = Cut {
        reading: whole(plain, 3),
        ..Cut::default()
    };
    let clip = Clip {
        id: Id::new(),
        length: q(8, 1),
        sounds: vec![first, join],
        ..Clip::default()
    };
    let track = Track {
        id: Id::new(),
        placements: vec![Placement {
            id: Id::new(),
            length: q(8, 1),
            ..Placement::default()
        }],
        ..Track::default()
    };
    let file = |(id, rate)| project::Sound {
        id,
        rate,
        frames: FRAMES.into(),
        channels: 2,
        ..project::Sound::default()
    };
    let project = Project {
        tracks: vec![track].into(),
        sounds: files.map(file).to_vec().into(),
        clips: vec![clip].into(),
        ..Project::default()
    };
    // Reading it back gives each cut its number, and refuses one that says nothing.
    let project = Project::from_text(&project.to_text()).expect("a saved song");
    assert_eq!(project.clips[0].sounds.len(), 2);
    project
}

#[test]
fn a_sound_from_the_disk_never_touches_the_heap_whether_its_page_is_there_or_not() {
    let files = [(Id::new(), 48_000), (Id::new(), 44_100)];
    let project = song(files);
    for block in [32, 64, 128, 256, 512, 1024] {
        let pages = Pages::new(64 * PAGE * size_of::<Frame>());
        let sounds = files.map(|(id, rate)| {
            // Each is at a level of its own, to tell which of them is heard.
            let level = if rate == 48_000 { 0.25 } else { 0.5 };
            let file = write(rate, &vec![[level, -level]; FRAMES as usize]);
            let length = file.len() as u64;
            let sound = Sound::long(Box::new(Cursor::new(file)), length, 48_000, &pages);
            (id, sound.expect("a real file"))
        });
        let find = |id: u64| {
            let known = sounds.iter().find(|(known, _)| known.get() == id);
            known.map(|(_, sound)| sound.clone())
        };
        let rig = build_for(&project, 48_000, None, (&|_, _| None, &find)).expect("it plays");
        let song = project.song(48_000).expect("a valid song");
        let (mut player, mut stage) = Player::live(song, rig.rig, LIVE).expect("a live player");
        let mut heard = vec![[0.0; 2]; END];
        for (i, out) in heard.chunks_mut(block).enumerate() {
            player.keep_up().expect("playback advances");
            // The disk stops for longer than it reads ahead, from the first file until the
            // middle of the second.
            if !(8_000..140_000).contains(&(i * block)) {
                while pages.work() {}
            }
            let before = TOUCHED.get();
            stage.play(out);
            assert_eq!(TOUCHED.get(), before, "{i} at {block}");
        }
        // It has to have been both: heard from the disk, and missing for a while.
        let is_there = |at: usize, level: f32| (heard[at][0] - level).abs() < 0.00001;
        assert!(
            is_there(24_000, 0.25) && is_there(END - 24_000, 0.5),
            "{block}"
        );
        let missed = sounds.each_ref().map(|(_, sound)| sound.missed());
        assert!(
            missed.iter().all(|frames| *frames > 0),
            "{block}: {missed:?}"
        );
    }
}

#[test]
fn changing_the_step_and_crossing_two_mapped_files_never_touches_the_heap() {
    for keep in [false, true] {
        let files = [(Id::new(), 48_000), (Id::new(), 44_100)];
        let mut project = song(files);
        let pages = Pages::new(64 * PAGE * size_of::<Frame>());
        let mut loaded = vec![];
        for (i, (id, rate)) in files.into_iter().enumerate() {
            let stretch = keep.then(|| {
                let mut guide = project::Stretch::periods(
                    u64::from(FRAMES),
                    vec![[0, 640], [91_101, 2200], [130_600, 531]],
                    vec![[0, 401], [290_500, 3000]],
                );
                guide.cents = if i == 0 { -300 } else { 241 };
                std::sync::Arc::new(guide)
            });
            let map = project::BeatMap {
                stretch,
                id: Id::new(),
                rate,
                points: vec![
                    project::Anchor::new(q(0, 1), 0),
                    project::Anchor::new(q(2, 1), 45_000),
                    project::Anchor::new(q(8, 1), 190_000),
                ],
                ..project::BeatMap::default()
            };
            let cut = &mut project.clips[0].sounds[i];
            cut.reading.map = Some(map.id);
            cut.reading.from = Exact::ZERO;
            cut.reading.to = Some(Exact::whole(8));
            cut.reading.speed = Speed::NORMAL;
            project.maps.push(map);
            let wav = write(rate, &vec![[0.25, -0.25]; FRAMES as usize]);
            let length = wav.len() as u64;
            let file = Sound::long(Box::new(Cursor::new(wav)), length, 48_000, &pages).unwrap();
            loaded.push((id.get(), file));
        }
        let cuts = &mut project.clips[0].sounds;
        let outgoing = cuts[0].reading.clone();
        let other = cuts[1].crossfade.as_mut().unwrap();
        other.before = q(4, 1);
        other.reading = outgoing;
        project.tempos = vec![
            project::TempoPoint {
                at: q(0, 1),
                speed: q(80, 1),
                ramp: true,
            },
            project::TempoPoint {
                at: q(8, 1),
                speed: q(160, 1),
                ramp: false,
            },
        ];
        let find = |id| {
            loaded
                .iter()
                .find(|(k, _)| *k == id)
                .map(|(_, s)| s.clone())
        };
        let rig = build_for(&project, 48_000, None, (&|_, _| None, &find))
            .unwrap()
            .rig;
        let (mut player, mut stage) =
            Player::live(project.song(48_000).unwrap(), rig, LIVE).unwrap();
        let mut heard = vec![[0.0; 2]; END];
        for (i, out) in heard.chunks_mut(256).enumerate() {
            player.keep_up().unwrap();
            // Leave only the page prepared for launch until the
            // position is well inside the file.
            if i * 256 >= 100_000 {
                while pages.work() {}
            }
            let before = TOUCHED.get();
            stage.play(out);
            assert_eq!(TOUCHED.get(), before, "{i}");
        }
        assert!(loaded[0].1.missed() > 0);
        for at in [3_000, 114_000, 180_000] {
            assert!((heard[at][0] - 0.25).abs() < 0.00001, "at {at}");
        }
    }
}
