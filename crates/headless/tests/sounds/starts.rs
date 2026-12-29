//! Stop the disk worker before launch. Before the first callback,
//! warm-up can still read one missing page. Check the actual pages
//! before warm-up and launch during playback as well.

use super::{Band, Dice, Frame, Player, Quantize, RATE, Row, Setup, Slot, assert_same, long, q};
use headless::LaunchPages;
use project::{Anchor, BeatMap, Id, TempoPoint};
use sound::{PAGE, Pages};

const FRAMES: usize = 9_600;

fn room(count: usize) -> Pages {
    Pages::new(count * PAGE * size_of::<Frame>())
}

fn six(pages: &Pages, reverse: bool) -> (Band, Vec<Frame>) {
    let whole = Dice(512).noise(480_000);
    let frames = whole.whole().expect("memory");
    let sound = long::on_disk(RATE, frames, pages);
    let mut band = Band::new(1, vec![sound]);
    let clip = band.clip(0, 4);
    let cut = &mut band.project.clips[0].sounds[0];
    cut.offset = q(6, 1);
    cut.reading.backwards = reverse;
    band.project.scenes.push(Row {
        slots: vec![Slot::Clip(clip)],
        ..Row::default()
    });
    (band, frames.to_vec())
}

fn cache(band: &Band, song: &model::Song, pages: &Pages) -> LaunchPages {
    let scenes: Vec<_> = (0..band.project.scenes.len())
        .filter_map(|at| band.project.scene(at))
        .collect();
    let find = |id| {
        let (_, file) = band.sounds.iter().find(|(key, _)| key.get() == id)?;
        Some(file.clone())
    };
    LaunchPages::new(pages, song, &scenes, &band.project.pads(), &find)
}

fn start(band: &Band, pages: &Pages) -> (Vec<Frame>, u64) {
    let song = band.project.song(RATE).expect("song");
    let rig = band.rig();
    let scene = band.project.scene(0).expect("scene");
    let mut starts = cache(band, &song, pages);
    starts.at_rest(&song, q(0, 1), None);
    pages.work();
    let setup = Setup {
        ahead: RATE / 20,
        ..Setup::default()
    };
    let (mut player, mut stage) = Player::live(song, rig, setup).expect("live");
    let when = player.launch(&scene, Quantize::Bar).expect("first bar");
    assert_eq!(when.position, q(0, 1));
    let skip = player.wait().get() as usize;
    let mut out = Vec::new();
    while out.len() < FRAMES + skip {
        player.keep_up().expect("hand over");
        let mut block = [[0.0; 2]; 256];
        stage.play(&mut block);
        out.extend(block);
    }
    (out[skip..skip + FRAMES].to_vec(), band.sounds[0].1.missed())
}

fn ramp(mut frames: Vec<Frame>) -> Vec<Frame> {
    for (i, frame) in (1..=64_u8).zip(&mut frames) {
        *frame = frame.map(|sample| sample * (f32::from(i) / 64.0));
    }
    frames
}

#[test]
fn six_beats_in_the_middle_are_ready_at_the_launch() {
    for reverse in [false, true] {
        let pages = room(24);
        let (song, frames) = six(&pages, reverse);
        let (heard, missed) = start(&song, &pages);
        assert_eq!(missed, 0);
        let expected = (0..FRAMES).map(|i| frames[if reverse { 335_999 - i } else { 144_000 + i }]);
        assert_same(&heard, &ramp(expected.collect()));
    }
}

fn anchored(band: &mut Band) {
    let id = Id::new();
    band.project.clips[0].sounds[0].reading.map = Some(id);
    band.project.maps.push(BeatMap {
        id,
        rate: RATE,
        points: vec![Anchor::new(q(0, 1), 0), Anchor::new(q(20, 1), 480_000)],
        ..BeatMap::default()
    });
}

// Bring the first two beats to the player at 120 BPM. The second
// two take twice as long. At the launch it will be 120 again.
fn slower(band: &mut Band) {
    for (at, speed) in [(2, 60), (4, 120)] {
        band.project.tempos.push(TempoPoint {
            at: q(at, 1),
            speed: q(speed, 1),
            ramp: false,
        });
    }
}

fn after_edit(mut band: Band, pages: &Pages) -> (Vec<Frame>, u64) {
    let song = band.project.song(RATE).expect("song");
    let scene = band.project.scene(0).expect("scene");
    let setup = Setup {
        ahead: RATE / 20,
        ..Setup::default()
    };
    let mut starts = cache(&band, &song, pages);
    starts.at_rest(&song, q(0, 1), None);
    pages.work();
    let (mut player, mut stage) = Player::live(song, band.rig(), setup).expect("live");
    let wait = player.wait().get() as usize;
    let mut out = Vec::new();
    while out.len() < 144_000 + FRAMES + wait {
        if out.len() == 256 {
            slower(&mut band);
            let edited = band.project.song(RATE).expect("tempo change");
            starts = cache(&band, &edited, pages);
            player.edit(edited).expect("no new devices");
        }
        if out.len() == 512 {
            // There is no audio event yet. This is the last work
            // the disk can do, even for the next bar.
            pages.work();
            let launch = player.launch(&scene, Quantize::Bar).expect("a bar");
            assert_eq!(launch.position, q(4, 1));
        }
        player.keep_up().expect("hand over");
        starts.playing(&player);
        let mut block = [[0.0; 2]; 256];
        stage.play(&mut block);
        out.extend(block);
    }
    assert_eq!(player.health(), engine::Health::default());
    let first = 144_000 + wait;
    assert!(out[..first].iter().flatten().all(|s| *s == 0.0));
    (
        out[first..first + FRAMES].to_vec(),
        band.sounds[0].1.missed(),
    )
}

#[test]
fn a_tempo_edit_moves_the_start_of_a_slot_before_anyone_launches_it() {
    for reverse in [true, false] {
        for mapped in [true, false] {
            let pages = room(32);
            let (mut song, frames) = six(&pages, reverse);
            if mapped {
                anchored(&mut song);
            }
            let (heard, missed) = after_edit(song, &pages);
            assert_eq!(missed, 0);
            let age = if mapped { 144_000 } else { 192_000 };
            let expected =
                (age..age + FRAMES).map(|i| frames[if reverse { 479_999 - i } else { i }]);
            assert_same(&heard, &ramp(expected.collect()));
        }
    }
}

#[test]
fn without_space_the_bar_still_lands_and_the_gap_is_counted() {
    let pages = room(1);
    let (song, _) = six(&pages, false);
    let (heard, missed) = after_edit(song, &pages);
    assert!(missed >= FRAMES as u64, "{missed}");
    assert!(heard.iter().flatten().all(|s| *s == 0.0));
}

#[test]
fn a_slip_on_the_placement_also_starts_inside_the_file() {
    let pages = room(18);
    let (mut band, frames) = six(&pages, false);
    band.project.scenes = project::List::default();
    band.project.clips[0].length = q(16, 1);
    band.project.clips[0].sounds[0].offset = q(2, 1);
    band.place(0, 0, q(0, 1), q(4, 1));
    band.project.tracks[0].placements[0].offset = q(4, 1);
    let song = band.project.song(RATE).unwrap();
    let mut starts = cache(&band, &song, &pages);
    starts.at_rest(&song, q(0, 1), None);
    pages.work();
    let file = &band.sounds[0].1;
    assert!(file.has(144_000..144_000 + FRAMES));
    let mut heard = vec![[0.; 2]; FRAMES];
    file.read(144_000, &mut heard, sound::Patience::None);
    assert_same(&heard, &frames[144_000..144_000 + FRAMES]);
    assert_eq!(file.missed(), 0);
}

#[test]
fn a_reversed_half_speed_reading_keeps_the_start_in_the_original_at_twice_the_rate() {
    let pages = room(24);
    let frames = Dice(185).noise(480_000);
    let frames = frames.whole().unwrap();
    let file = long::on_disk(96_000, frames, &pages);
    let mut band = Band::new(1, vec![file]);
    band.project.sounds[0].rate = 96_000;
    band.project.sounds[0].frames = 480_000;
    let id = band.clip(0, 4);
    let cut = &mut band.project.clips[0].sounds[0];
    cut.offset = q(6, 1);
    cut.reading.speed = model::Speed::new(1, 2).unwrap();
    cut.reading.backwards = true;
    band.project.scenes.push(Row {
        slots: vec![Slot::Clip(id)],
        ..Row::default()
    });
    let (heard, missed) = start(&band, &pages);
    assert_eq!(missed, 0);
    let expected = (0..FRAMES).map(|i| frames[335_999 - i]);
    assert_same(&heard, &ramp(expected.collect()));
}

#[test]
#[expect(
    clippy::cast_possible_truncation,
    reason = "round a reference crossfade once per sample"
)]
fn a_mapped_cut_needs_the_first_page_of_its_fading_out_recording_too() {
    let pages = room(48);
    let (mut band, frames) = six(&pages, false);
    let previous = Dice(78).noise(480_000);
    let previous = previous.whole().unwrap();
    let id = Id::new();
    let mut other = band.project.sounds[0].clone();
    other.id = id;
    band.project.sounds.push(other);
    band.sounds
        .push((id, long::on_disk(RATE, previous, &pages)));
    anchored(&mut band);
    let cut = &mut band.project.clips[0].sounds[0];
    cut.reading.fade_in = super::lasts(262_145);
    cut.crossfade = Some(Box::new(project::Crossfade {
        reading: project::Reading {
            backwards: true,
            ..project::Reading::new(id, 0)
        },
        before: q(1, 1),
        unknown: project::Settings::new(),
    }));
    let (heard, missed) = start(&band, &pages);
    assert_eq!(missed, 0);
    assert_eq!(band.sounds[1].1.missed(), 0);
    let expected = (0..FRAMES).map(|n| {
        let gain = f64::from(u32::try_from(144_000 + n).expect("in the ramp")) / 262_144.0;
        std::array::from_fn(|side| {
            let a = f64::from(previous[311_999 - n][side]);
            let b = f64::from(frames[144_000 + n][side]);
            (a * (1.0 - gain) + b * gain) as f32
        })
    });
    assert_same(&heard, &ramp(expected.collect()));
}

#[test]
fn a_slot_and_its_whole_scene_can_need_different_parts_of_the_same_file() {
    let pages = room(32);
    let (mut band, frames) = six(&pages, false);
    band.project.tracks.push(project::Track {
        id: Id::new(),
        nudge_microseconds: -10_000,
        ..project::Track::default()
    });
    band.project.scenes[0].slots.push(Slot::Stop);
    band.project.tempos.push(TempoPoint {
        at: q(4, 1),
        speed: q(60, 1),
        ramp: false,
    });
    let song = band.project.song(RATE).unwrap();
    let setup = Setup {
        ahead: RATE / 20,
        ..Setup::default()
    };
    let mut starts = cache(&band, &song, &pages);
    let scene = band.project.scene(0).unwrap();
    let mut slot = scene.clone();
    slot.0[1] = model::Action::Leave;
    let (mut player, mut stage) = Player::live(song, band.rig(), setup).unwrap();
    let mut out = Vec::new();
    let mut launched = false;
    let skip = player.wait().get() as usize;
    while out.len() < 96_000 + skip + FRAMES {
        player.keep_up().unwrap();
        starts.playing(&player);
        if !launched {
            let early = player.would_land(&slot, Quantize::Bar).unwrap();
            let late = player.would_land(&scene, Quantize::Bar).unwrap();
            if early.position == q(4, 1) && late.position == q(8, 1) {
                pages.work();
                let file = &band.sounds[0].1;
                // Beat 4 has six quarters at 120 behind it. Beat
                // 8 has two at 120 and four at 60.
                assert!(file.has(144_000..144_000 + FRAMES));
                assert!(file.has(240_000..240_000 + FRAMES));
                assert_eq!(
                    player.launch(&slot, Quantize::Bar).unwrap().position,
                    q(4, 1)
                );
                launched = true;
            }
        }
        let mut block = [[0.0; 2]; 256];
        stage.play(&mut block);
        out.extend(block);
    }
    assert!(launched, "the other track has an earlier deadline");
    let first = 96_000 + skip;
    assert_same(
        &out[first..first + FRAMES],
        &ramp(frames[144_000..144_000 + FRAMES].to_vec()),
    );
    assert_eq!(band.sounds[0].1.missed(), 0);
}

#[test]
fn an_attack_one_frame_before_a_page_boundary_reaches_the_third_page() {
    let pages = room(12);
    let (mut band, frames) = six(&pages, false);
    // The bare source offset isn't part of a SoundWindow.
    band.project.clips[0].sounds[0].reading.from = project::Exact::whole(3_455);
    let (heard, missing) = start(&band, &pages);
    let first = 18 * PAGE - 1;
    assert_eq!(missing, 0);
    assert_same(&heard, &ramp(frames[first..first + FRAMES].to_vec()));
}

#[test]
fn the_head_of_another_slot_takes_precedence_over_following_pages() {
    // Half the room is four pages, just two pairs. The second
    // recording starts inside what the first would like to keep.
    let pages = room(8);
    let (mut band, _) = six(&pages, false);
    anchored(&mut band);
    for at in [8, 14] {
        let clip = band.clip(0, 4);
        band.project.clips[clip as usize].sounds[0].offset = q(at, 1);
        band.project.scenes.push(Row {
            slots: vec![Slot::Clip(clip)],
            ..Row::default()
        });
    }
    let song = band.project.song(RATE).unwrap();
    cache(&band, &song, &pages).at_rest(&song, q(0, 1), None);
    pages.work();
    let file = &band.sounds[0].1;
    assert!(file.has(144_000..144_000 + FRAMES));
    assert!(file.has(192_000..192_000 + FRAMES));
    assert!(!file.has(336_000..336_000 + FRAMES));
}

#[test]
fn another_attack_inside_the_first_two_hundred_milliseconds_is_also_ready() {
    for reverse in [false, true] {
        let pages = room(128);
        let (mut band, frames) = six(&pages, reverse);
        let mut cut = band.project.clips[0].sounds[0].clone();
        cut.at = q(1, 8);
        cut.offset = q(12, 1);
        cut.number = 2;
        band.project.clips[0].sounds.push(cut);
        let (heard, missed) = start(&band, &pages);
        assert_eq!(missed, 0);
        let mut memory = Band::new(1, vec![Dice(512).noise(480_000)]);
        memory.project.clips = band.project.clips.clone();
        for cut in &mut memory.project.clips[0].sounds {
            cut.reading.sound = memory.project.sounds[0].id;
        }
        memory.place(0, 0, q(0, 1), q(4, 1));
        let expected = memory.heard(super::Which::Reference, None, FRAMES);
        assert_same(&heard, &expected);
        let from = 3_000 + 64;
        let direct = (from..FRAMES)
            .map(|frame| {
                let place = 288_000 + frame - 3_000;
                frames[if reverse { 479_999 - place } else { place }]
            })
            .collect::<Vec<_>>();
        assert_same(&heard[from..], &direct);
    }
}

#[test]
fn a_jump_gets_spare_room_after_the_other_slots_but_only_inside_the_preview() {
    // Two pairs for the heads. The third pair can hold the jump at
    // frame 3,000. A fourth must not go to the cut at frame 9,600.
    for pairs in [2, 3, 4] {
        let pages = room(4 * pairs);
        let (mut band, _) = six(&pages, false);
        for (number, at, offset) in [(2, q(1, 8), 12), (3, q(2, 5), 15)] {
            let mut cut = band.project.clips[0].sounds[0].clone();
            cut.at = at;
            cut.offset = q(offset, 1);
            cut.number = number;
            band.project.clips[0].sounds.push(cut);
        }
        let second = band.clip(0, 4);
        band.project.clips[1].sounds[0].offset = q(8, 1);
        band.project.scenes.push(Row {
            slots: vec![Slot::Clip(second)],
            ..Row::default()
        });
        let song = band.project.song(RATE).unwrap();
        cache(&band, &song, &pages).at_rest(&song, q(0, 1), None);
        pages.work();
        let file = &band.sounds[0].1;
        assert!(file.has(144_000..147_000));
        assert!(file.has(192_000..192_000 + FRAMES));
        assert_eq!(file.has(288_000..294_600), pairs >= 3);
        assert!(!file.has(360_000..360_001));
    }
}

#[test]
fn a_pitched_launch_can_need_the_page_before_the_one_on_the_map() {
    // 5 1/2 beats at 174 BPM give 91,034 frames of natural reading.
    // Move 12 periods of 3,200. The two heads straddle pages 15–16.
    // Backwards choose 5 3/8 beats and a seam between pages 42–43.
    for reverse in [false, true] {
        let pages = room(128);
        let (mut band, _) = six(&pages, reverse);
        anchored(&mut band);
        let guide = vec![[0, 3200]];
        let stretch = project::Stretch::periods(480_000, guide.clone(), guide);
        band.project.maps[0].stretch = Some(std::sync::Arc::new(stretch));
        band.project.clips[0].sounds[0].offset = if reverse { q(43, 8) } else { q(11, 2) };
        band.project.speed = q(174, 1);
        // Check before the engine's warm-up can rescue a missing page.
        let song = band.project.song(RATE).unwrap();
        cache(&band, &song, &pages).at_rest(&song, q(0, 1), None);
        pages.work();
        let heads = if reverse {
            [352_634, 349_434]
        } else {
            [129_434, 132_634]
        };
        for at in heads {
            assert!(
                band.sounds[0].1.has(at..at + 1),
                "missing {at} before launch"
            );
        }
        let (heard, missed) = start(&band, &pages);
        assert_eq!(missed, 0);
        let sound = Dice(512).noise(480_000);
        band.sounds[0].1 = sound;
        band.place(0, 0, q(0, 1), q(4, 1));
        let expected = band.heard(super::Which::Reference, None, FRAMES);
        assert!(expected.iter().any(|frame| frame[0] != 0.0));
        assert_same(&heard, &expected);
    }
}

#[test]
fn a_pitched_launch_while_playing_cannot_use_the_warm_up_read() {
    // The audio thread has already started. The disk stops before the
    // launch is requested, and the normal handover cannot fill a hole.
    for reverse in [false, true] {
        let pages = room(32);
        let (mut band, _) = six(&pages, reverse);
        anchored(&mut band);
        let marks = vec![[0, 3200]];
        let guide = project::Stretch::periods(480_000, marks.clone(), marks);
        band.project.maps[0].stretch = Some(std::sync::Arc::new(guide));
        band.project.clips[0].sounds[0].offset = if reverse { q(43, 8) } else { q(11, 2) };
        band.project.speed = q(174, 1);
        let song = band.project.song(RATE).unwrap();
        let scene = band.project.scene(0).unwrap();
        let mut starts = cache(&band, &song, &pages);
        let setup = Setup {
            ahead: RATE / 20,
            ..Setup::default()
        };
        let (mut player, mut stage) = Player::live(song, band.rig(), setup).unwrap();
        let wait = player.wait().get() as usize;
        let mut block = [[0.0; 2]; 256];
        player.keep_up().unwrap();
        stage.play(&mut block);
        starts.playing(&player);
        pages.work();
        let when = player.launch(&scene, Quantize::Bar).unwrap();
        assert_eq!(when.position, q(4, 1));
        let first = 66_207;
        let mut out = vec![];
        out.extend(block);
        while out.len() < wait + first + FRAMES {
            player.keep_up().unwrap();
            stage.play(&mut block);
            out.extend(block);
        }
        assert_eq!(band.sounds[0].1.missed(), 0);
        assert_eq!(player.health(), engine::Health::default());
        band.sounds[0].1 = Dice(512).noise(480_000);
        band.place(0, 0, q(4, 1), q(4, 1));
        let expected = band.heard(super::Which::Reference, None, first + FRAMES);
        assert!(expected[first..].iter().any(|p| p[0] != 0.0));
        assert_same(&out[wait..wait + first + FRAMES], &expected);
    }
}

#[test]
fn a_committed_launch_keeps_its_start_when_the_only_slot_goes_away() {
    for reverse in [false, true] {
        for (remove, stop) in [(false, false), (true, false), (true, true)] {
            let pages = room(32);
            let (mut band, frames) = six(&pages, reverse);
            let song = band.project.song(RATE).unwrap();
            let scene = band.project.scene(0).unwrap();
            let setup = Setup {
                ahead: 2400,
                warm_up: Some(480_000),
                engine: headless::Which::Live,
                ..Setup::default()
            };
            let mut starts = cache(&band, &song, &pages);
            starts.at_rest(&song, q(0, 1), None);
            pages.work();
            let (mut player, mut stage) = Player::live(song, band.rig(), setup).unwrap();
            let wait = player.wait().get() as usize;
            let first = 144_000 + wait;
            let mut out = vec![[0.; 2]; first + FRAMES];
            for (i, block) in out.chunks_mut(256).enumerate() {
                if i == 1 {
                    if stop {
                        let halt = model::Scene(vec![model::Action::Stop]);
                        let early = player.launch(&halt, Quantize::Beats(1)).unwrap();
                        assert_eq!(early.position, q(1, 1));
                    }
                    let launch = player.launch(&scene, Quantize::Bar).unwrap();
                    assert_eq!(launch.position, q(4, 1));
                }
                if i == 2 {
                    slower(&mut band);
                    if remove {
                        band.project.scenes.remove(0);
                    }
                    let edited = band.project.song(RATE).unwrap();
                    starts = cache(&band, &edited, &pages);
                    player.edit(edited).unwrap();
                }
                player.keep_up().unwrap();
                starts.playing(&player);
                if i < 8 {
                    pages.work();
                }
                stage.play(block);
            }
            assert_eq!(player.health(), engine::Health::default());
            assert!(out[..first].iter().flatten().all(|s| *s == 0.0));
            assert_eq!(
                band.sounds[0].1.missed(),
                0,
                "remove {remove}, reverse {reverse}, stop {stop}"
            );
            let expected =
                (192_000..192_000 + FRAMES).map(|i| frames[if reverse { 479_999 - i } else { i }]);
            assert_same(&out[first..], &ramp(expected.collect()));
        }
    }
}

#[test]
fn a_clip_with_no_slot_or_launch_keeps_no_pages() {
    let pages = room(32);
    let (mut band, _) = six(&pages, false);
    band.project.scenes.remove(0);
    let song = band.project.song(RATE).unwrap();
    cache(&band, &song, &pages).at_rest(&song, q(0, 1), None);
    pages.work();
    assert!(!band.sounds[0].1.has(144_000..144_001));
}
