//! The same sound heard across a loop, written straight through, or
//! brought back to one pass. Expected frames are worked out here by hand.

use model::Song;
use project::{Exact, Note, Project, Reading, Region, Row, Slot, TempoPoint};
use sound::{Recording, Sound, write};

use super::{
    Band, Dice, Frame, Player, Quantize, RATE, Setup, Which, assert_same, between, lasts, q,
};

fn prepared() -> Sound {
    let original = Dice(4).noise(360_000);
    Recording::read(&write(96_000, original.whole().expect("it is in memory")))
        .expect("WAV")
        .at(RATE)
        .expect("conversion to 48 kHz")
}

fn band(source: Sound, launch: bool, steady: bool) -> Band {
    let mut band = Band::new(1, vec![source]);
    band.project.sounds[0].frames = 360_000;
    band.project.sounds[0].rate = 96_000;
    let clip = band.clip(0, 4);
    let cut = &mut band.project.clips[0].sounds[0];
    cut.reading.from = Exact::whole(11);
    cut.unknown.insert("mic".into(), "left".into());
    let mut fields = project::Settings::new();
    fields.insert("string".into(), 3.into());
    // The cut has the 1.
    band.project.clips[0].notes.push(Note {
        number: 2,
        length: q(4, 1),
        key: 60,
        extra: project::NoteExtra::with_fields(fields),
        ..Note::default()
    });
    if launch {
        band.project.scenes.push(Row {
            slots: vec![Slot::Clip(clip)],
            ..Row::default()
        });
    } else {
        band.place(0, clip, q(0, 1), q(4, 1));
    }
    if steady {
        band.project.speed = q(126, 1);
    } else {
        band.project.tempos.push(TempoPoint {
            at: q(2, 1),
            speed: q(60, 1),
            ramp: false,
        });
    }
    band.project.region = Region {
        at: q(1, 1),
        length: q(2, 1),
        on: true,
    };
    band
}

pub(super) fn play(band: &Band, blocks: usize, launch: bool) -> (Player, Vec<Frame>) {
    let setup = Setup {
        from: q(0, 1),
        ahead: RATE / 20,
        warm_up: Some(RATE * 10),
        engine: Which::Live,
        looping: band.project.looping(),
    };
    let song = band.project.song(RATE).expect("playable project");
    let (mut player, mut stage) = Player::live(song, band.rig(), setup).expect("live player");
    let mut out = vec![];
    for block in 0..blocks {
        player.keep_up().expect("ready for the next block");
        if launch && block == 125 {
            let scene = band.project.scene(0).expect("one scene");
            let launch = player.launch(&scene, Quantize::Beats(1)).expect("a launch");
            assert_eq!(launch.position, q(2, 1));
        }
        let mut buf = [[0.; 2]; 256];
        stage.play(&mut buf);
        out.extend(buf);
    }
    assert_eq!(player.wait().get(), 0);
    assert_eq!(player.health(), engine::Health::default());
    (player, out)
}

fn reopened(project: &Project, song: &Song) -> Project {
    let saved = project
        .try_with_recorded(song, &std::collections::HashMap::new())
        .expect("a captured project");
    let after = Project::from_text(&saved.to_text()).expect("a saved project");
    let said = |song: &Project| -> serde_json::Value {
        serde_json::from_str(&song.to_text()).expect("a file")
    };
    let first = &said(project)["clips"][0];
    let clips = &said(&after)["clips"];
    assert_eq!(&clips[0], first);
    for (clip, notes) in clips.as_array().expect("clips").iter().zip(&after.clips) {
        let (cut, was) = (&clip["sounds"][0], &first["sounds"][0]);
        // Both 11 and 12 round to 6 at the playback rate.
        let has_end = project.clips[0].sounds[0].reading.to.is_some();
        let from = if has_end && was.get("join").is_none() {
            "33"
        } else {
            "11"
        };
        assert_eq!(cut["reading"]["from"], from);
        assert_eq!(cut["reading"], was["reading"]);
        // Where it lies over the other can change at the return of a loop.
        for part in ["reading", "mic"] {
            assert_eq!(cut["join"][part], was["join"][part]);
        }
        assert_eq!(notes.sounds[0].unknown, project.clips[0].sounds[0].unknown);
        assert_eq!(notes.notes, project.clips[0].notes);
    }
    after
}

#[test]
fn both_clocks_keep_the_original_source_frame_and_edited_age() {
    let source = prepared();
    // At 126 BPM exact quarter lengths are 160000/7 frames. The first
    // three beats land at 22858, 45715, 68572. With a step to 60 on
    // beat two they land at 24000, 48000, 96000.
    for (steady, blocks, first, seam, old, launched) in [
        (false, 660, 24_000, 96_000, 24_000, 48_000),
        (true, 448, 22_858, 68_572, 22_858, 22_857),
    ] {
        for launch in [false, true] {
            let mut band = band(source.clone(), launch, steady);
            let age = if launch { launched } else { old };
            let expected =
                &source.whole().expect("it is in memory")[6 + age..6 + age + seam - first + 64];
            check(&band, blocks, launch, first, seam, expected);

            // After a half-beat crop at 126 BPM the original begins at beat
            // 3/2 (frame 34286) or -1/2 (frame -11428) on the Arrangement.
            let age = if steady { 34_286 } else { age + 12_000 };
            band.project.clips[0].sounds[0].offset = q(1, 2);
            let expected =
                &source.whole().expect("it is in memory")[6 + age..6 + age + seam - first + 64];
            check(&band, blocks, launch, first, seam, expected);

            // From 16.5 to 145,016.5 frames of 48 kHz, which are 17 and 145,017.
            let reading = &mut band.project.clips[0].sounds[0].reading;
            let mut fields = reading.unknown.clone();
            fields.insert("curve".into(), "custom".into());
            *reading = Reading {
                backwards: true,
                fade_in: lasts(65_537),
                unknown: fields,
                ..between(reading.sound, 33, 290_033)
            };
            let expected: Vec<_> = (age..age + seam - first + 64)
                .map(|i| {
                    let gain = u16::try_from(i).map_or(1.0, |i| f32::from(i) / 65_536.0);
                    source.whole().expect("it is in memory")[145_016 - i]
                        .map(|sample| sample * gain)
                })
                .collect();
            check(&band, blocks, launch, first, seam, &expected);
        }
    }
}

fn check(band: &Band, blocks: usize, launch: bool, first: usize, seam: usize, expected: &[Frame]) {
    let (player, out) = play(band, blocks, launch);
    let full = player.capture(q(5, 1)).expect("all passes");
    let straight = headless::export(&full, band.rig(), q(5, 1)).expect("a performance export");
    let heard = player.heard().expect("the heard frame").max(player.from());
    let position = player
        .performance()
        .route()
        .quarters_at(heard)
        .expect("the heard beat");
    assert!(position > q(5, 1) && position < q(6, 1));
    let take = player.take(position).expect("one pass");
    let file = headless::export(&take, band.rig(), q(3, 1)).expect("a take export");
    let saved = reopened(&band.project, &take);
    let again = headless::export(
        &saved.song(RATE).expect("a reopened take"),
        band.rig(),
        q(3, 1),
    )
    .expect("the saved take export");
    // The launch runs on across the seam. In the one-pass take it
    // comes in from silence. The Arrangement is the other way round.
    let (expected, tail) = expected.split_at(seam - first);
    let (mut whole, mut one) = (expected.to_vec(), expected.to_vec());
    for i in 0..64_u8 {
        let up = f32::from(i + 1) / 64.0;
        let j = usize::from(i);
        for side in 0..2 {
            let start = expected[j][side] * up;
            if launch {
                one[j][side] = start;
            } else {
                whole[j][side] = start + tail[j][side] * (1.0 - up);
            }
        }
    }
    for frames in [&out, &straight.mix, &straight.stems[0]] {
        assert_same(&frames[seam..seam + expected.len()], &whole);
    }
    for frames in [&file.mix, &file.stems[0], &again.mix, &again.stems[0]] {
        assert_same(&frames[first..first + expected.len()], &one);
    }
    assert_same(&straight.mix[..seam], &out[..seam]);
    {
        let all = reopened(&band.project, &full);
        let after = headless::export(
            &all.song(RATE).expect("all passes reopened"),
            band.rig(),
            q(5, 1),
        )
        .expect("the saved export");
        assert_same(
            &after.mix[..seam + expected.len()],
            &out[..seam + expected.len()],
        );
    }
}

#[test]
fn only_the_turn_that_needs_a_new_offset_loses_its_link() {
    use model::{NoteEvent, Performance};
    use timing::Occurrence;
    let mut band = band(prepared(), true, false);
    band.project.clips[0].length = q(2, 1);
    band.project.clips[0].notes[0].length = q(2, 1);
    let (player, _) = play(&band, 660, true);
    let takes = player.takes(q(5, 1)).unwrap();
    let take = &takes[1].song;
    assert_eq!(take.clips().len(), 2);
    let saved = reopened(&band.project, take);
    let placed = &saved.tracks[0].placements;
    assert_eq!(placed.len(), 2);
    assert_eq!((placed[0].clip, placed[1].clip), (1, 0));
    assert_eq!(saved.scenes[0].slots[0], Slot::Clip(0));
    let original = &band.project.clips[0];
    assert_eq!(saved.clips[0].id, original.id);
    let replay = saved.song(RATE).unwrap();
    let mut performance = Performance::new(&replay);
    let at = Occurrence::new;
    let events = performance.play(&replay, 0, at(96_001)).unwrap();
    let (on, off) = (NoteEvent::on(60), NoteEvent::off(60));
    assert_eq!(
        events.notes,
        [
            (at(24_000), on),
            (at(48_000), off),
            (at(48_000), on),
            (at(96_000), off)
        ]
    );
}

#[test]
fn an_overdub_must_not_change_the_clock_of_a_sound_already_playing() {
    use model::{NoteEvent, Performance};
    use timing::{Latency, Occurrence};
    let source = prepared();
    for launch in [true, false] {
        let mut band = band(source.clone(), launch, false);
        band.project.clips[0].notes.clear();
        let song = band.project.song(RATE).unwrap();
        let mut performance = Performance::new(&song)
            .in_loop(band.project.looping().unwrap())
            .unwrap();
        if launch {
            performance
                .commit(&song, &band.project.scene(0).unwrap(), q(2, 1))
                .unwrap();
        }
        // Launch starts before the new overdub clip at played beat four.
        // The Arrangement comes back in after the earlier overdub clip starts.
        let at = if launch { 121_000 } else { 97_000 };
        performance.press(0, Occurrence::new(at), Latency::ZERO, NoteEvent::on(64));
        performance.press(
            0,
            Occurrence::new(at + 256),
            Latency::ZERO,
            NoteEvent::off(64),
        );
        let take = performance.take(&song, q(5, 1)).unwrap();
        let saved = band
            .project
            .try_with_recorded(&take, &std::collections::HashMap::new())
            .unwrap();
        let saved = Project::from_text(&saved.to_text()).unwrap();
        let again = headless::export(&saved.song(RATE).unwrap(), band.rig(), q(3, 1)).unwrap();
        let age = if launch { 72_000 } else { 48_000 };
        assert_same(
            &again.mix[48_128..49_128],
            &source.whole().expect("it is in memory")[6 + age + 128..6 + age + 1_128],
        );
    }
}

#[test]
fn an_unchanged_arrangement_still_holds_its_note_through_both_seams() {
    use model::{NoteEvent, Performance};
    use timing::Occurrence;
    let mut band = band(prepared(), false, true);
    let cut = &mut band.project.clips[0].sounds[0];
    cut.at = q(7, 4);
    cut.offset = q(3, 4);
    let song = band.project.song(RATE).unwrap();
    let performance = Performance::new(&song)
        .in_loop(band.project.looping().unwrap())
        .unwrap();
    let passes = performance.takes(&song, q(5, 1)).unwrap();
    let saved = reopened(&band.project, &passes[1].song);
    let again = saved.song(RATE).unwrap();
    let at = Occurrence::new;
    let played = Performance::new(&again)
        .play(&again, 0, at(96_001))
        .unwrap();
    assert_eq!(
        played.notes,
        [(at(0), NoteEvent::on(60)), (at(91_429), NoteEvent::off(60))]
    );
}

#[test]
fn a_saved_full_performance_uses_the_unrolled_tempo() {
    let band = band(prepared(), false, false);
    let (player, _) = play(&band, 660, false);
    let full = player.capture(q(5, 1)).unwrap();
    let saved = reopened(&band.project, &full);
    let reopened = saved.song(RATE).unwrap();
    assert_eq!(full.tempo().frame_at(q(5, 1)).unwrap().get(), 168_000);
    assert_eq!(reopened.tempo().frame_at(q(5, 1)).unwrap().get(), 168_000);
}

fn joined(launch: bool) -> Band {
    let mut band = band(prepared(), launch, false);
    let cut = &mut band.project.clips[0].sounds[0];
    cut.reading.to = Some(Exact::whole(320_011));
    cut.reading.fade_in = lasts(65_537);
    let mut other = project::Crossfade {
        reading: Reading {
            backwards: true,
            ..between(cut.reading.sound, 0, 318_000)
        },
        before: q(1, 2),
        unknown: project::Settings::new(),
    };
    other.unknown.insert("mic".into(), "right".into());
    cut.crossfade = Some(Box::new(other));
    band
}

#[test]
#[expect(
    clippy::cast_possible_truncation,
    reason = "one rounding at the stereo output"
)]
fn the_two_file_origins_are_corrected_independently_on_a_loop_return() {
    // The extra half beat is still 12,000 frames. Only the last beat
    // of the loop has slowed to 60. B begins at frame 6, A at 158,999.
    for (launch, start) in [(false, 24_000), (true, 48_000)] {
        let band = joined(launch);
        let source = band.sounds[0].1.whole().expect("it is in memory");
        let expected: Vec<_> = (start..start + 72_064)
            .map(|age| {
                let g = u16::try_from(age).map_or(1.0, |i| f64::from(i) / 65_536.0);
                std::array::from_fn(|side| {
                    let new = f64::from(source[6 + age][side]);
                    let old = f64::from(source[158_999 - 12_000 - age][side]);
                    (old * (1.0 - g) + new * g) as f32
                })
            })
            .collect();
        check(&band, 660, launch, 24_000, 96_000, &expected);
    }
}

#[test]
fn the_new_sound_starts_on_the_return_but_the_old_one_is_already_playing() {
    let mut band = joined(false);
    band.project.clips[0].sounds[0].at = q(1, 1);
    band.project.clips[0].sounds[0].length = Some(q(1, 1));
    let (player, out) = play(&band, 660, false);
    let first = band.sounds[0].1.whole().expect("it is in memory")[158_999 - 12_000];
    assert_eq!(out[96_000], first);
    let full = player.capture(q(5, 1)).expect("all passes");
    let saved = reopened(&band.project, &full);
    let file = headless::export(&saved.song(RATE).unwrap(), band.rig(), q(5, 1)).unwrap();
    assert_eq!(file.mix[96_000], first);
    assert_same(&file.mix, &out[..168_000]);
}
