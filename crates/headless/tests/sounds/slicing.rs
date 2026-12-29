//! A pad is a one-shot, its source is the hit in the original performance.

use headless::{LaunchPages, export};
use model::{Action, ClipId, Scene, Source};
use project::{Anchor, BeatMap, Exact};
use sound::{PAGE, Pages, Sound};

use super::{
    Band, Dice, Frame, Occurrence, Player, Project, Quarters, RATE, Session, Setup, Stand, Which,
    assert_same, long, q,
};

fn sliced(file: Sound, follow: bool, reverse: bool) -> Band {
    let mut band = Band::new(1, vec![file]);
    let clip = band.clip(0, 4);
    band.place(0, clip, q(0, 1), q(4, 1));
    let p = &mut band.project;
    let reading = &mut p.clips[0].sounds[0].reading;
    if follow {
        let map = BeatMap {
            rate: RATE,
            points: vec![Anchor::new(q(0, 1), 0), Anchor::new(q(4, 1), 96_000)],
            ..BeatMap::default()
        };
        reading.map = Some(map.id);
        reading.to = Some(Exact::whole(4));
        p.maps.push(map);
    } else {
        reading.to = Some(Exact::whole(96_000));
    }
    reading.backwards = reverse;
    let placed = p.tracks[0].placements[0];
    let edit = p
        .slice(&[(0, placed)], &[q(1, 1), q(2, 1), q(3, 1)], RATE)
        .expect("three markers");
    p.apply(&edit);
    band
}

fn hit(p: &Project, which: usize) -> (Scene, Quarters) {
    p.pads().hit(p.banks[0].pads[which].id).expect("pad")
}

fn play(session: &mut Session, mut left: u32, buffer: u32) {
    while left > 0 {
        let block = left.min(buffer);
        session.render(block).expect("render");
        left -= block;
    }
}

fn reopen(p: &Project, song: &model::Song) -> Project {
    let captured = p
        .try_with_recorded(song, &std::collections::HashMap::new())
        .expect("captured");
    Project::from_text(&captured.to_text()).expect("saved and reopened")
}

#[test]
fn the_split_is_inaudible_and_each_direction_starts_on_its_own_boundary() {
    for follow in [true, false] {
        for reverse in [true, false] {
            let file = Dice(83).noise(96_000);
            let samples = file.whole().unwrap();
            let band = sliced(file.clone(), follow, reverse);
            let mut expected = samples.to_vec();
            if reverse {
                expected.reverse();
            }
            let (row, length) = hit(&band.project, 1);
            for engine in [Which::Reference, Which::Live] {
                assert_same(&band.heard(engine, None, 96_000), &expected);
                let song = band.project.song(RATE).unwrap();
                let mut s = Session::new(
                    song,
                    band.rig(),
                    Setup {
                        engine,
                        ..Setup::default()
                    },
                )
                .unwrap();
                assert_eq!(s.hit(&row, length).unwrap().frame.get(), 0);
                play(&mut s, 48_000, 137);
                let heard = s.heard();
                assert_same(&heard[..23_936], &expected[24_000..47_936]);
                assert!(
                    heard[24_000..]
                        .iter()
                        .all(|frame| frame.map(f32::to_bits) == [0; 2])
                );
            }
        }
    }
}

#[test]
fn retrigger_replaces_the_old_stop_and_capture_remembers_the_new_one() {
    let band = sliced(Dice(521).noise(96_000), false, false);
    let p = &band.project;
    let file = band.sounds[0].1.whole().unwrap();
    let (one, length) = hit(p, 0);
    let (three, _) = hit(p, 2);
    for (engine, block) in [
        (Which::Reference, 17),
        (Which::Live, 128),
        (Which::Live, 480),
    ] {
        let mut s = Session::new(
            p.song(RATE).unwrap(),
            band.rig(),
            Setup {
                engine,
                ..Setup::default()
            },
        )
        .unwrap();
        s.hit(&one, length).unwrap();
        play(&mut s, 12_000, block);
        let launch = s.hit(&three, length).unwrap();
        assert_eq!(launch.position, q(1, 2));
        play(&mut s, 36_000, block);
        let heard = s.heard();
        assert_same(&heard[..11_936], &file[..11_936]);
        assert_same(&heard[12_064..35_936], &file[48_064..71_936]);
        assert!(
            heard[36_000..]
                .iter()
                .all(|frame| frame.map(f32::to_bits) == [0; 2])
        );
        let at = |frame| s.performance().source_at(0, Occurrence::new(frame)).0;
        assert_eq!(at(35_999), Source::Launcher(ClipId::new(3)));
        assert_eq!(at(36_000), Source::Stopped);
        let captured = s.capture(q(2, 1)).unwrap();
        let mut again = reopen(p, &captured);
        again.apply(&project::Edit::RemoveBank(p.banks[0].id));
        let rendered = export(&again.song(RATE).unwrap(), band.rig(), q(2, 1)).unwrap();
        assert_same(&rendered.mix, &heard);
        assert_same(&rendered.stems[0], &heard);
    }
}

#[test]
fn a_slower_song_gives_a_mapped_pad_more_time_and_a_fixed_one_no_more_samples() {
    for follow in [false, true] {
        let mut band = sliced(Dice(82).noise(96_000), follow, false);
        band.project.speed = q(60, 1);
        let (row, length) = hit(&band.project, 1);
        let mut live = Stand::new(&band);
        let when = live.player.hit(&row, length).unwrap();
        assert_eq!(when.position, q(0, 1));
        live.play(110);
        let heard = live.song();
        let later = &heard[24_000..47_930];
        assert_eq!(
            later
                .iter()
                .filter(|frame| frame.map(f32::to_bits) != [0; 2])
                .count(),
            if follow { 23_930 } else { 0 }
        );
        assert!(
            heard[48_000..]
                .iter()
                .all(|frame| frame.map(f32::to_bits) == [0; 2])
        );
        let old = live.player.capture(q(2, 1)).unwrap();
        let saved = reopen(&band.project, &old);
        let out = export(&saved.song(RATE).unwrap(), band.rig(), q(2, 1)).unwrap();
        // Capture and both engines agree down to the sign of the last
        // sample at gain zero. At the speaker bus, even one track is
        // added to a silent buffer (see sounds/windows.rs).
        for engine in [Which::Live, Which::Reference] {
            let mut session = Session::new(
                band.project.song(RATE).unwrap(),
                band.rig(),
                Setup {
                    engine,
                    ..Setup::default()
                },
            )
            .unwrap();
            session.hit(&row, length).unwrap();
            play(&mut session, 48_000, 317);
            assert_same(&out.mix[..48_000], &session.heard());
        }
        let summed: Vec<_> = out.mix[..48_000]
            .iter()
            .map(|frame| frame.map(|value| 0.0 + value))
            .collect();
        assert_same(&summed, &heard[..48_000]);
    }
}

#[test]
fn the_first_two_hundred_milliseconds_of_a_pad_need_no_more_disk_work() {
    for (follow, reverse) in [(false, true), (true, false), (true, true)] {
        let whole = Dice(123).noise(96_000);
        let frames = whole.whole().unwrap();
        let pages = Pages::new(128 * PAGE * size_of::<Frame>());
        let file = long::on_disk(RATE, frames, &pages);
        let mut band = sliced(file.clone(), follow, reverse);
        band.project.tracks[0].placements.clear();
        let p = &band.project;
        let song = p.song(RATE).unwrap();
        let pads = p.pads();
        let mut starts = LaunchPages::new(&pages, &song, &[], &pads, &|_| Some(file.clone()));
        starts.at_rest(&song, q(0, 1), None);
        pages.work();
        let (mut player, mut stage) = Player::live(
            song,
            band.rig(),
            Setup {
                ahead: 2_400,
                ..Setup::default()
            },
        )
        .unwrap();
        let (row, length) = hit(p, 2);
        player.hit(&row, length).unwrap();
        let mut heard = Vec::new();
        while heard.len() < 9_600 {
            player.keep_up().unwrap();
            let mut buf = [[0.; 2]; 256];
            stage.play(&mut buf);
            heard.extend(buf);
        }
        assert_eq!(file.missed(), 0);
        let expected: Vec<_> = (0..9_600)
            .map(|i| frames[if reverse { 47_999 - i } else { 48_000 + i }])
            .collect();
        assert_same(&heard[..9_600], &expected);
    }
}

#[test]
fn a_refused_hit_leaves_the_arrangement_in_charge() {
    let band = sliced(Dice(94).noise(96_000), false, false);
    let mut live = Stand::new(&band);
    let (row, length) = hit(&band.project, 0);
    live.player.hit(&row, q(1, 256)).unwrap_err();
    let missing = Scene(vec![Action::Launch(ClipId::new(999))]);
    live.player.hit(&missing, length).unwrap_err();
    live.player.hit(&row, q(i64::MAX, 1)).unwrap_err();
    assert!(
        live.player
            .performance()
            .coming_after(0, Occurrence::new(-1))
            .is_none()
    );
    live.play(2);
    let file = band.sounds[0].1.whole().unwrap();
    assert_same(live.song(), &file[..960]);
}

#[test]
fn a_hit_crossing_a_return_at_174_stops_once_and_exports_as_heard() {
    let mut band = sliced(Dice(666).noise(96_000), true, true);
    let p = &mut band.project;
    p.speed = q(174, 1);
    p.tracks[0].placements.clear();
    p.region = project::Region {
        at: q(0, 1),
        length: q(1, 1),
        on: true,
    };
    let (row, length) = hit(p, 1);
    // One quarter lasts 480,000/29 frames. Hit frame 13,000,
    // crossing the return on 16,552. The stop lands on 29,552.
    let p = &band.project;
    for engine in [Which::Live, Which::Reference] {
        for block in [37, 128, 256, 480, 512, 1024] {
            let setup = Setup {
                engine,
                looping: p.looping(),
                ..Setup::default()
            };
            let mut session = Session::new(p.song(RATE).unwrap(), band.rig(), setup).unwrap();
            play(&mut session, 13_000, block);
            let launch = session.hit(&row, length).unwrap();
            assert_eq!(launch.frame.get(), 13_000);
            assert_eq!(launch.position, q(377, 480));
            play(&mut session, 36_656, block);
            let at = |i| session.performance().source_at(0, Occurrence::new(i)).0;
            assert_eq!(at(12_999), Source::Arrangement);
            assert_eq!(at(16_552), Source::Launcher(ClipId::new(2)));
            assert_eq!(at(29_551), Source::Launcher(ClipId::new(2)));
            assert_eq!(at(29_552), Source::Stopped);
            let heard = session.heard();
            assert!(
                heard[13_000..29_488]
                    .chunks(64)
                    .all(|part| part.iter().any(|frame| frame[0].abs() > 0.0001))
            );
            let full = session.capture(q(3, 1)).unwrap();
            let saved = reopen(p, &full);
            let out = export(&saved.song(RATE).unwrap(), band.rig(), q(3, 1)).unwrap();
            assert_same(&out.mix[..49_656], &heard);
        }
    }
}

#[test]
fn two_mics_arrive_and_leave_together_on_the_earliest_common_frame() {
    let files = vec![
        Sound::new(RATE, vec![[0.25, 0.]; 96_000]),
        Sound::new(RATE, vec![[0., 0.5]; 96_000]),
    ];
    let mut band = Band::new(2, files);
    for track in 0..2 {
        let clip = band.clip(track, 4);
        band.place(track, clip, q(0, 1), q(4, 1));
    }
    let p = &mut band.project;
    let pair = [
        (0, p.tracks[0].placements[0]),
        (1, p.tracks[1].placements[0]),
    ];
    p.apply(&p.slice(&pair, &[q(1, 1)], RATE).unwrap());
    for t in p.tracks.iter_mut() {
        t.placements.clear();
    }
    let (row, length) = hit(p, 0);
    let mut live = Stand::new(&band);
    live.play(4);
    let launch = live.player.hit(&row, length).unwrap();
    // 4 * 480 heard, with 960 ahead of the beginning of the last block.
    assert_eq!(launch.frame.get(), 2_400);
    live.play(55);
    let heard = live.song();
    assert_same(&heard[..2_400], &vec![[0.; 2]; 2_400]);
    assert_same(&heard[2_400..26_336], &vec![[0.25, 0.5]; 23_936]);
    assert!(
        heard[26_400..]
            .iter()
            .all(|f| f.map(f32::to_bits) == [0; 2])
    );
    let full = live.player.capture(q(2, 1)).unwrap();
    let saved = reopen(&band.project, &full);
    let out = export(&saved.song(RATE).unwrap(), band.rig(), q(2, 1)).unwrap();
    assert_same(&out.mix[..heard.len()], heard);
    assert_same(&out.stems[0][2_400..2_500], &[[0.25, 0.]; 100]);
    assert_same(&out.stems[1][2_400..2_500], &[[0., 0.5]; 100]);
}

#[test]
fn a_slice_in_a_ramp_keeps_the_half_sample_and_the_filter_history() {
    for reverse in [false, true] {
        let mut band = Band::new(1, vec![Dice(72).noise(165_000)]);
        let clip = band.clip(0, 4);
        band.place(0, clip, q(0, 1), q(4, 1));
        let original = &mut band.project.clips[0].sounds[0].reading;
        original.speed = model::Speed::new(3, 2).unwrap();
        original.backwards = reverse;
        original.to = Some(Exact::whole(165_000));
        band.project.speed = q(60, 1);
        band.project.tempos = vec![
            project::TempoPoint {
                at: q(0, 1),
                speed: q(60, 1),
                ramp: true,
            },
            project::TempoPoint {
                at: q(4, 1),
                speed: q(180, 1),
                ramp: false,
            },
        ];
        // In a two-second ramp from one to three beats per second
        // beat = t + t²/2. Pick frames 25,005 and 48,000. The first
        // is halfway between two input samples in either direction.
        let expected = band.heard(Which::Reference, None, 48_000);
        let p = &mut band.project;
        let marks = [q(13_447_689, 20_480_000), q(3, 2)];
        let edit = p
            .slice(&[(0, p.tracks[0].placements[0])], &marks, RATE)
            .unwrap();
        p.apply(&edit);
        let part = &p.clips[2].sounds[0].reading;
        assert_eq!(part.advance, super::lasts(25_005));
        assert_eq!(part.limit, Some(Exact::whole(1)));
        assert_same(&band.heard(Which::Live, None, 48_000), &expected);
        band.project = Project::from_text(&band.project.to_text()).unwrap();
        band.project.tempos.clear();
        let (row, length) = hit(&band.project, 1);
        for engine in [Which::Reference, Which::Live] {
            let mut session = Session::new(
                band.project.song(RATE).unwrap(),
                band.rig(),
                Setup {
                    engine,
                    ..Setup::default()
                },
            )
            .unwrap();
            session.hit(&row, length).unwrap();
            play(&mut session, 24_000, 113);
            let heard = session.heard();
            assert_same(&heard[..22_931], &expected[25_005..47_936]);
            assert!(heard[22_995..].iter().all(|&frame| frame == [0., 0.]));
        }
    }
}
