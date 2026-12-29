//! Exact file intervals survive conversion, cropping and another generation of the file.

use project::{Clip, Cut, Exact, Placement, Project, Reading, Sound, Track};
use serde_json::{Value, json};
use std::path::Path;
use timing::Quarters;

fn plain(rate: u32, frames: u64) -> Project {
    let sound = Sound::new(Path::new("Mark.wav"), "ab".repeat(32), (rate, frames, 2));
    let length = Quarters::whole(4);
    let clip = Clip {
        name: "Marker".into(),
        length,
        sounds: vec![Cut {
            number: 1,
            reading: Reading::new(sound.id, 0),
            ..Cut::default()
        }],
        ..Clip::default()
    };
    let track = Track {
        placements: vec![Placement {
            length,
            ..Placement::default()
        }],
        ..Track::default()
    };
    Project {
        tracks: vec![track].into(),
        clips: vec![clip].into(),
        sounds: vec![sound].into(),
        ..Project::default()
    }
}
fn written(project: &Project) -> Value {
    serde_json::from_str(&project.to_text()).unwrap_or_default()
}

/// The song with something else in the reading of its first cut, as a file says it.
/// Without a value, what has that name goes.
fn with(song: &Project, patch: &Value) -> Value {
    let mut text = written(song);
    let reading = &mut text["clips"][0]["sounds"][0]["reading"];
    for (name, value) in patch.as_object().expect("names and values") {
        if value == "nothing" {
            reading.as_object_mut().expect("a reading").remove(name);
        } else {
            reading[name] = value.clone();
        }
    }
    text
}
fn read(song: &Project, patch: &Value) -> Project {
    Project::from_text(&with(song, patch).to_string()).expect("a song")
}
fn at_rate(song: &Project, rate: u32) -> model::SoundWindow {
    song.cut(&song.clips[0].sounds[0], rate)
        .expect("a playable cut")
        .window()
        .expect("the saved window")
}

#[test]
fn a_place_is_rounded_once_and_the_tail_stays_at_the_file_end() {
    // One frame of the file and one of 48 kHz: 1 + 147/160. The fades have 3 and 4 frames
    // of 48 kHz.
    let song = read(
        &plain(44_100, 12),
        &json!({"from":"307/160", "backwards":true, "fade_in":"1/16000", "fade_out":"1/12000"}),
    );
    // 12 frames of the file are 13.06, 8.7 and 26.1 of the others, and the last one counts.
    // The start is at 2.09, 1.39 and 4.18.
    for (rate, first, end, fade_in, fade_out) in [
        (44_100, 2, 12, 3, 4),
        (48_000, 2, 14, 3, 4),
        (32_000, 1, 9, 2, 3),
        (96_000, 4, 27, 6, 8),
    ] {
        let w = at_rate(&song, rate);
        assert_eq!((w.first, w.end, w.reverse), (first, end, true), "{rate}");
        assert_eq!((w.fade_in, w.fade_out), (fade_in, fade_out), "{rate}");
    }
    let w = at_rate(&song, 48_000);
    let again = Project::from_text(&song.to_text()).unwrap();
    assert_eq!(at_rate(&again, 48_000), w);
    let key = (song.sounds[0].id.get(), Some(w));
    assert_eq!(
        again.playback_by_track(48_000)[0]
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        [key]
    );
}

/// What there is to say about a sound that is only kept.
#[track_caller]
fn assert_kept(text: &Value, how: &str, called: &str) {
    let opened = Project::read(&text.to_string()).expect("a song");
    let said = format!("a sound in Marker, which can't be {how} and is kept");
    assert_eq!(opened.mended, [said.as_str()], "{called}");
    assert_eq!(opened.project.clips[0].sounds, [], "it is silent: {called}");
    // It is still there, to the last field.
    let saved = opened.project.to_text();
    let again: Value = serde_json::from_str(&saved).expect("a file");
    assert_eq!(again["clips"], text["clips"], "{called}");
    let again = Project::read(&saved).expect("a song");
    assert_eq!(again.mended, [said], "{called}");
    assert_eq!(again.project.to_text(), saved, "{called}");
}

/// The file has 24 frames, and the cut the first 20 of them.
#[test]
fn a_reading_that_makes_no_sense_cannot_expose_the_uncut_sound() {
    let whole = read(&plain(48_000, 24), &json!({"to":"20"}));
    for (how, patches) in [
        (
            "read",
            vec![
                json!({"from":"-1"}),
                json!({"from":1}),
                json!({"from":"1/0"}),
                json!({"from":"2/4/8"}),
                json!({"from":"0.5"}),
                json!({"from":" 1"}),
                json!({"from":null}),
                json!({"from":"18446744073709551616"}),
                json!({"to":null, "backwards":true}),
                json!({"to":"340282366920938463463374607431768211456"}),
                json!({"to":["20"]}),
                json!({"backwards":1}),
                json!({"backwards":null}),
                json!({"fade_in":2}),
                json!({"fade_in":"-2"}),
                json!({"fade_out":2.5}),
                json!({"advance":-1}),
                json!({"advance":null}),
                json!({"speed":"3"}),
                json!({"speed":2}),
                json!({"sound":"nothing"}),
                json!({"sound":"nothing", "from":"nothing"}),
            ],
        ),
        (
            "played",
            vec![
                json!({"from":"20"}),
                json!({"from":"21"}),
                json!({"from":"24", "to":"25"}),
                json!({"to":"0"}),
                json!({"from":"24", "to":"nothing", "backwards":true}),
                json!({"advance":"1/2400"}),
                json!({"advance":"1/2400", "backwards":true}),
                json!({"sound":"00000000000000aa"}),
            ],
        ),
    ] {
        for patch in patches {
            assert_kept(&with(&whole, &patch), how, &patch.to_string());
        }
    }
    // These are nearly the same, and nothing is wrong with them.
    for patch in [
        json!({}),
        json!({"from":"39/2"}),
        json!({"to":"25"}),
        json!({"to":"1/18446744073709551615", "from":"0"}),
        json!({"fade_in":"1/48000"}),
        json!({"fade_in":"1/4000", "fade_out":"1/6000"}),
        json!({"advance":"19/48000"}),
        json!({"speed":"1/2", "advance":"13/16000"}),
        json!({"to":"nothing", "backwards":true}),
        json!({"to":"nothing", "speed":"2"}),
        json!({"to":"nothing", "fade_in":"2"}),
        // A name that nobody knows is somebody else's.
        json!({"to_end":"yes"}),
    ] {
        let text = with(&whole, &patch);
        let song = Project::read(&text.to_string()).unwrap();
        assert_eq!(song.mended, [""; 0], "{patch}");
        assert_eq!(written(&song.project), text, "{patch}");
        for rate in [44_100, 48_000, 96_000] {
            let cut = song.project.cut(&song.project.clips[0].sounds[0], rate);
            assert!(cut.is_some(), "{patch} at {rate}");
        }
    }
}

/// Each of these numbers fits, and what somebody adds to it might not. A window that can't
/// be played is not played shorter, longer or somewhere else.
#[test]
fn numbers_that_only_just_fit_never_wrap_around() {
    const MOST: &str = "18446744073709551615";
    let half = format!("{MOST}/2");
    let whole = read(&plain(48_000, 24), &json!({"from":"4", "to":"20"}));
    for speed in ["1", "1/2", "4/3", "2"] {
        for backwards in [false, true] {
            let with = |mut patch: Value| {
                patch["speed"] = speed.into();
                patch["backwards"] = backwards.into();
                with(&whole, &patch)
            };
            for patch in [
                json!({"from":MOST}),
                json!({"from":half}),
                json!({"from":MOST, "to":MOST}),
                json!({"from":half, "to":MOST, "advance":MOST}),
                json!({"advance":MOST}),
                json!({"advance":half, "fade_in":MOST, "fade_out":MOST}),
            ] {
                let mut text = with(patch.clone());
                // It says neither of these if that goes without saying.
                let reading = &mut text["clips"][0]["sounds"][0]["reading"];
                let object = reading.as_object_mut().expect("a reading");
                object.retain(|_, value| *value != "1" && *value != false);
                assert_kept(&text, "played", &format!("{patch} at {speed}, {backwards}"));
            }
            // An end behind the end is the end, and a fade lasts as long as it can.
            let song = with(json!({"to":MOST, "fade_in":half, "fade_out":MOST}));
            let song = Project::from_text(&song.to_string()).expect("a song");
            // 20 frames of the file are left.
            for (rate, frames) in [(48_000, 20), (96_000, 40)] {
                let w = at_rate(&song, rate);
                let expected = match speed {
                    "1" => frames,
                    "1/2" => frames * 2,
                    "4/3" => frames * 3 / 4,
                    _ => frames / 2,
                };
                assert_eq!(w.end - w.first, expected, "{speed} at {rate}");
                assert_eq!((w.fade_in, w.fade_out), (expected, 0), "{speed} at {rate}");
            }
        }
    }
}

/// The longest file that we play has 2^40 frames, which is 265 days of 48 kHz.
#[test]
fn the_furthest_window_that_there_is_ends_at_the_end_of_its_file() {
    const MOST: u64 = 1_099_511_627_776;
    let last = json!({"from":"1099511627775", "to":"18446744073709551615", "backwards":true});
    let song = read(&plain(48_000, MOST), &last);
    // Its last frame is 2 frames of 96 kHz, and is at 1,010,176,308,018.28 of 44.1 kHz, where
    // the file ends at 1,010,176,308,019.2.
    for (rate, first, end) in [
        (48_000, 1_099_511_627_775, 1_099_511_627_776),
        (96_000, 2_199_023_255_550, 2_199_023_255_552),
        (44_100, 1_010_176_308_018, 1_010_176_308_020),
    ] {
        let w = at_rate(&song, rate);
        assert_eq!((w.first, w.end), (first, end), "{rate}");
        assert_eq!(w.frame_at(0), Some(end - 1), "{rate}");
        assert_eq!(w.frame_at(end - first), None, "{rate}");
    }
    let slow = read(&song, &json!({"speed":"1/2", "from":"0"}));
    assert_eq!(at_rate(&slow, 48_000).end, 2_199_023_255_552);
    // One more frame is too many, whichever part of it is asked for.
    let longer = plain(48_000, MOST + 1);
    for patch in [last, json!({"to":"20"}), json!({"speed":"2"})] {
        assert_kept(&with(&longer, &patch), "played", &patch.to_string());
    }
}

/// 59 frames of 96 kHz are 27.1 of 44.1 kHz, so that has 28 with the last one, and an edit
/// can be about that one alone. In the file it begins at frame 27 * 320/147 of 59.
#[test]
fn an_edit_of_the_last_rounded_frame_still_plays() {
    let mut song = plain(96_000, 59);
    // At 120 beats a minute a beat has 22,050 frames.
    song.clips[0].sounds[0].offset = q(27, 22_050);
    let selection = song.clip_sounds(0, 44_100).unwrap();
    let plan = selection.edit(None, SoundChange::Reverse).unwrap();
    song.apply(&plan);
    let window = at_rate(&song, 44_100);
    assert_eq!((window.first, window.end, window.reverse), (27, 28, true));
    let reading = &written(&song)["clips"][0]["sounds"][0]["reading"];
    assert_eq!(
        (&reading["from"], reading.get("to")),
        (&json!("2880/49"), None)
    );
    assert_eq!(Project::from_text(&song.to_text()), Ok(song));
}

/// One that can't be read costs nothing beside it, and is never played with what was left
/// of it.
#[test]
fn an_unreadable_sound_never_turns_into_a_longer_or_different_reading() {
    let whole = plain(48_000, 96_000);
    let good = json!({"number":2, "at":"2", "reading":
        {"sound":whole.sounds[0].id, "from":"9", "to":"20", "future":{"keep":55}}});
    let mut edited = good.clone();
    edited["at"] = json!("0");
    edited["number"] = json!(1);
    edited["reading"]["fade_in"] = json!("1/6000");
    let reading = |name: &str, value: Value| {
        let mut reading = edited["reading"].clone();
        reading[name] = value;
        reading
    };
    for (field, value) in [
        ("reading", reading("to", json!("short"))),
        ("reading", reading("backwards", json!(12))),
        ("reading", json!([0, 1])),
        ("reading", json!(null)),
        (
            "join",
            json!({"before":"1", "reading":reading("to", json!("bad"))}),
        ),
        ("join", json!(false)),
        ("join", json!(null)),
        ("length", json!("soon")),
        ("offset", json!("bad")),
        ("at", json!([])),
    ] {
        let mut bad = edited.clone();
        bad[field] = value.clone();
        let mut text = written(&whole);
        text["clips"][0]["sounds"] = json!([bad, good]);
        let open = Project::read(&text.to_string()).unwrap();
        let said = "a sound in Marker, which can't be read and is kept";
        assert_eq!(open.mended, [said], "{field} {value}");
        assert_eq!(written(&open.project), text, "{field} {value}");
        let ready = open.project.song(48_000).unwrap();
        let [cut] = ready.clips()[0].cuts() else {
            panic!("only the good one plays: {field} {value}");
        };
        assert_eq!(cut.at, q(2, 1));
    }
}

use project::{SoundChange, TempoPoint};
fn q(n: i64, d: u32) -> Quarters {
    Quarters::new(n, d).expect("a fraction")
}

fn edit(song: &mut Project, change: SoundChange) {
    let selection = [(0, song.tracks[0].placements[0])];
    let plan = song
        .edit_sounds(&selection, 48_000, change)
        .expect("a sound to change");
    song.apply(&plan);
}

#[test]
fn reverse_twice_plays_a_sound_with_an_offset_and_a_gap_as_before() {
    let mut song = plain(44_100, 44_100);
    let cut = &mut song.clips[0].sounds[0];
    cut.reading.from = Exact::whole(7);
    cut.offset = q(1, 2);
    cut.at = q(1, 1);
    let text = song.to_text();
    edit(&mut song, SoundChange::Reverse);
    let w = at_rate(&song, 48_000);
    // Seven frames at 44.1 become eight at 48. Half a beat adds 12,000.
    assert_eq!((w.first, w.end), (12_008, 48_000));
    assert_eq!(w.frame_at(0), Some(47_999));
    assert_eq!(w.frame_at(35_991), Some(12_008));
    assert_eq!(w.frame_at(35_992), None);
    // Half a beat of it was missing. The frame of 48 kHz where that ended is frame
    // 7 + 11,025 of the file, and from now on it begins there.
    edit(&mut song, SoundChange::Reverse);
    let reading = json!({"sound": song.sounds[0].id, "from": "11032"});
    let cut = json!([{"number": 1, "at": "1", "reading": reading}]);
    assert_eq!(written(&song)["clips"][0]["sounds"], cut);
    // It plays the same as before the edits.
    let old = Project::from_text(&text).unwrap();
    let heard = |song: &Project| {
        let song = song.song(44_100).unwrap();
        let performance = model::Performance::new(&song);
        let end = timing::Occurrence::new(400_000);
        performance.clone().play(&song, 0, end).unwrap().sounds
    };
    let from = |song: &Project| {
        let cues = heard(song).into_iter();
        let places = cues.map(|(at, cue)| match cue {
            model::Cue::Sound { at: from, .. } => (at.get(), Some(from)),
            _ => (at.get(), None),
        });
        places.collect::<Vec<_>>()
    };
    let expected = [(22_050, Some(11_032)), (88_200, None)];
    assert_eq!(
        (&*from(&old), &*from(&song)),
        (&expected[..], &expected[..])
    );
}

#[test]
fn one_source_once_at_its_first_selected_placement_using_both_rounded_edges() {
    let mut song = plain(48_000, 1_000_000);
    song.tempos.push(TempoPoint {
        at: q(1, 1),
        speed: q(60, 1),
        ramp: false,
    });
    song.clips[0].sounds[0].length = Some(q(1, 1));
    let p = &mut song.tracks[0].placements[0];
    p.at = q(1, 4);
    let p = *p;
    let other = Placement {
        at: q(8, 1),
        id: project::Id::new(),
        ..p
    };
    song.tracks.push(Track {
        placements: vec![other],
        ..Track::default()
    });
    let edit = song
        .edit_sounds(&[(1, other), (0, p)], 48_000, SoundChange::Reverse)
        .unwrap();
    song.apply(&edit);
    let w = at_rate(&song, 48_000);
    // Three quarters of the first beat at 120, a quarter of the next at 60.
    assert_eq!(w.end, 30_000);
    assert!(w.reverse);
    song.tempos.clear();
    assert_eq!(at_rate(&song, 48_000), w);
    let mut short = plain(48_000, 200);
    short.clips[0].sounds[0].at = q(1, 48_000);
    short.clips[0].sounds[0].length = Some(q(5, 48_000));
    let change = short
        .edit_sound(0, Some(0), 48_000, SoundChange::Reverse)
        .unwrap();
    short.apply(&change);
    // Ceiling of 3 minus ceiling of 0.5 is two frames, not three.
    assert_eq!(at_rate(&short, 48_000).end, 2);
}

#[test]
fn a_fade_follows_listening_order_and_can_be_removed_without_rounding_the_start() {
    let mut song = plain(48_000, 20);
    let before = song.clone();
    edit(&mut song, SoundChange::FadeIn(4));
    edit(&mut song, SoundChange::FadeOut(5));
    edit(&mut song, SoundChange::Reverse);
    let window = at_rate(&song, 48_000);
    assert_eq!(
        (window.fade_in, window.fade_out, window.reverse),
        (4, 5, true)
    );
    assert_eq!(
        (window.frame_at(1), window.gain_at(1)),
        (Some(18), 1.0 / 3.0)
    );
    assert_eq!((window.frame_at(18), window.gain_at(18)), (Some(1), 0.25));
    let selected = [(0, song.tracks[0].placements[0])];
    for n in [1, 16, u64::MAX] {
        song.edit_sounds(&selected, 48_000, SoundChange::FadeIn(n))
            .expect_err("invalid or overlapping");
    }
    edit(&mut song, SoundChange::ClearFades);
    assert!(at_rate(&song, 48_000).reverse);
    edit(&mut song, SoundChange::Reverse);
    assert_eq!(song, before);
}

#[test]
fn changing_one_of_two_unsorted_cuts_keeps_the_neighbor_and_uses_its_start_as_a_limit() {
    let mut song = plain(48_000, 300_000);
    let cut = song.clips[0].sounds[0].clone();
    song.clips[0].sounds.insert(
        0,
        Cut {
            reading: Reading {
                from: Exact::whole(4),
                ..cut.reading.clone()
            },
            at: q(1, 3),
            ..cut
        },
    );
    let later = song.clips[0].sounds[0].clone();
    let plan = song
        .edit_sound(0, Some(1), 48_000, SoundChange::Reverse)
        .unwrap();
    song.apply(&plan);
    assert_eq!(song.clips[0].sounds[0], later);
    let end = song.clips[0].sounds[1].reading.to;
    assert_eq!(end, Some(Exact::whole(8_000)));
}

#[test]
fn a_batch_cannot_change_the_wrong_source_after_a_move_or_a_tempo_edit() {
    let song = plain(48_000, 120_000);
    let selected = [(0, song.tracks[0].placements[0])];
    let change = song
        .edit_sounds(&selected, 48_000, SoundChange::Reverse)
        .unwrap();
    for i in 0..4 {
        let mut moved = song.clone();
        match i {
            0 => moved.speed = q(130, 1),
            1 => moved.tracks[0].placements[0].at = q(1, 1),
            2 => moved.clips[0].sounds[0].reading.from = Exact::whole(10),
            _ => moved.sounds[0].rate = 44_100,
        }
        let before = moved.clone();
        moved.apply(&change);
        assert_eq!(moved, before);
    }
}

#[test]
fn edit_two_sound_settings_together_or_target_one_cut_with_a_preview_at_the_current_rate() {
    use project::{SoundChange, SoundSettings};
    let mut song = plain(48_000, 480_000);
    let one = song.clips[0].sounds[0].clone();
    song.clips[0].sounds.push(Cut {
        reading: Reading {
            from: Exact::whole(19),
            ..one.reading.clone()
        },
        at: q(1, 1),
        ..one
    });
    let selection = song.clip_sounds(0, 48_000).unwrap();
    assert_eq!(selection.pieces().len(), 2);
    let settings = SoundSettings {
        gain: None,
        speed: None,
        reverse: Some(true),
        fade_in: Some(32),
        fade_out: Some(120),
    };
    let view = selection.preview(1, settings).unwrap();
    assert_eq!(
        (
            view.first,
            view.end,
            view.fade_in,
            view.fade_out,
            view.reverse
        ),
        (19, 72_019, 32, 120, true)
    );
    let plan = selection.edit(None, SoundChange::Set(settings)).unwrap();
    assert_eq!(song.clips[0].sounds[1].reading.to, None);
    song.apply(&plan);
    assert_eq!(
        song.cut(&song.clips[0].sounds[1], 48_000).unwrap().window(),
        Some(view)
    );
    assert_eq!(at_rate(&song, 48_000).fade_out, 120);
    let again = song
        .selected_sounds(&[(0, song.tracks[0].placements[0])], 96_000)
        .unwrap();
    let settings = SoundSettings {
        fade_in: Some(30),
        ..SoundSettings::default()
    };
    let view = again.preview(0, settings).unwrap();
    assert_eq!((view.fade_in, view.fade_out, view.reverse), (30, 240, true));
    let plan = again.edit(Some(0), SoundChange::Set(settings)).unwrap();
    song.apply(&plan);
    assert_eq!(at_rate(&song, 96_000), view);
    assert_eq!(at_rate(&song, 48_000).fade_in, 15);
    let fade_in = Exact::new(32, 48_000).unwrap();
    assert_eq!(song.clips[0].sounds[1].reading.fade_in, fade_in);
}

#[test]
fn both_handles_can_move_in_one_edit_without_overlapping_on_the_way() {
    use project::SoundSettings;
    let mut song = plain(48_000, 20);
    edit(&mut song, SoundChange::FadeOut(14));
    let selection = song.clip_sounds(0, 48_000).unwrap();
    let settings = SoundSettings {
        gain: None,
        speed: None,
        fade_in: Some(14),
        fade_out: Some(6),
        reverse: None,
    };
    let plan = selection.edit(None, SoundChange::Set(settings)).unwrap();
    song.apply(&plan);
    let w = at_rate(&song, 48_000);
    assert_eq!((w.fade_in, w.fade_out), (14, 6));
    assert_eq!(
        song.edit_sound(0, None, 48_000, SoundChange::Set(settings))
            .unwrap_err(),
        "No sound edits to apply"
    );
}

#[test]
fn a_damaged_crossfade_never_exposes_a_whole_file() {
    let whole = plain(48_000, 96_000);
    let sound = json!(whole.sounds[0].id);
    let text = |fade_in: &str, join: &Value| {
        let mut text = with(&whole, &json!({"to":"24000", "fade_in":fade_in}));
        text["clips"][0]["sounds"][0]["join"] = join.clone();
        text
    };
    let good = json!({"before":"1", "reading":{"sound":sound, "from":"0"}});
    let song = Project::from_text(&text("1/6000", &good).to_string()).unwrap();
    assert_eq!(song.clips[0].sounds.len(), 1);
    let reading = |patch: Value| {
        let mut join = good.clone();
        for (name, value) in patch.as_object().expect("names and values") {
            join["reading"][name] = value.clone();
        }
        join
    };
    for (how, fade_in, join) in [
        // Nobody would hear it under a fade in that isn't there.
        ("played", "0", good.clone()),
        (
            "played",
            "1/6000",
            json!({"before":"-1", "reading":good["reading"]}),
        ),
        (
            "played",
            "1/6000",
            reading(json!({"sound":project::Id::new()})),
        ),
        ("played", "1/6000", reading(json!({"from":"96000"}))),
        ("played", "1/6000", reading(json!({"to":"0"}))),
        ("played", "1/6000", reading(json!({"advance":"2"}))),
        ("read", "1/6000", reading(json!({"to":null}))),
        ("read", "1/6000", reading(json!({"speed":"9"}))),
        ("read", "1/6000", json!({"reading":good["reading"]})),
        ("read", "1/6000", json!({"before":"1"})),
        ("read", "1/6000", json!([])),
        ("read", "1/6000", json!(["1", {}])),
    ] {
        let mut text = text(fade_in, &join);
        if fade_in == "0" {
            let reading = text.pointer_mut("/clips/0/sounds/0/reading").unwrap();
            reading.as_object_mut().unwrap().remove("fade_in");
        }
        assert_kept(&text, how, &join.to_string());
    }
}

#[test]
fn a_crossfade_carries_both_files_even_when_no_other_clip_uses_them() {
    let mut p = plain(48_000, 96_000);
    let other = Sound::new(Path::new("Other.wav"), "c1".repeat(32), (48_000, 96_000, 2));
    let id = other.id;
    p.sounds.push(other);
    let mut text = with(&p, &json!({"to":"24000", "fade_in":"8/375"}));
    let join = json!({"before":"1", "future":"one", "reading":
        {"sound":id, "from":"67", "to":"70067", "backwards":true, "future":"two"}});
    text["clips"][0]["sounds"][0]["join"] = join;
    let song = Project::from_text(&text.to_string()).unwrap();
    assert_eq!(song.heard_sounds().count(), 2);
    assert_eq!(song.sounds_by_track()[0].len(), 2);
    assert_eq!(song.playback_by_track(48_000)[0].len(), 2);
    assert_eq!(written(&song), text);
}

#[test]
fn the_ordinary_sound_editor_cannot_leave_a_crossfade_with_one_end_missing() {
    let whole = plain(48_000, 192_000);
    let sound = whole.sounds[0].id;
    let mut text = written(&whole);
    text["clips"][0]["sounds"] = json!([
        {"at":"0", "reading":{"sound":sound, "from":"0"}},
        {"at":"1", "reading":{"sound":sound, "from":"0", "to":"72000", "fade_in":"1/48"},
            "join":{"before":"1", "reading":{"sound":sound, "from":"0"}}},
    ]);
    let project = Project::from_text(&text.to_string()).unwrap();
    project
        .edit_sound(0, Some(1), 48_000, SoundChange::ClearFades)
        .expect_err("the partner still needs the ramp");
    project
        .edit_sound(0, Some(0), 48_000, SoundChange::Reverse)
        .expect_err("the tail must read in the same direction");
}

#[path = "windows/gain.rs"]
mod gain;
#[path = "windows/speed.rs"]
mod speed;
