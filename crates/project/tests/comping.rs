//! Unchosen passes do not sound. They still have to travel with a song.
use project::{
    Clip, Comp, Cut, Edit, Exact, Id, Pick, Placement, Project, Reading, Sound, TakeLane,
    TakeLanes, Track,
};
use serde_json::{Value, json};
use std::path::Path;
use timing::Quarters;

const fn q(n: u32) -> Quarters {
    Quarters::whole(n)
}

/// Two microphones with their first two passes on separate files.
/// Each WAV has a little room before the start of the pass.
fn song() -> Project {
    let mut song = Project::default();
    let mut id = 1_u8;
    let run = Id::new();
    for name in ["Near", "Far"] {
        let clip = Clip {
            name: name.to_string(),
            length: q(4),
            ..Clip::default()
        };
        let mut member = TakeLanes {
            clip: clip.id,
            ..TakeLanes::default()
        };
        for pass in 0..2 {
            let mut file = Sound::new(
                Path::new(name),
                format!("{id:02x}").repeat(32),
                (48_000, 100_000, 1),
            );
            file.recorded = Some((run, -1000));
            member.lanes.push(TakeLane {
                pass,
                sound: file.id,
                at: q(0),
                end: q(4),
                from: 1000,
                to: 97_000,
                ..TakeLane::default()
            });
            song.sounds.push(file);
            id += 1;
        }
        let mut reading = Reading::new(member.lanes[1].sound, 1000);
        reading.to = Some(Exact::whole(97_000));
        let sounds = vec![Cut {
            reading,
            ..Cut::default()
        }];
        song.tracks.push(Track {
            name: name.to_string(),
            placements: vec![Placement {
                clip: u32::try_from(song.clips.len()).expect("two clips"),
                at: q(0),
                length: q(4),
                ..Placement::default()
            }],
            ..Track::default()
        });
        song.clips.push(Clip { sounds, ..clip }.numbered());
        song.comps.push(Comp {
            length: q(4),
            picks: vec![Pick::new(q(0), 1)],
            members: vec![member],
            ..Comp::default()
        });
    }
    song
}

#[test]
fn a_lane_has_an_owner_and_does_not_start_a_live_reader() {
    let mut song = song();
    song.comps[0].members[0].lanes[0]
        .unknown
        .insert("extra".into(), json!(["z", 2]));
    let text = song.to_text();
    let opened = Project::read(&text).unwrap();
    assert_eq!(opened.mended, Vec::<String>::new());
    let again = opened.project;
    assert_eq!(again.to_text(), text);
    assert_eq!(again.comps, song.comps);
    let hashes = |f: &Sound| f.hash.get(..2).expect("hex").to_owned();
    assert_eq!(
        again.heard_sounds().map(hashes).collect::<Vec<_>>(),
        ["02", "04"]
    );
    assert_eq!(
        again.saved_sounds().map(hashes).collect::<Vec<_>>(),
        ["01", "02", "03", "04"]
    );
    assert!(text.contains("take-lanes"));
    assert!(!Project::default().to_text().contains("comps"));
    assert!(!Project::default().to_text().contains("take-lanes"));
}

#[test]
fn incomplete_alternatives_cannot_take_the_selected_audio_with_them() {
    let song = song();
    let text = song.to_text();
    for (key, wrong) in [
        ("/picks/0/pass", json!(8)),
        ("/picks/0/at", json!("1")),
        ("/members/0/lanes/0/sound", json!("fedcfedcfedcfedc")),
        ("/members/0/lanes/0/to", json!(100_001)),
        ("/members/0/lanes/0/to", json!(999)),
        ("/members/0/lanes/0/pass", json!(1)),
        ("/members/0/lanes/1/end", json!("3")),
        ("/members/0/lanes/1/sound", json!(song.sounds[0].id)),
        ("/members/0/lanes", Value::Null),
        ("/length", json!("5")),
        ("/members/0/lanes/1/from", json!(1001)),
        ("/members/0/lanes/1/to", json!(96_999)),
        ("/members/0/clip", json!(song.clips[1].id)),
    ] {
        let mut broken: Value = serde_json::from_str(&text).unwrap();
        let first = &mut broken["comps"][0];
        *first.pointer_mut(key).expect("field in a comp") = wrong.clone();
        for _ in 0..2 {
            let opened = Project::read(&broken.to_string()).unwrap();
            assert!(
                opened.mended.iter().any(|s| s.contains("take lanes 1")),
                "{key}"
            );
            let next = opened.project;
            assert_eq!(next.comps.len(), 1, "{key}");
            assert_eq!(next.comps[0], song.comps[1]);
            assert_eq!(next.clips[0], song.clips[0]);
            broken = serde_json::from_str(&next.to_text()).unwrap();
            let kept = &broken["comps"][0];
            assert_eq!(
                kept.get("unreadable").unwrap_or(kept).pointer(key),
                Some(&wrong)
            );
        }
    }
}

#[test]
fn one_clip_can_belong_to_only_one_group() {
    let mut song = song();
    let mut extra = song.comps[0].clone();
    extra.id = Id::new();
    song.comps.push(extra);
    let opened = Project::read(&song.to_text()).unwrap();
    assert_eq!(opened.project.comps.len(), 2);
    assert!(opened.mended.iter().any(|s| s.contains("take lanes 3")));
    let mut broken: Value = serde_json::from_str(&song.to_text()).unwrap();
    broken["comps"] = json!({"later":[{"where":2}]});
    let opened = Project::read(&broken.to_string()).unwrap();
    assert!(opened.project.comps.is_empty());
    assert!(
        opened
            .mended
            .iter()
            .any(|s| s.contains("list of take lanes"))
    );
    let kept: Value = serde_json::from_str(&opened.project.to_text()).unwrap();
    assert_eq!(kept["comps"], broken["comps"]);
    assert!(kept["needs"].to_string().contains("take-lanes"));
}

#[test]
fn a_cut_cannot_be_removed_behind_the_lanes() {
    let mut song = song();
    let before = song.to_text();
    assert!(song.try_apply(&Edit::RemoveSounds(0)).is_err());
    assert_eq!(song.to_text(), before);
    song.comps[1].id = song.comps[0].id;
    song.tell_apart();
    assert_ne!(song.comps[0].id, song.comps[1].id);
    assert_eq!(song.comps[1].members[0].clip, song.clips[1].id);
}
use project::TakeEdit;

fn plan(piece: &Project, change: TakeEdit) -> Result<Edit, &'static str> {
    piece.comp_edit(piece.clips[0].id, q(0), 48_000, change)
}

fn apply(piece: &mut Project, change: TakeEdit) {
    let edit = plan(piece, change).expect("a possible choice");
    piece.try_apply(&edit).expect("still the same song");
}

fn together() -> Project {
    let mut piece = song();
    let other = piece.clips[1].id;
    apply(&mut piece, TakeEdit::Link { other });
    assert_eq!(piece.comps.len(), 1);
    assert_eq!(piece.comps[0].members.len(), 2);
    piece
}

const fn pick(pass: u64, from: u32, to: u32) -> TakeEdit {
    TakeEdit::Pick {
        pass,
        start: q(from),
        end: q(to),
    }
}

#[test]
fn one_swipe_resumes_both_microphones_where_the_previous_phrase_would_be() {
    let mut piece = together();
    apply(&mut piece, pick(0, 1, 3));
    let group = &piece.comps[0];
    assert_eq!(
        group.picks,
        [Pick::new(q(0), 1), Pick::new(q(1), 0), Pick::new(q(3), 1)]
    );
    assert_eq!(group.phrase(q(0)).unwrap().0.pass, 1);
    assert_eq!(group.phrase(q(1)).unwrap().0.pass, 0);
    assert_eq!(group.phrase(q(3)).unwrap().0.pass, 1);
    assert_eq!(group.phrase(q(4)), None);
    for i in 0..2 {
        let cuts = &piece.clips[i].sounds;
        assert_eq!(cuts.iter().map(|c| c.number).collect::<Vec<_>>(), [1, 2, 3]);
        for (cut, (beat, id)) in cuts.iter().zip([(0, 1), (1, 0), (3, 1)]) {
            assert_eq!(cut.at, q(beat));
            assert_eq!(cut.offset, q(beat));
            assert_eq!(cut.reading.sound, piece.sounds[2 * i + id].id);
            assert_eq!(cut.reading.from, Exact::whole(1000));
        }
    }
    plan(&piece, pick(0, 1, 2)).unwrap_err();
    plan(&piece, pick(0, 3, 3)).unwrap_err();
    let text = piece.to_text();
    let mut saved = Project::from_text(&text).unwrap();
    assert_eq!(saved.to_text(), text);
    apply(&mut saved, pick(0, 0, 4));
    for clip in &saved.clips {
        assert_eq!(clip.sounds.len(), 1);
        assert_eq!(clip.sounds[0].number, 4);
    }
    apply(&mut saved, TakeEdit::Unlink);
    apply(&mut saved, pick(1, 1, 2));
    assert_eq!(saved.clips[0].sounds.len(), 3);
    assert_eq!(saved.clips[1].sounds.len(), 1);
}

#[test]
fn the_shortest_microphone_limits_the_fade_on_every_one() {
    let mut piece = together();
    for (mic, end) in piece.comps[0].members.iter_mut().zip([49_064, 49_063]) {
        mic.lanes[0].to = end;
    }
    apply(&mut piece, pick(0, 0, 2));
    let fade = |frames| TakeEdit::Fade { join: q(2), frames };
    let before = piece.to_text();
    plan(&piece, fade(64)).unwrap_err();
    plan(&piece, fade(1)).unwrap_err();
    assert_eq!(piece.to_text(), before);
    apply(&mut piece, fade(63));
    for (i, clip) in piece.clips.iter().enumerate() {
        let cut = &clip.sounds[1];
        let outgoing = cut.crossfade.as_ref().unwrap();
        assert_eq!(outgoing.before, q(2));
        assert_eq!(outgoing.reading.sound, piece.sounds[2 * i].id);
        assert_eq!(outgoing.reading.from, Exact::whole(1000));
        assert_eq!(cut.reading.from, Exact::whole(49_000));
        assert_eq!(cut.offset, q(0));
        assert_eq!(cut.reading.fade_in, Exact::new(21, 16_000).unwrap());
    }
    plan(
        &piece,
        TakeEdit::Move {
            join: q(2),
            to: q(3),
        },
    )
    .unwrap_err();
    let join = piece.clips[0].sounds[1].crossfade.as_mut().unwrap();
    join.unknown.insert("quality".into(), json!(7));
    join.reading
        .unknown
        .insert("extra".into(), json!({"one":true}));
    for frames in [62, 63] {
        piece = Project::from_text(&piece.to_text()).unwrap();
        apply(&mut piece, fade(frames));
        let join = piece.clips[0].sounds[1].crossfade.as_ref().unwrap();
        assert_eq!(join.unknown.get("quality"), Some(&json!(7)));
        assert_eq!(
            join.reading.unknown.get("extra"),
            Some(&json!({"one":true}))
        );
    }
    apply(&mut piece, fade(0));
    for clip in &piece.clips {
        assert!(clip.sounds[1].crossfade.is_none());
        assert_eq!(clip.sounds[1].reading.fade_in, Exact::ZERO);
    }
}

#[test]
fn moving_and_slipping_a_phrase_keeps_the_neighbouring_join_attached() {
    let mut piece = together();
    apply(&mut piece, pick(0, 1, 3));
    for beat in [1, 3] {
        apply(
            &mut piece,
            TakeEdit::Fade {
                join: q(beat),
                frames: 64,
            },
        );
    }
    apply(
        &mut piece,
        TakeEdit::Move {
            join: q(1),
            to: q(2),
        },
    );
    apply(
        &mut piece,
        TakeEdit::Slip {
            at: q(2),
            frames: -23,
        },
    );
    let invalid = TakeEdit::Slip {
        at: q(2),
        frames: 24_024,
    };
    plan(&piece, invalid).unwrap_err();
    for clip in &piece.clips {
        let second = &clip.sounds[1];
        assert_eq!(second.at, q(2));
        assert_eq!(second.reading.from, Exact::whole(48_977));
        let first = second.crossfade.as_ref().unwrap();
        assert_eq!(first.before, q(2));
        let next = clip.sounds[2].crossfade.as_ref().unwrap();
        assert_eq!(next.reading, second.reading);
        assert_eq!(next.before, q(1));
        assert_eq!(second.reading.fade_in, Exact::new(1, 750).unwrap());
    }
    apply(
        &mut piece,
        TakeEdit::Move {
            join: q(2),
            to: q(1),
        },
    );
    assert_eq!(piece.clips[1].sounds[1].reading.from, Exact::whole(24_977));
    plan(
        &piece,
        TakeEdit::Move {
            join: q(1),
            to: q(3),
        },
    )
    .unwrap_err();
    let saved = piece.to_text();
    assert_eq!(Project::from_text(&saved).unwrap().to_text(), saved);
}

#[test]
fn a_second_clock_another_take_or_a_missing_phrase_prevents_the_edit() {
    for i in 0..5 {
        let mut piece = song();
        let original = piece.sounds[0].recorded.unwrap().0;
        match i {
            0 => piece.sounds[2].recorded = Some((original, -999)),
            1 => piece.sounds[2].recorded = Some((Id::new(), -1000)),
            2 => piece.sounds[2].rate = 44_100,
            3 => piece.comps[1].members[0].lanes[0].from = 1001,
            _ => piece.comps[1].members[0].lanes[0].end = q(3),
        }
        assert!(
            plan(
                &piece,
                TakeEdit::Link {
                    other: piece.clips[1].id
                }
            )
            .is_err(),
            "case {i}"
        );
    }
    let mut piece = together();
    for m in &mut piece.comps[0].members {
        m.lanes[0].at = q(1);
        m.lanes[0].end = q(3);
    }
    plan(&piece, pick(0, 0, 2)).unwrap_err();
    plan(&piece, pick(0, 2, 4)).unwrap_err();
    let pending = plan(&piece, pick(0, 1, 2)).unwrap();
    apply(&mut piece, pick(0, 2, 3));
    let before = piece.to_text();
    assert!(piece.try_apply(&pending).is_err());
    assert_eq!(piece.to_text(), before);
}

#[test]
fn without_any_fade_a_one_frame_overrun_of_the_lane_is_still_refused() {
    let mut piece = together();
    apply(&mut piece, pick(0, 1, 3));
    let slip = |frames| TakeEdit::Slip { at: q(1), frames };
    // At 120 BPM one beat at either end leaves 24,000 frames of room.
    for too_far in [24_001, -24_001] {
        assert_eq!(
            plan(&piece, slip(too_far)).unwrap_err(),
            "Keep the phrase inside the recorded part of the pass"
        );
    }
    apply(&mut piece, slip(24_000));
    assert_eq!(piece.clips[0].sounds[1].reading.from, Exact::whole(49_000));
    apply(&mut piece, slip(-48_000));
    for clip in &piece.clips {
        assert_eq!(clip.sounds[1].reading.from, Exact::whole(1000));
    }
}

#[test]
fn a_slip_counts_file_frames_on_the_actual_placement_clock() {
    let mut piece = together();
    piece.tempos.push(project::TempoPoint {
        at: q(5),
        speed: q(60),
        ramp: false,
    });
    piece.tempos.push(project::TempoPoint {
        at: q(6),
        speed: q(240),
        ramp: false,
    });
    apply(&mut piece, pick(0, 1, 2));
    let slip = TakeEdit::Slip {
        at: q(1),
        frames: 113,
    };
    // Beat 5.5 in the song is one and a half beats past this clip's origin,
    // at 24,000 + 24,000 original frames even on a 96 kHz output.
    let later = piece
        .comp_edit(
            piece.clips[0].id,
            q(4),
            96_000,
            TakeEdit::Move {
                join: q(2),
                to: Quarters::new(3, 2).unwrap(),
            },
        )
        .unwrap();
    piece.try_apply(&later).unwrap();
    let at = Quarters::new(3, 2).unwrap();
    let slip_late = TakeEdit::Slip { at, frames: -113 };
    let change = piece
        .comp_edit(piece.clips[0].id, q(4), 96_000, slip_late)
        .unwrap();
    piece.try_apply(&change).unwrap();
    for clip in &piece.clips {
        assert_eq!(clip.sounds[2].reading.from, Exact::whole(48_887));
    }
    let change = piece
        .comp_edit(piece.clips[0].id, q(4), 96_000, slip)
        .unwrap();
    piece.try_apply(&change).unwrap();
    for clip in &piece.clips {
        assert_eq!(clip.sounds[1].reading.from, Exact::whole(25_113));
    }
}

#[path = "comping/anchors.rs"]
mod anchors;
