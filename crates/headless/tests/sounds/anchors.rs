//! Follow a recording across sources, clocks, edits and outputs.
//! Expected addresses come from the score, never from its clock.

#[path = "anchors/stretch.rs"]
mod stretch;

use super::{
    Band, Dice, Frame, Id, Project, RATE, Session, SessionError, Setup, Stand, Which, ages,
    assert_same, bits, long, q,
};
use headless::export;
use project::{Anchor, BeatMap, Exact, Region, Row, Slot, TempoPoint};
use sound::{PAGE, Pages, Sound};

fn band(file: Sound, rate: u32, centre: u64) -> Band {
    let mut band = Band::new(1, vec![file]);
    band.project.sounds[0].frames = 120_000;
    band.project.sounds[0].rate = rate;
    let clip = band.clip(0, 4);
    let map = BeatMap {
        id: Id::new(),
        rate,
        points: vec![
            Anchor::new(q(0, 1), 0),
            Anchor::new(q(2, 1), centre),
            Anchor::new(q(4, 1), 96_000),
        ],
        ..BeatMap::default()
    };
    let reading = &mut band.project.clips[0].sounds[0].reading;
    reading.map = Some(map.id);
    reading.to = Some(Exact::whole(4));
    band.project.maps.push(map);
    band.place(0, clip, q(0, 1), q(4, 1));
    band
}

fn ramp(band: &mut Band) {
    band.project.speed = q(60, 1);
    band.project.tempos = vec![
        TempoPoint {
            at: q(0, 1),
            speed: q(60, 1),
            ramp: true,
        },
        TempoPoint {
            at: q(4, 1),
            speed: q(180, 1),
            ramp: false,
        },
    ];
}

fn split(band: &mut Band) {
    let cuts = &mut band.project.clips[0].sounds;
    let mut second = cuts[0].clone();
    second.number = 2;
    second.at = q(2, 1);
    if cuts[0].reading.backwards {
        cuts[0].reading.from = Exact::whole(2);
        second.reading.to = Some(Exact::whole(2));
    } else {
        cuts[0].reading.to = Some(Exact::whole(2));
        second.reading.from = Exact::whole(2);
    }
    cuts.push(second);
}

fn verify(band: &Band, expected: &[Frame]) {
    let mut live = Stand::new(band);
    live.play(expected.len().div_ceil(480));
    assert_same(&live.song()[..expected.len()], expected);
    for engine in [Which::Live, Which::Reference] {
        assert_same(&band.heard(engine, None, expected.len()), expected);
    }
    let song = band.project.song(RATE).expect("a song");
    let result = export(&song, band.rig(), q(4, 1)).expect("an export");
    assert_same(&result.mix[..expected.len()], expected);
    assert_same(&result.stems[0][..expected.len()], expected);
}

#[test]
fn unity_forwards_and_mirrored_reads_the_original_bits() {
    let noise = Dice(901).noise(120_000);
    let pcm = &noise.whole().unwrap()[..96_000];
    let mut track = band(noise.clone(), RATE, 48_000);
    verify(&track, pcm);
    track.project.clips[0].sounds[0].reading.backwards = true;
    let backwards = pcm.iter().rev().copied().collect::<Vec<_>>();
    split(&mut track);
    verify(&track, &backwards);
}

#[test]
fn moving_an_anchor_keeps_a_split_inaudible_on_a_ramp() {
    for reverse in [false, true] {
        let mut track = band(Dice(502).noise(120_000), RATE, 50_000);
        track.project.clips[0].sounds[0].reading.backwards = reverse;
        ramp(&mut track);
        let whole = track.heard(Which::Reference, None, 96_000);
        assert!(
            whole
                .chunks(512)
                .all(|chunk| chunk.iter().any(|s| s[0].abs() > 0.05))
        );
        split(&mut track);
        track.project = Project::from_text(&track.project.to_text()).unwrap();
        verify(&track, &whole);
    }
}

#[test]
fn a_changed_tempo_keeps_the_beat_and_a_seek_uses_the_same_curve() {
    let signal = Dice(7).noise(120_000);
    let source = signal.whole().unwrap();
    let mut track = band(signal.clone(), RATE, 48_000);
    track.project.tempos.push(TempoPoint {
        at: q(2, 1),
        speed: q(60, 1),
        ramp: false,
    });
    let heard = track.heard(Which::Live, None, 144_000);
    assert_same(&heard[..48_000], &source[..48_000]);
    // A guard impulse in the second half marks the requested position.
    let mut impulse = vec![[0.0; 2]; 120_000];
    impulse[60_000] = [0.8, -0.5];
    track.sounds[0].1 = Sound::new(RATE, impulse);
    let played = track.heard(Which::Reference, None, 144_000);
    assert_eq!(peak(&played), 72_000);
    track.sounds[0].1 = signal;
    ramp(&mut track);
    let all = track.heard(Which::Reference, None, 96_000);
    for engine in [Which::Live, Which::Reference] {
        let song = track.project.song(RATE).unwrap();
        let setup = Setup {
            from: q(3, 1),
            engine,
            ..Setup::default()
        };
        let first = usize::try_from(song.tempo().frame_at(q(3, 1)).unwrap().get()).unwrap();
        let mut playing = Session::new(song, track.rig(), setup).unwrap();
        let wait = playing.wait().get() as usize;
        for _ in 0..20 {
            playing.render(256).unwrap();
        }
        assert_same(
            &playing.heard()[wait + 64..wait + 1024],
            &all[first + 64..first + 1024],
        );
    }
}

fn peak(frames: &[Frame]) -> usize {
    let by = |a: &(_, &Frame), b: &(_, &Frame)| a.1[0].abs().total_cmp(&b.1[0].abs());
    frames.iter().enumerate().max_by(by).expect("some sound").0
}

#[test]
fn a_launched_recording_keeps_its_beat_through_capture_at_a_return() {
    let mut track = band(Dice(77).noise(120_000), RATE, 48_000);
    track.project.tracks[0].placements.clear();
    track.project.scenes.push(Row {
        slots: vec![Slot::Clip(0)],
        ..Row::default()
    });
    track.project.tempos.push(TempoPoint {
        at: q(2, 1),
        speed: q(60, 1),
        ramp: false,
    });
    track.project.region = Region {
        at: q(1, 1),
        length: q(2, 1),
        on: true,
    };
    let (player, heard) = ages::play(&track, 670, true);
    let source = track.sounds[0].1.whole().unwrap();
    // At 96,000 the song returns to 1. The recording has played
    // exactly one beat since launch, despite its age of 48,000.
    assert_same(&heard[96_000..120_000], &source[24_000..48_000]);
    let full = player.capture(q(5, 1)).unwrap();
    let single = player.take(q(5, 1)).unwrap();
    for (take, first, end) in [(&full, 96_000, q(5, 1)), (&single, 24_000, q(3, 1))] {
        let saved = track
            .project
            .try_with_recorded(take, &std::collections::HashMap::new())
            .unwrap();
        let again = Project::from_text(&saved.to_text()).unwrap();
        assert_eq!(again.maps, track.project.maps);
        let result = export(&again.song(RATE).unwrap(), track.rig(), end).unwrap();
        for out in [&result.mix, &result.stems[0]] {
            assert_same(&out[first + 64..first + 24_000], &source[24_064..48_000]);
        }
    }
}

#[test]
fn a_paged_original_at_a_different_rate_matches_memory() {
    let source = Dice(33).noise(120_000);
    let pcm = source.whole().unwrap();
    let pages = Pages::new(4 * PAGE * size_of::<Frame>());
    for reverse in [false, true] {
        let mut track = band(long::in_memory(96_000, pcm), 96_000, 50_000);
        track.project.clips[0].sounds[0].reading.backwards = reverse;
        ramp(&mut track);
        let expected = track.heard(Which::Reference, None, 96_000);
        assert_ne!(peak(&expected), 0);
        track.sounds[0].1 = long::on_disk(96_000, pcm, &pages);
        for engine in [Which::Reference, Which::Live] {
            assert_same(&track.heard(engine, None, 96_000), &expected);
        }
        let result = export(&track.project.song(RATE).unwrap(), track.rig(), q(4, 1)).unwrap();
        assert_same(&result.mix[..96_000], &expected);
        assert_eq!(track.sounds[0].1.original(96_000).unwrap().missed(), 0);
    }
}

#[test]
fn a_missing_page_cannot_leak_a_partial_convolution() {
    let signal = Dice(5).noise(120_000);
    let mut track = band(signal.clone(), RATE, 49_000);
    let expected = track.heard(Which::Reference, None, 48_000);
    let pages = Pages::new(30 * PAGE * size_of::<Frame>());
    track.sounds[0].1 = long::on_disk(RATE, signal.whole().unwrap(), &pages);
    let mut live = Stand::new(&track);
    live.play(100);
    let heard = live.song();
    assert_same(&heard[..6_000], &expected[..6_000]);
    assert!(track.sounds[0].1.missed() > 0);
    assert!(
        heard[10_000..]
            .iter()
            .any(|s| s.map(f32::to_bits) == [0; 2])
    );
    let wrong = bits(heard)
        .into_iter()
        .zip(bits(&expected))
        .position(|(a, b)| a != b && a != [0; 2]);
    assert_eq!(wrong, None);
}

#[test]
fn the_speed_limit_is_audible_as_silence_and_export_refuses_it() {
    let mut track = band(Dice(6).noise(120_000), RATE, 48_000);
    track.project.maps[0].points[1].beat = q(1, 8);
    let mut live = Stand::new(&track);
    live.play(12);
    let id = track.sounds[0].0.get();
    assert_eq!(*live.player.too_fast(), [id].into());
    assert!(
        live.song()[..3_000]
            .iter()
            .all(|s| s.map(f32::to_bits) == [0; 2])
    );
    assert!(live.song()[3_000..].iter().any(|s| s[0].abs() > 0.01));
    let result = export(&track.project.song(RATE).unwrap(), track.rig(), q(4, 1));
    assert!(matches!(result,Err(SessionError::TooFast(sound)) if sound==id));
}

fn join(track: &mut Band, outgoing: bool, incoming: bool) {
    let cuts = &mut track.project.clips[0].sounds;
    let mut next = cuts[0].clone();
    next.number = 2;
    next.at = q(1, 1);
    next.reading.backwards = true;
    next.reading.fade_in = Exact::new(1, 2).expect("half a second");
    if !outgoing {
        cuts[0].reading.map = None;
        cuts[0].reading.to = Some(Exact::whole(96_000));
    }
    if !incoming {
        next.reading.map = None;
        next.reading.to = Some(Exact::whole(96_000));
    }
    next.crossfade = Some(Box::new(project::Crossfade {
        reading: cuts[0].reading.clone(),
        before: q(1, 1),
        unknown: project::Settings::new(),
    }));
    cuts.push(next);
}

#[test]
fn either_clock_of_a_join_can_follow_and_an_edit_recovers_both() {
    let file = Dice(900).noise(120_000);
    let pcm = file.whole().unwrap();
    for (old, new) in [(true, true), (true, false), (false, true)] {
        let mut track = band(file.clone(), RATE, 48_000);
        join(&mut track, old, new);
        let plain = track.heard(Which::Reference, None, 96_000);
        assert_same(&plain[..24_001], &pcm[..24_001]);
        let backwards = pcm[24_000..=72_000]
            .iter()
            .rev()
            .copied()
            .collect::<Vec<_>>();
        assert_same(&plain[47_999..], &backwards);
        let index = 24_000 + 8_000;
        let expected = |side: usize| {
            let a = f64::from(pcm[index][side]);
            let b = f64::from(pcm[95_999 - 8_000][side]);
            a + (b - a) * (8_000.0 / 23_999.0)
        };
        for (side, &sample) in plain[index].iter().enumerate() {
            assert!((f64::from(sample) - expected(side)).abs() < 1.0e-7);
        }
        track.project.maps[0].points[1].frame = 51_000;
        ramp(&mut track);
        let expected = track.heard(Which::Reference, None, 96_000);
        verify(&track, &expected);
        let mut stage = Stand::new(&track);
        stage.play(80);
        track.project.apply(&project::Edit::AddTrack);
        stage.change(&track);
        stage.play(125);
        assert_same(&stage.song()[..96_000], &expected);
    }
}

#[test]
fn fades_last_seconds_and_end_on_the_played_beat() {
    let mut track = band(Sound::new(RATE, vec![[0.25; 2]; 120_000]), RATE, 48_000);
    let reading = &mut track.project.clips[0].sounds[0].reading;
    reading.fade_in = Exact::new(241, 48_000).unwrap();
    reading.fade_out = Exact::new(241, 48_000).unwrap();
    reading.to = Some(Exact::whole(3));
    track.project.tempos.push(TempoPoint {
        at: q(2, 1),
        speed: q(60, 1),
        ramp: false,
    });
    // Three heard beats take two seconds. The pressure on the
    // first fade and final fade is half at exactly 120 frames.
    for engine in [Which::Live, Which::Reference] {
        let heard = track.heard(engine, None, 96_256);
        assert_eq!(heard[120].map(f32::to_bits), [0.125_f32.to_bits(); 2]);
        assert!((heard[95_879][0] - 0.125).abs() < 1.0e-6);
        assert!(
            heard[95_999..]
                .iter()
                .all(|f| f.map(f32::to_bits) == [0; 2])
        );
    }
}

#[test]
fn an_interior_anchor_edit_replaces_the_curve_at_the_first_free_frame() {
    for reverse in [false, true] {
        let mut track = band(Dice(902).noise(120_000), RATE, 48_000);
        track.project.clips[0].sounds[0].reading.backwards = reverse;
        let before = track.heard(Which::Reference, None, 96_000);
        let mut live = Stand::new(&track);
        live.play(43);
        // The last handover was just before block 43, two blocks
        // ahead on this rig. No sound at or after 21,120 was told.
        let at = 42 * 480 + 960;
        let mut draft = track.project.beat_anchors(0, 0).unwrap();
        draft.set(1, q(2, 1), 52_500).unwrap();
        track.project.apply(&draft.edit().unwrap());
        let after = track.heard(Which::Reference, None, 96_000);
        assert_ne!(bits(&before[at..=at]), bits(&after[at..=at]));
        // There is no new file or window to load. The running rig
        // already has everything the new clock can ask it for.
        live.player.edit(track.project.song(RATE).unwrap()).unwrap();
        live.play(165);
        assert_same(&live.song()[..at], &before[..at]);
        assert_same(&live.song()[at..96_000], &after[at..96_000]);
    }
}

#[test]
fn a_split_after_a_finished_crossfade_makes_no_second_fade() {
    let mut track = band(Dice(321).noise(120_000), RATE, 52_500);
    join(&mut track, true, true);
    let whole = track.heard(Which::Reference, None, 96_000);
    let cuts = &mut track.project.clips[0].sounds;
    // At song beat 3 the reversed second cut has reached recording
    // beat 2. Its crossfade finished one whole beat earlier.
    let mut last = cuts[1].clone();
    last.number = 3;
    last.at = q(3, 1);
    last.reading.to = Some(Exact::whole(2));
    last.reading.fade_in = Exact::ZERO;
    last.crossfade = None;
    cuts.push(last);
    verify(&track, &whole);
}

fn across_return(outgoing: bool, incoming: bool, launch: bool) -> Band {
    let mut track = band(Dice(228).noise(120_000), RATE, 48_000);
    // Both origins precede the seam. The written fade lasts through it.
    let cut = &mut track.project.clips[0].sounds[0];
    let mut old = cut.reading.clone();
    old.backwards = true;
    if !outgoing {
        old.map = None;
        old.to = Some(Exact::whole(96_000));
    }
    if !incoming {
        cut.reading.map = None;
        cut.reading.to = Some(Exact::whole(96_000));
    }
    cut.reading.fade_in = Exact::new(65_537, 48_000).expect("more than a second");
    cut.crossfade = Some(Box::new(project::Crossfade {
        reading: old,
        before: q(1, 2),
        unknown: project::Settings::new(),
    }));
    if launch {
        track.project.tracks[0].placements.clear();
        track.project.scenes.push(Row {
            slots: vec![Slot::Clip(0)],
            ..Row::default()
        });
    }
    track.project.tempos.push(TempoPoint {
        at: q(2, 1),
        speed: q(60, 1),
        ramp: false,
    });
    track.project.region = Region {
        at: q(1, 1),
        length: q(2, 1),
        on: true,
    };
    track
}

fn replay(track: &Band, song: &model::Song, single: bool) -> headless::Export {
    let saved = track
        .project
        .try_with_recorded(song, &std::collections::HashMap::new())
        .expect("a capture");
    let opened = Project::read(&saved.to_text()).expect("a song");
    assert!(opened.mended.is_empty(), "{:?}", opened.mended);
    let end = if single { q(3, 1) } else { q(5, 1) };
    export(&opened.project.song(RATE).expect("clock"), track.rig(), end).expect("export")
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "round each reference blend once to a sample"
)]
fn check_return(outgoing: bool, incoming: bool, launch: bool) {
    let track = across_return(outgoing, incoming, launch);
    let (player, live) = ages::play(&track, 660, launch);
    let full = player.capture(q(5, 1)).expect("full performance");
    let whole = replay(&track, &full, false);
    assert_same(&whole.mix[..168_000], &live[..168_000]);
    let pass = player.take(q(5, 1)).expect("one pass");
    let single = replay(&track, &pass, true);
    // At the return, one quarter of a launched recording has taken
    // 48,000 frames. The other side began half a quarter earlier.
    // A pass entered from silence also has the 64-frame safety fade.
    let pcm = track.sounds[0].1.whole().expect("original");
    let age = if launch { 48_000 } else { 24_000 };
    let old_age = if outgoing { 36_000 } else { age + 12_000 };
    let new_age = if incoming { 24_000 } else { age };
    let first: Vec<Frame> = (0..128_u8)
        .map(|i| {
            let n = usize::from(i);
            let g = f64::from(u16::try_from(age + n).expect("in the fade")) / 65_536.0;
            let level = if launch && i < 64 {
                f32::from(i + 1) / 64.0
            } else {
                1.0
            };
            std::array::from_fn(|side| {
                let a = f64::from(pcm[95_999 - old_age - n][side]);
                let b = f64::from(pcm[new_age + n][side]);
                (a * (1.0 - g) + b * g) as f32 * level
            })
        })
        .collect();
    for result in [&single.mix, &single.stems[0]] {
        assert_same(&result[24_000..24_128], &first);
        assert_same(&result[24_064..96_000], &live[96_064..168_000]);
    }
    assert_same(&whole.stems[0][..168_000], &live[..168_000]);
}

#[test]
fn both_beat_clocks_and_the_crossfade_in_seconds_survive_capture() {
    for launch in [true, false] {
        check_return(true, true, launch);
    }
}

#[test]
fn a_crossfade_into_a_beat_clock_keeps_its_fixed_outgoing_side_at_capture() {
    for launch in [true, false] {
        check_return(false, true, launch);
    }
}

#[test]
fn a_crossfade_from_a_beat_clock_keeps_its_fixed_incoming_side_at_capture() {
    for launch in [true, false] {
        check_return(true, false, launch);
    }
}

#[test]
fn chance_repeats_a_mapped_crossfade_across_loop_returns_without_changing_a_sample() {
    let file = Dice(422).noise(120_000);
    let mut track = band(file, RATE, 48_000);
    join(&mut track, true, false);
    let clip = &mut track.project.clips[0];
    clip.id = Id::numbered(41);
    clip.notes.push(project::Note {
        key: 60,
        number: 17,
        chance: 500,
        length: q(1, 2),
        ..project::Note::default()
    });
    clip.numbers = 17;
    track.project.tracks[0].placements.clear();
    track.project.scenes.push(Row {
        slots: vec![Slot::Clip(0)],
        ..Row::default()
    });
    track.project.tempos.push(TempoPoint {
        at: q(2, 1),
        speed: q(60, 1),
        ramp: false,
    });
    track.project.region = Region {
        at: q(1, 1),
        length: q(2, 1),
        on: true,
    };

    // Launch at beat two. Every four-beat turn crosses the loop twice,
    // with an outgoing mapped file and an incoming reversed window.
    let (player, heard) = ages::play(&track, 3000, true);
    let end = q(22, 1);
    assert_eq!(heard.len(), 768_000);
    let first = &heard[48_000..192_000];
    assert!(first.iter().filter(|f| f[0] != 0.).count() > 70_000);
    let full = player.capture(end).unwrap();
    let saved = track
        .project
        .try_with_recorded(&full, &std::collections::HashMap::new())
        .unwrap();
    let after = Project::from_text(&saved.to_text()).unwrap();
    assert_eq!(after.maps, track.project.maps);
    let out = export(&after.song(RATE).unwrap(), track.rig(), end).unwrap();
    assert_same(&out.mix, &heard);
    assert_same(&out.stems[0], &heard);
    let placements = &after.tracks[0].placements;
    // Source 41 launched at 2, note 17, with two returns per turn.
    // The specified draws are 606, 301, 180, 873 and 296.
    assert_eq!(placements.len(), 5);
    for (i, hits) in [0, 1, 1, 0, 1].into_iter().enumerate() {
        let p = &placements[i];
        assert_eq!(p.at, q(2 + 4 * i64::try_from(i).unwrap(), 1));
        assert_eq!(p.length, q(4, 1));
        let c = &after.clips[p.clip as usize];
        assert_eq!(c.notes.len(), hits);
        assert!(c.notes.iter().all(|n| n.chance == 1000));
        assert_eq!(c.sounds.len(), 2);
        assert_eq!(c.sounds[0].reading.map, Some(track.project.maps[0].id));
        assert!(c.sounds[1].reading.backwards);
        assert!(c.sounds[1].crossfade.is_some());
    }
}
