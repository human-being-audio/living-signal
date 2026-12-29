//! A join is a change to the selected music, even if the files and
//! the source clips occur elsewhere. The two placements stay editable.
use project::{
    Clip, Cut, Exact, History, Id, Note, Placement, Project, Reading, Row, Slot, Sound, Track,
};
use serde_json::json;
use std::path::Path;
use timing::Quarters;

const RATE: u32 = 48_000;
fn q(n: i64, d: u32) -> Quarters {
    Quarters::new(n, d).expect("a simple fraction")
}

fn part(n: u64, d: u64) -> Exact {
    Exact::new(n.into(), d.into()).expect("a simple fraction")
}

fn takes() -> Project {
    let first = Sound::new(Path::new("A.wav"), "ab".repeat(32), (96_000, 80_000, 2));
    let second = Sound::new(Path::new("B.wav"), "12".repeat(32), (44_100, 44_100, 2));
    let mut a = Cut {
        reading: Reading::new(first.id, 10),
        offset: q(1, 4),
        ..Cut::default()
    };
    a.unknown.insert("mic".into(), json!(2));
    let b = Cut {
        reading: Reading::new(second.id, 0),
        ..Cut::default()
    };
    let clip = |cut, key| {
        let clip = Clip {
            length: q(3, 1),
            sounds: vec![cut],
            notes: vec![Note {
                key,
                at: q(3, 4),
                length: q(1, 4),
                ..Note::default()
            }],
            ..Clip::default()
        };
        clip.numbered()
    };
    let place = |clip, start, offset| Placement {
        clip,
        at: q(start, 1),
        length: q(1, 1),
        offset,
        ..Placement::default()
    };
    Project {
        sounds: vec![first, second].into(),
        clips: vec![clip(a, 60), clip(b, 63)].into(),
        tracks: vec![
            Track {
                placements: vec![
                    place(1, 2, q(1, 2)),
                    place(0, 1, q(1, 4)),
                    place(0, 4, q(0, 1)),
                ],
                ..Track::default()
            },
            Track {
                placements: vec![place(1, 2, q(1, 2))],
                ..Track::default()
            },
        ]
        .into(),
        scenes: vec![Row {
            slots: vec![Slot::Clip(0), Slot::Clip(1)],
            ..Row::default()
        }]
        .into(),
        ..Project::default()
    }
}

fn selected(song: &Project) -> [(usize, Placement); 2] {
    let p = &song.tracks[0].placements;
    [(0, p[0]), (0, p[1])]
}

#[test]
fn a_join_uses_absolute_positions_and_keeps_the_two_placements_and_other_occurrences() {
    let before = takes();
    let pair = selected(&before);
    let join = before.crossfade(&pair, RATE).unwrap();
    // Half a beat was skipped. 40,000 - 36,000 - 5 frames remain.
    assert_eq!(join.limit(), 3_995);
    let [(old, a), (new, b)] = join.preview(123).unwrap();
    assert_eq!((old, new), (before.sounds[0].id, before.sounds[1].id));
    assert_eq!(
        (a.first, a.end, a.reverse, a.fade_out),
        (36_005, 36_128, false, 123)
    );
    assert_eq!(
        (b.first, b.end, b.reverse, b.fade_in),
        (12_000, 12_123, false, 123)
    );
    assert_eq!(join.preview(3996), None);
    assert_eq!(join.preview(0), None);
    assert_eq!(join.preview(1), None);
    assert_eq!(join.length(), None);
    for bad in [0, 1, 3_996, u64::MAX] {
        join.edit(bad).unwrap_err();
    }
    let edit = join.edit(3_995).unwrap();
    let mut history = History::new(before.clone());
    history.edit(edit.name(), |p| p.apply(&edit));
    assert_eq!(history.undo_name(), Some("Crossfade"));
    let after = history.now();
    assert_eq!(after.sounds, before.sounds);
    assert_eq!(after.clips.len(), 3);
    assert_eq!(after.clips[0], before.clips[0]);
    assert_eq!(after.clips[1], before.clips[1]);
    assert_eq!(after.scenes, before.scenes);
    assert_eq!(after.tracks[1], before.tracks[1]);
    assert_eq!(
        after.tracks[0].placements[2],
        before.tracks[0].placements[2]
    );
    let now = selected(after);
    for ((_, a), (_, b)) in pair.into_iter().zip(now) {
        assert_eq!(a.id, b.id);
        assert_eq!(b.clip, 2);
        assert_eq!(b.at, a.at);
        assert_eq!(b.length, a.length);
    }
    assert_eq!(now[0].1.offset, q(1, 1));
    assert_eq!(now[1].1.offset, q(0, 1));
    let clip = &after.clips[2];
    assert_eq!(clip.length, q(2, 1));
    assert_eq!(clip.notes.len(), 2);
    assert_eq!(clip.notes[0].at, q(1, 2));
    assert_eq!(clip.notes[1].at, q(5, 4));
    assert_eq!(clip.sounds[0].unknown["mic"], json!(2));
    let b = &clip.sounds[1];
    let other = b.crossfade.as_ref().unwrap();
    assert_eq!(other.before, q(3, 2));
    assert_eq!(other.reading.from, Exact::whole(10));
    assert_eq!(other.reading.sound, before.sounds[0].id);
    // 12,000 and 36,000 frames of 48 kHz in a file of 44.1 kHz.
    assert_eq!(
        (b.reading.from, b.reading.to, b.reading.fade_in),
        (part(11_025, 1), Some(part(33_075, 1)), part(3_995, 48_000))
    );
    assert_eq!(b.offset, Quarters::ZERO);
    after.song(RATE).unwrap();
    let after = after.clone();
    let again = Project::from_text(&after.to_text()).unwrap();
    assert_eq!(again.to_text(), after.to_text());
    assert_eq!(again.song(RATE).unwrap(), after.song(RATE).unwrap());
    assert!(history.undo());
    assert_eq!(history.now(), &before);
    assert!(!history.undo());
    assert!(history.redo());
    assert_eq!(history.now(), &after);
}

#[test]
fn resize_and_remove_keep_one_independent_phrase_and_its_unknown_fields() {
    let mut song = takes();
    let edit = song
        .crossfade(&selected(&song), RATE)
        .unwrap()
        .edit(32)
        .unwrap();
    song.apply(&edit);
    let mut song = Project::from_text(&song.to_text()).unwrap();
    let id = song.clips[2].id;
    song.clips[2].sounds[1]
        .crossfade
        .as_mut()
        .unwrap()
        .unknown
        .insert("quality".into(), json!(3));
    song.clips[2].sounds[1]
        .crossfade
        .as_mut()
        .unwrap()
        .reading
        .unknown
        .insert("tone".into(), json!(5));
    let (a, b) = (song.tracks[0].placements[0], song.tracks[0].placements[1]);
    for (was, next) in [(32, 128), (128, 2), (2, 0)] {
        let join = song.crossfade(&[(0, b), (0, a)], RATE).unwrap();
        assert_eq!(join.length(), Some(was));
        join.edit(was).unwrap_err();
        let changed = join.edit(next).unwrap();
        if next == 0 {
            assert_eq!(changed.name(), "Remove crossfade");
        }
        song.apply(&changed);
        assert_eq!(song.clips.len(), 3);
        assert_eq!(song.clips[2].id, id);
        let incoming = &song.clips[2].sounds[1];
        let window = song.cut(incoming, RATE).unwrap().window().unwrap();
        assert_eq!(u64::try_from(window.fade_in), Ok(next));
        if next == 0 {
            assert!(incoming.crossfade.is_none());
        } else {
            assert_eq!(
                incoming.crossfade.as_ref().unwrap().unknown["quality"],
                json!(3)
            );
            assert_eq!(
                incoming.crossfade.as_ref().unwrap().reading.unknown["tone"],
                json!(5)
            );
        }
        let again = Project::from_text(&song.to_text()).unwrap();
        assert_eq!(again.to_text(), song.to_text());
        assert_eq!(again.song(RATE).unwrap(), song.song(RATE).unwrap());
    }
    song.edit_sound(2, None, RATE, project::SoundChange::Reverse)
        .unwrap();
}

#[test]
fn file_interval_and_fades_limit_the_two_directions_in_play_order() {
    let mut p = takes();
    // 15 and 31,039 frames of 48 kHz in a file of 96 kHz. Nothing is missing from the
    // beginning, which is the end of the file.
    let first = &mut p.clips[0].sounds[0];
    first.offset = Quarters::ZERO;
    first.reading = Reading {
        to: Some(Exact::whole(62_078)),
        fade_out: part(24, 48_000),
        backwards: true,
        ..Reading::new(first.reading.sound, 30)
    };
    // 4 and 12,900 frames in a file of 44.1 kHz.
    let second = &mut p.clips[1].sounds[0].reading;
    *second = Reading {
        from: part(147, 40),
        to: Some(part(94_815, 8)),
        fade_out: part(128, 48_000),
        backwards: true,
        ..Reading::new(second.sound, 0)
    };
    // 31,024 - 30,000 - 24 on the left. 12,896 - 12,000 - 128 on the right.
    let join = p.crossfade(&selected(&p), RATE).unwrap();
    assert_eq!(join.limit(), 768);
    let [(_, a), (_, b)] = join.preview(120).unwrap();
    assert_eq!(
        (a.first, a.end, a.reverse, a.fade_out),
        (919, 1_039, true, 120)
    );
    assert_eq!(
        (b.first, b.end, b.reverse, b.fade_in),
        (780, 900, true, 120)
    );
    join.edit(769).unwrap_err();
    let edit = join.edit(768).unwrap();
    p.apply(&edit);
    let right = &p.clips[2].sounds[1];
    let new = &right.reading;
    assert!(new.backwards);
    // 4 and 900 frames of 48 kHz.
    assert_eq!(
        (new.from, new.to),
        (part(147, 40), Some(part(6_615, 8))),
        "the last 12,000 frames were heard before the join"
    );
    assert_eq!(
        (new.fade_in, new.fade_out),
        (part(768, 48_000), part(128, 48_000))
    );
    let old = right.crossfade.as_ref().unwrap();
    assert_eq!(old.before, q(5, 4));
    assert_eq!(old.reading, p.clips[0].sounds[0].reading);
    p.song(RATE).unwrap();
}

#[test]
fn confirming_a_draft_cannot_overwrite_a_different_tempo_source_or_placement() {
    let song = takes();
    let pair = selected(&song);
    let edit = song.crossfade(&pair, RATE).unwrap().edit(64).unwrap();
    for case in 0..6 {
        let mut changed = song.clone();
        match case {
            0 => changed.speed = q(80, 1),
            1 => changed.sounds[0].frames = 70_000,
            2 => changed.tracks[0].placements[1].id = Id::new(),
            3 => changed.clips[1].sounds[0].reading.from = Exact::whole(2),
            4 => changed.tempos.push(project::TempoPoint {
                at: q(3, 2),
                speed: q(100, 1),
                ramp: false,
            }),
            _ => changed.tracks[0].placements[0].length = q(1, 2),
        }
        let before = changed.clone();
        changed.apply(&edit);
        assert_eq!(changed, before);
    }
}

#[test]
fn refuse_gaps_short_handles_overlaps_and_selections_that_would_break_a_held_note() {
    let p = takes();
    let [a, b] = selected(&p);
    for choice in [
        vec![],
        vec![b],
        vec![b, b],
        vec![b, a, b],
        vec![a, (0, p.tracks[0].placements[2])],
        vec![b, (1, p.tracks[1].placements[0])],
    ] {
        p.crossfade(&choice, RATE).unwrap_err();
    }
    p.crossfade(&[a, b], 0).unwrap_err();
    for case in 0..6 {
        let mut p = takes();
        match case {
            0 => p.sounds[0].frames = 72_012,
            1 => p.clips[1].sounds[0].at = q(3, 4),
            2 => p.clips[0].sounds[0].length = Some(q(1, 1)),
            3 => {
                let reading = &mut p.clips[1].sounds[0].reading;
                reading.to = Some(Exact::whole(36_750));
                reading.fade_in = part(13_000, 48_000);
            }
            4 => p.tracks[0].placements[0].length = q(1, 24_000),
            _ => {
                let next = Placement {
                    at: q(3, 1),
                    offset: q(3, 2),
                    length: q(1, 1),
                    clip: 1,
                    continues: true,
                    ..Placement::default()
                };
                p.tracks[0].placements.push(next);
                p.clips[1].notes[0].length = q(1, 1);
            }
        }
        p.crossfade(&selected(&p), RATE).unwrap_err();
    }
}

#[test]
fn a_crop_can_keep_a_crossfade_after_the_left_clip_has_gone_and_still_remove_it() {
    let mut p = takes();
    let join = p.crossfade(&selected(&p), RATE).unwrap().edit(500).unwrap();
    p.apply(&join);
    let right = selected(&p)[0];
    p.apply(&p.crop(&[right]).unwrap());
    let right = selected(&p)[0];
    let index = right.1.clip as usize;
    assert_eq!(p.clips[index].sounds.len(), 1);
    assert!(p.clips[index].sounds[0].crossfade.is_some());
    let other = p.clips[2].clone();
    let remove = p.remove_crossfades(&[right]).unwrap();
    let alone = p.remove_clip_crossfades(index).unwrap();
    let mut by_clip = p.clone();
    by_clip.apply(&alone);
    p.apply(&remove);
    assert_eq!(p, by_clip);
    assert_eq!(p.clips[2], other);
    let cut = &p.clips[index].sounds[0];
    assert!(cut.crossfade.is_none());
    assert_eq!(cut.reading.fade_in, Exact::ZERO);
    assert_eq!(cut.reading.from, Exact::whole(11_025));
    assert_eq!(p.clips[index].notes[0].key, 63);
    p.remove_crossfades(&[right]).unwrap_err();
    p.remove_clip_crossfades(index).unwrap_err();
    p.edit_sound(index, None, RATE, project::SoundChange::Reverse)
        .unwrap();
}

#[test]
fn the_new_copy_of_the_outgoing_window_must_also_fit_the_expansion_limit() {
    let mut p = takes();
    // A single window fits. Keeping it twice in the new phrase does not.
    let reading = &mut p.clips[0].sounds[0].reading;
    reading.to = Some(Exact::whole(78_010));
    let future = json!("w".repeat(8_400_000));
    reading.unknown.insert("future".into(), future);
    assert_eq!(
        p.crossfade(&selected(&p), RATE).err(),
        Some("These clips contain too much data to crossfade")
    );
}

#[test]
fn a_saved_join_can_be_resized_with_unordered_cuts_and_implicit_ends() {
    let mut p = takes();
    let join = p.crossfade(&selected(&p), RATE).unwrap().edit(500).unwrap();
    p.apply(&join);
    let clips = &mut p.clips[2];
    for cut in &mut clips.sounds {
        cut.length = None;
    }
    // A third cut takes over after 400 frames. A valid file can keep
    // all three cuts in any order and omit the lengths.
    clips.sounds.push(Cut {
        reading: Reading::new(p.sounds[1].id, 0),
        at: q(61, 60),
        ..Cut::default()
    });
    clips.sounds.swap(0, 1);
    let mut p = Project::from_text(&p.to_text()).unwrap();
    let plan = p.crossfade(&selected(&p), RATE).unwrap();
    assert_eq!(plan.limit(), 400);
    assert_eq!(plan.length(), Some(500));
    plan.edit(401).unwrap_err();
    p.apply(&plan.edit(400).unwrap());
    assert_eq!(p.clips.len(), 3);
    assert_eq!(p.clips[2].sounds[0].reading.fade_in, part(400, 48_000));
    assert_eq!(p.clips[2].sounds[1].length, None);
    assert_eq!(p.clips[2].sounds[2].at, q(61, 60));
}

#[test]
fn a_new_phrase_names_both_sources_and_does_not_rename_an_existing_join() {
    let mut song = takes();
    song.clips[0].name = "Verse A".into();
    song.clips[1].name = "Verse B".into();
    let edit = song
        .crossfade(&selected(&song), RATE)
        .unwrap()
        .edit(14)
        .unwrap();
    song.apply(&edit);
    assert_eq!(song.clips[2].name, "Verse A + Verse B");
    song.clips[2].name = "Vocal".into();
    let resize = song
        .crossfade(&selected(&song), RATE)
        .unwrap()
        .edit(36)
        .unwrap();
    song.apply(&resize);
    assert_eq!(song.clips[2].name, "Vocal");
}

#[test]
fn crossfading_two_sped_recordings_preserves_the_fractional_clock_after_a_crop() {
    for reverse in [false, true] {
        let mut p = takes();
        let first = &mut p.clips[0].sounds[0];
        first.offset = Quarters::ZERO;
        first.reading = Reading {
            speed: model::Speed::new(1, 2).unwrap(),
            to: Some(Exact::whole(72_022)),
            fade_out: part(100, 96_000),
            backwards: reverse,
            ..Reading::new(first.reading.sound, 22)
        };
        let second = &mut p.clips[1].sounds[0].reading;
        *second = Reading {
            speed: model::Speed::new(3, 2).unwrap(),
            to: Some(Exact::whole(39_697)),
            backwards: reverse,
            ..Reading::new(second.sound, 7)
        };
        // The right window lasts 28,800 frames. The old placement
        // starts 12,000 frames in, at original position 16,537.5.
        let join = p.crossfade(&selected(&p), RATE).unwrap();
        assert_eq!(join.limit(), 16_800);
        let [(_, a), (_, b)] = join.preview(123).unwrap();
        assert_eq!(
            (a.first, a.end, a.fade_out, a.reverse),
            (30_000, 30_123, 123, reverse)
        );
        assert_eq!(
            (b.first, b.end, b.fade_in, b.reverse),
            (12_000, 12_123, 123, reverse)
        );
        let one = a.original.unwrap();
        let two = b.original.unwrap();
        assert_eq!((one.first, one.end, one.rate), (22, 72_022, 96_000));
        assert_eq!((two.first, two.end, two.rate), (7, 39_697, 44_100));
        assert_eq!(
            one.whole_at(30_000, reverse),
            Some(if reverse { 42_021 } else { 30_022 })
        );
        assert_eq!(
            two.whole_at(12_000, reverse),
            Some(if reverse { 23_159 } else { 16_544 })
        );
        let plan = join.edit(123).unwrap();
        p.apply(&plan);
        let saved = Project::from_text(&p.to_text()).unwrap();
        let incoming = &saved.clips[2].sounds[1];
        // A quarter of a second of it is over.
        let expected = Reading {
            speed: model::Speed::new(3, 2).unwrap(),
            to: Some(Exact::whole(39_697)),
            backwards: reverse,
            advance: part(1, 4),
            fade_in: part(123, 48_000),
            ..Reading::new(saved.sounds[1].id, 7)
        };
        assert_eq!(incoming.reading, expected);
        let played = saved.cut(incoming, RATE).unwrap();
        let new = played.window().unwrap();
        assert_eq!((new.first, new.end, new.fade_in), (12_000, 28_800, 123));
        assert_eq!(new.original, Some(two));
        assert_eq!(
            played.crossfade.unwrap().window.unwrap().original,
            Some(one)
        );
        let another = saved.crossfade(&selected(&saved), 96_000).unwrap();
        assert_eq!(another.length(), Some(246));
        assert_eq!(another.limit(), 33_600);
        let [(_, old), (_, new)] = another.preview(47).unwrap();
        assert_eq!(
            (old.first, old.end, new.first, new.end),
            (60_000, 60_047, 24_000, 24_047)
        );
        let mut newer = saved;
        newer.apply(&another.edit(47).unwrap());
        let resized = newer
            .cut(&newer.clips[2].sounds[1], 96_000)
            .unwrap()
            .window()
            .unwrap();
        assert_eq!(
            (resized.first, resized.end, resized.fade_in),
            (24_000, 57_600, 47)
        );
        assert_eq!(resized.original, new.original);
        let remove = newer
            .crossfade(&selected(&newer), 96_000)
            .unwrap()
            .edit(0)
            .unwrap();
        newer.apply(&remove);
        let solo = newer.cut(&newer.clips[2].sounds[1], 96_000).unwrap();
        assert!(solo.crossfade.is_none());
        let w = solo.window().unwrap();
        assert_eq!((w.first, w.end, w.fade_in), (24_000, 57_600, 0));
        assert_eq!(w.original, new.original);
    }
}

#[test]
fn a_join_carries_both_gains_and_keeps_the_file_frame_of_the_outgoing_side() {
    let mut song = takes();
    let gains = [-140, 25].map(|n| model::ClipGain::from_tenths(n).unwrap());
    for (clip, gain) in song.clips.iter_mut().zip(gains) {
        clip.sounds[0].reading.gain = gain;
    }
    let join = song.crossfade(&selected(&song), RATE).unwrap();
    assert_eq!(join.limit(), 3_995);
    let [(_, old), (_, new)] = join.preview(123).unwrap();
    assert_eq!(
        (old.first, old.end, old.gain.tenths()),
        (36_005, 36_128, -140)
    );
    assert_eq!(
        (new.first, new.end, new.gain.tenths()),
        (12_000, 12_123, 25)
    );
    song.apply(&join.edit(123).unwrap());
    let restored = Project::from_text(&song.to_text()).unwrap();
    let (previous, next) = {
        let tail = restored.clips[2]
            .sounds
            .iter()
            .find(|c| c.crossfade.is_some())
            .unwrap();
        let other = tail.crossfade.as_ref().unwrap();
        (other.reading.gain, tail.reading.gain)
    };
    assert_eq!([previous, next], gains);
    let changed = restored.crossfade(&selected(&restored), RATE).unwrap();
    assert_eq!(changed.length(), Some(123));
    let [(_, old), (_, new)] = changed.preview(456).unwrap();
    assert_eq!([old.gain, new.gain], gains);
}

#[test]
fn joining_two_clocks_crops_the_incoming_beats_in_its_own_direction() {
    for reverse in [false, true] {
        let mut p = takes();
        p.clips[1].sounds[0].reading.backwards = reverse;
        for clip in [0, 1] {
            let draft = p.beat_anchors(clip, 0).unwrap();
            p.apply(&draft.edit().unwrap());
        }
        let join = p.crossfade(&selected(&p), RATE).unwrap();
        // A quarter beat trimmed and a quarter skipped. The left
        // has 39,995 frames to begin with and plays 36,000 before B.
        assert_eq!(join.limit(), 3995);
        let [(_, a), (_, b)] = join.preview(120).unwrap();
        assert_eq!((a.first, a.end), (36_000, 36_120));
        assert_eq!((b.first, b.end), (0, 120));
        assert_eq!(join.following(true).unwrap().1, q(1, 2));
        let (new, base) = join.following(false).unwrap();
        assert_eq!(base, q(2, 1));
        let interval = if reverse {
            (q(0, 1), q(5, 2))
        } else {
            (q(1, 2), q(3, 1))
        };
        assert_eq!((new.from, new.to), interval);
        p.apply(&join.edit(120).unwrap());
        let saved = Project::from_text(&p.to_text()).unwrap();
        let new_join = saved.crossfade(&selected(&saved), RATE).unwrap();
        assert_eq!(new_join.length(), Some(120));
        assert_eq!(new_join.limit(), 3995);
        let (new, _) = new_join.following(false).unwrap();
        assert_eq!((new.from, new.to), interval);
    }
}

#[test]
fn joining_halfway_into_a_pad_keeps_its_far_edge_in_place() {
    for reverse in [false, true] {
        let mut p = takes();
        let right = &mut p.clips[1].sounds[0].reading;
        right.limit = Some(part(1, 2));
        right.backwards = reverse;
        let edit = p.crossfade(&selected(&p), RATE).unwrap().edit(64).unwrap();
        p.apply(&edit);
        let after = Project::from_text(&p.to_text()).unwrap();
        let cut = &after.clips[2].sounds[1];
        let w = after.cut(cut, RATE).unwrap().window().unwrap();
        // The recording lasts a second. Take half, then skip a quarter
        // of a second as we enter from the left-hand clip.
        let ends = if reverse {
            (24_000, 36_000)
        } else {
            (12_000, 24_000)
        };
        assert_eq!((w.first, w.end), ends);
    }
}

#[test]
fn joining_two_clips_preserves_the_number_each_note_rolls_as() {
    let mut s = takes();
    for (i, seed) in [(1, 42), (0, 1618)] {
        s.tracks[0].placements[i].id = Id::numbered(seed);
        let index = 1 - i;
        s.clips[index].notes[0].number = 17;
        s.clips[index].notes[0].chance = 500;
        s.clips[index] = s.clips[index].clone().numbered();
    }
    let play = |s: &Project| {
        let song = s.song(RATE).unwrap();
        model::Performance::new(&song)
            .play(&song, 0, timing::Occurrence::new(72_000))
            .unwrap()
            .notes
    };
    let before = play(&s);
    assert_eq!(before.len(), 2);
    assert_eq!(before[0].0, timing::Occurrence::new(36_000));
    let edit = s.crossfade(&selected(&s), RATE).unwrap().edit(123).unwrap();
    s.try_apply(&edit).unwrap();
    assert_eq!(play(&s), before);
    let loaded = Project::from_text(&s.to_text()).unwrap();
    assert_eq!(play(&loaded), before);
}
