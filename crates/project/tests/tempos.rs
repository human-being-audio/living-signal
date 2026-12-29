//! Tempo points and time signatures: how a file has them, and how they are edited.

use project::{
    Clip, Edit, History, MeterChange, Note, OpenError, Placement, Project, Region, Row, TempoEdit,
    TempoPoint, Track,
};
use serde_json::{Value, json};
use timing::{Curve, Meter, MeterMap, Pulse, Quarters, Tempo, TempoMap};

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn hold(at: Quarters, speed: Quarters) -> TempoPoint {
    let ramp = false;
    TempoPoint { at, speed, ramp }
}

fn ramp(at: Quarters, speed: Quarters) -> TempoPoint {
    let ramp = true;
    TempoPoint { at, speed, ramp }
}

const fn meter(bar: u32, beats: u8, unit: u8) -> MeterChange {
    MeterChange { bar, beats, unit }
}

/// A song with one track that plays for a while.
fn song(speed: i64, tempos: &[TempoPoint], meters: &[MeterChange]) -> Project {
    let clip = Clip {
        length: q(4, 1),
        ..Clip::default()
    };
    let placed = Placement {
        clip: 0,
        at: Quarters::ZERO,
        length: q(64, 1),
        offset: Quarters::ZERO,
        ..Placement::default()
    };
    Project {
        speed: q(speed, 1),
        tempos: tempos.to_vec(),
        meters: meters.to_vec(),
        clips: vec![clip].into(),
        tracks: vec![Track {
            placements: vec![placed],
            ..Track::default()
        }]
        .into(),
        scenes: vec![Row::default()].into(),
        ..Project::default()
    }
}

fn pulse(project: &Project) -> Pulse {
    let song = project.song(48_000).expect("it can be played");
    song.pulse().clone()
}

#[test]
fn a_song_that_says_nothing_of_them_keeps_one_speed() {
    for speed in [120, 174] {
        let project = Project::from_text(&song(speed, &[], &[]).to_text()).unwrap();
        for rate in [44_100, 192_000] {
            let alone = Tempo::at_speed(rate, q(speed, 1)).unwrap();
            let expected = Pulse::from(TempoMap::steady(alone).unwrap());
            assert_eq!(project.song(rate).unwrap().pulse(), &expected);
        }
        let written: Value = serde_json::from_str(&project.to_text()).unwrap();
        for new in ["tempos", "meters", "needs"] {
            assert_eq!(written.get(new), None, "it has nothing of it to say");
        }
    }
}

#[test]
fn a_file_has_its_tempos_and_time_signatures_as_they_were_written() {
    let project = song(
        120,
        &[ramp(q(4, 1), q(120, 1)), hold(q(64, 3), q(17_433, 100))],
        &[meter(0, 7, 8), meter(16, 4, 4)],
    );
    let written: Value = serde_json::from_str(&project.to_text()).unwrap();
    assert_eq!(written["version"], 4);
    assert_eq!(written["speed"], "120");
    let tempos = json!([
        {"at": "4", "speed": "120", "ramp": true},
        {"at": "64/3", "speed": "17433/100"},
    ]);
    assert_eq!(written["tempos"], tempos);
    let meters = json!([
        {"bar": 0, "beats": 7, "unit": 8},
        {"bar": 16, "beats": 4, "unit": 4},
    ]);
    assert_eq!(written["meters"], meters);
    assert_eq!(Project::from_text(&project.to_text()).unwrap(), project);

    // The song holds its first speed up to the first point, and 4/4 to the first bar
    // that says otherwise.
    let point = |at, speed, curve| timing::TempoPoint { at, speed, curve };
    let points = [
        point(q(0, 1), q(120, 1), Curve::Hold),
        point(q(4, 1), q(120, 1), Curve::Ramp),
        point(q(64, 3), q(17_433, 100), Curve::Hold),
    ];
    for rate in [44_100, 96_000] {
        let song = project.song(rate).unwrap();
        assert_eq!(song.tempo().points(), points);
        assert_eq!(song.tempo().sample_rate(), rate);
        let bars = [-1, 0, 15, 16].map(|bar| song.meters().meter_in(bar));
        let [seven, four] = [(7, 8), (4, 4)].map(|(n, unit)| Meter::new(n, unit).unwrap());
        assert_eq!(bars, [seven, seven, seven, four]);
    }
    let later = song(120, &[], &[meter(3, 5, 4)]);
    let bars = pulse(&later).meters;
    assert_eq!(bars.bar_start(4), Ok(q(12 + 5, 1)));
}

#[test]
fn what_cannot_be_played_is_refused_in_words() {
    let whole = |name: &str, value: Value| {
        let text = song(120, &[], &[]).to_text();
        let mut file: Value = serde_json::from_str(&text).unwrap();
        file[name] = value;
        match Project::from_text(&file.to_string()) {
            Err(OpenError::Broken(why)) => why,
            other => panic!("{other:?}"),
        }
    };
    let tempos = |points: &[(&str, &str, bool)]| {
        let point = |(at, speed, ramp): &(&str, &str, bool)| json!({"at": at, "speed": speed, "ramp": ramp});
        whole("tempos", points.iter().map(point).collect())
    };
    for (points, why) in [
        (&[("8", "0", false)][..], "the tempo at bar 3 is too slow"),
        (
            &[("8", "999/1000", false)],
            "the tempo at bar 3 is too slow",
        ),
        (&[("9", "1001", false)], "the tempo in bar 3 is too fast"),
        (
            &[("8", "1000/11", false)],
            "the tempo at bar 3 is finer than can be played",
        ),
        (
            &[("8", "90", false), ("4", "90", false)],
            "the tempo at bar 2 comes after a later one",
        ),
        (
            &[("-4", "90", false)],
            "the tempo at bar 0 comes after a later one",
        ),
        (
            &[("800001/100000", "90", false)],
            "the tempo in bar 3 is not on a beat that can be played",
        ),
        (
            &[("4", "1", false), ("500000000000", "2", false)],
            "the tempo at bar 125000000001 is too far into the song",
        ),
        (
            &[("4", "1", true), ("200000", "2", false)],
            "the tempo at bar 2 takes too long to reach the next",
        ),
    ] {
        assert_eq!(tempos(points), why, "{points:?}");
    }
    assert_eq!(whole("speed", json!("1001")), "the tempo is too fast");
    assert_eq!(
        whole("speed", json!("1/2")),
        "the tempo at bar 1 is too slow"
    );
    let meters = |changes: &[(u32, u8, u8)]| {
        let change =
            |(bar, beats, unit): &(u32, u8, u8)| json!({"bar": bar, "beats": beats, "unit": unit});
        whole("meters", changes.iter().map(change).collect())
    };
    for (changes, why) in [
        (
            &[(4, 5, 3)][..],
            "there is no time signature of 5/3 for bar 5",
        ),
        (&[(0, 0, 4)], "there is no time signature of 0/4 for bar 1"),
        (
            &[(0, 100, 4)],
            "there is no time signature of 100/4 for bar 1",
        ),
        (
            &[(4, 5, 4), (4, 6, 4)],
            "the time signature of bar 5 comes after a later one",
        ),
    ] {
        assert_eq!(meters(changes), why, "{changes:?}");
    }
}

/// A ramp counts in frames, so one that fits at 48 kHz can be too long at 192.
#[test]
fn a_song_that_opens_plays_at_every_sample_rate() {
    // 2^33 frames are 12.4 hours at 192 kHz, and 49.7 at 48.
    let ramp_of = |beats: i64| {
        song(
            60,
            &[ramp(q(4, 1), q(1, 1)), hold(q(4 + beats, 1), q(2, 1))],
            &[],
        )
    };
    // At 1.5 on average, 1,100 beats take 12.2 hours.
    for (beats, opens) in [(1_100, true), (1_200, false)] {
        let project = ramp_of(beats);
        project.song(48_000).unwrap();
        let read = Project::from_text(&project.to_text());
        assert_eq!(read.is_ok(), opens, "{beats} beats");
    }
}

fn edited(project: &Project, edit: TempoEdit) -> Project {
    let mut project = project.clone();
    project.apply(&Edit::Tempo(edit));
    project
}

/// How it reads for a musician: every point, the first one included.
fn points(project: &Project) -> Vec<TempoPoint> {
    project.tempo_points()
}

#[test]
fn a_tempo_point_is_added_changed_and_removed() {
    let start = song(120, &[], &[]);
    assert_eq!(points(&start), [hold(q(0, 1), q(120, 1))]);
    let added = edited(&start, TempoEdit::Add(hold(q(16, 1), q(140, 1))));
    let two = [hold(q(0, 1), q(120, 1)), hold(q(16, 1), q(140, 1))];
    assert_eq!(points(&added), two);
    let between = edited(&added, TempoEdit::Add(ramp(q(8, 1), q(120, 1))));
    let three = [two[0], ramp(q(8, 1), q(120, 1)), two[1]];
    assert_eq!(points(&between), three);
    // There already is one.
    let same = edited(&between, TempoEdit::Add(hold(q(8, 1), q(90, 1))));
    assert_eq!(points(&same), [two[0], hold(q(8, 1), q(90, 1)), two[1]]);

    let change = |point, at, speed| TempoEdit::Change { point, at, speed };
    let moved = edited(&between, change(1, q(12, 1), q(125, 1)));
    assert_eq!(points(&moved)[1], ramp(q(12, 1), q(125, 1)));
    // It stops at its neighbors, and can share their beat.
    let stopped = edited(&between, change(1, q(99, 1), q(200, 1)));
    let there = [two[0], ramp(q(16, 1), q(200, 1)), two[1]];
    assert_eq!(points(&stopped), there);
    let stopped = edited(&between, change(2, q(3, 1), q(140, 1)));
    assert_eq!(points(&stopped)[2].at, q(8, 1));
    // The first stays where the song begins.
    let first = edited(&between, change(0, q(5, 1), q(60, 1)));
    assert_eq!(points(&first)[0], hold(q(0, 1), q(60, 1)));
    assert_eq!(first.speed, q(60, 1));
    // As far as it can be set.
    for (speed, stops) in [(q(5_000, 1), q(1_000, 1)), (q(0, 1), q(1, 1))] {
        let far = edited(&between, change(1, q(8, 1), speed));
        assert_eq!(points(&far)[1].speed, stops);
    }

    let ramps = |point, ramp| TempoEdit::Ramp { point, ramp };
    let up = edited(&between, ramps(0, true));
    assert_eq!(points(&up)[0], ramp(q(0, 1), q(120, 1)));
    assert_eq!(up.speed, q(120, 1));
    assert_eq!(edited(&up, ramps(0, false)), between);
    assert!(!points(&edited(&between, ramps(1, false)))[1].ramp);

    let gone = edited(&between, TempoEdit::Remove(1));
    assert_eq!(gone, added);
    assert_eq!(edited(&added, TempoEdit::Remove(1)), start);
    let first = edited(&between, TempoEdit::Remove(0));
    assert_eq!(first, between, "a song has to go at some speed");
    for edit in [
        TempoEdit::Remove(9),
        ramps(9, true),
        change(9, q(0, 1), q(90, 1)),
        // No song has one there, or at such a speed.
        TempoEdit::Add(hold(q(-1, 1), q(90, 1))),
        TempoEdit::Add(hold(q(1, 100_000), q(90, 1))),
        TempoEdit::Add(hold(q(5, 1), q(1_000, 11))),
    ] {
        assert_eq!(edited(&between, edit.clone()), between, "{edit:?}");
    }
}

#[test]
fn a_time_signature_is_set_and_removed_at_its_bar() {
    let start = song(120, &[], &[]);
    let set = |project: &Project, bar, beats, unit| {
        let mut project = project.clone();
        let meter = Meter::new(beats, unit);
        project.apply(&Edit::Meter { bar, meter });
        project
    };
    let gone = |project: &Project, bar| {
        let mut project = project.clone();
        project.apply(&Edit::Meter { bar, meter: None });
        project
    };
    let one = set(&start, 4, 7, 8);
    assert_eq!(one.meters, [meter(4, 7, 8)]);
    let two = set(&one, 0, 3, 4);
    assert_eq!(two.meters, [meter(0, 3, 4), meter(4, 7, 8)]);
    let three = set(&two, 2, 5, 4);
    assert_eq!(
        three.meters,
        [meter(0, 3, 4), meter(2, 5, 4), meter(4, 7, 8)]
    );
    assert_eq!(set(&three, 2, 6, 4).meters[1], meter(2, 6, 4));
    assert_eq!(gone(&three, 2), two);
    assert_eq!(gone(&two, 0), one, "it is 4/4 again");
    assert_eq!(gone(&one, 3), one, "there was none");
    // What it was already is nothing to say.
    assert_eq!(set(&one, 4, 4, 4), start);
    assert_eq!(set(&one, 2, 4, 4), one);
    assert_eq!(set(&one, 0, 4, 4), one);
}

#[test]
fn each_of_these_is_one_step_with_a_name() {
    let mut history = History::new(song(120, &[], &[]));
    let mut names = vec![];
    let mut versions = vec![history.now().clone()];
    let (at, speed) = (q(9, 1), q(150, 1));
    for edit in [
        Edit::Tempo(TempoEdit::Add(hold(q(8, 1), q(140, 1)))),
        Edit::Tempo(TempoEdit::Change {
            point: 1,
            at,
            speed,
        }),
        Edit::Tempo(TempoEdit::Ramp {
            point: 0,
            ramp: true,
        }),
        Edit::Tempo(TempoEdit::Remove(1)),
        Edit::Meter {
            bar: 1,
            meter: Meter::new(7, 8),
        },
        Edit::Meter {
            bar: 1,
            meter: None,
        },
    ] {
        history.edit(edit.name(), |project| project.apply(&edit));
        names.push(history.undo_name().unwrap().to_owned());
        versions.push(history.now().clone());
    }
    let expected = [
        "Add tempo",
        "Tempo",
        "Tempo ramp",
        "Delete tempo",
        "Time signature",
        "Time signature",
    ];
    assert_eq!(names, expected);
    while let Some(version) = versions.pop() {
        assert_eq!(history.now(), &version);
        assert_eq!(history.undo(), !versions.is_empty());
    }
}

/// Whatever else is done to a song, it goes as it went.
#[test]
fn other_edits_leave_the_tempo_alone() {
    let mut project = song(
        120,
        &[ramp(q(4, 1), q(120, 1)), hold(q(8, 1), q(90, 1))],
        &[meter(1, 7, 8)],
    );
    let before = pulse(&project);
    let note = Note {
        length: q(1, 1),
        key: 60,
        ..Note::default()
    };
    let placed = project.tracks[0].placements[0];
    for edit in [
        Edit::Notes {
            clip: 0,
            remove: vec![],
            add: vec![note],
        },
        Edit::Length {
            clip: 0,
            length: q(7, 2),
        },
        Edit::Place {
            remove: vec![(0, placed)],
            add: vec![(
                0,
                Placement {
                    at: q(5, 1),
                    ..placed
                },
            )],
        },
        Edit::AddTrack,
        Edit::AddScene,
        Edit::RemoveTrack(0),
        Edit::Loop(Region {
            at: q(5, 1),
            length: q(9, 1),
            on: true,
        }),
    ] {
        project.apply(&edit);
        assert_eq!(pulse(&project), before, "{edit:?}");
    }
}

#[test]
fn a_new_clip_is_a_bar_of_its_song() {
    let mut project = song(120, &[], &[meter(0, 3, 4), meter(2, 7, 8)]);
    project.tracks[0].placements.clear();
    project.apply(&Edit::NewClip { track: 0, row: 0 });
    assert_eq!(project.clips[1].length, q(3, 1));
    // The third bar is from beat 6 to 9.5.
    let at = q(6, 1);
    project.apply(&Edit::NewClipAt { track: 0, at });
    assert_eq!(project.clips[2].length, q(7, 2));
    assert_eq!(project.tracks[0].placements[0].length, q(7, 2));
    assert_eq!(MeterMap::default().bar_start(1), Ok(q(4, 1)));
}

fn repeated(project: &Project, quarters: u32, all: bool) -> model::Song {
    let original = project.song(48_000).expect("test song");
    let live = model::Performance::new(&original)
        .in_loop(project.looping().expect("loop enabled"))
        .expect("loop fits");
    let end = Quarters::whole(quarters);
    if all {
        live.capture(&original, end).expect("whole performance")
    } else {
        live.take(&original, end).expect("one take")
    }
}

#[test]
fn an_unrolled_capture_reopens_with_the_speed_at_each_return() {
    let mut project = song(
        120,
        &[hold(q(2, 1), q(60, 1)), hold(q(4, 1), q(80, 1))],
        &[],
    );
    project.region = Region {
        at: q(1, 1),
        length: q(2, 1),
        on: true,
    };
    let mut file: Value = serde_json::from_str(&project.to_text()).unwrap();
    file["tempos"][0]["future"] = json!("still here");
    file["tempos"][1]["future"] = json!("out of the loop");
    let project = Project::from_text(&file.to_string()).unwrap();
    let all = repeated(&project, 5, true);
    let written = project
        .try_with_recorded(&all, &std::collections::HashMap::new())
        .unwrap();
    let saved = written.to_text();
    let reopened = Project::from_text(&saved).unwrap();
    let played = reopened.song(48_000).unwrap();
    // Two fast quarters, a slow one, then the same fast and slow pair.
    for (quarter, frame) in (0..).zip([0, 24_000, 48_000, 96_000, 120_000, 168_000]) {
        assert_eq!(played.tempo().frame_at(q(quarter, 1)).unwrap().get(), frame);
    }
    assert!(!reopened.region.on);
    assert_eq!(reopened.region.at, q(1, 1));
    assert!(saved.contains("still here"));
    assert!(!saved.contains("out of the loop"));
}

#[test]
fn the_bars_in_a_written_performance_follow_the_repeats() {
    let mut project = song(120, &[], &[meter(0, 4, 4), meter(1, 3, 4), meter(2, 5, 4)]);
    project.region = Region {
        at: q(0, 1),
        length: q(7, 1),
        on: true,
    };
    let mut file: Value = serde_json::from_str(&project.to_text()).unwrap();
    file["meters"][1]["future"] = json!("three");
    file["meters"][2]["future"] = json!("five");
    let project = Project::from_text(&file.to_string()).unwrap();
    let written = project.with_take(&repeated(&project, 14, true));
    let saved = written.to_text();
    let bars = Project::from_text(&saved).unwrap().meters().unwrap();
    for (bar, start) in (0..).zip([0, 4, 7, 11, 14]) {
        assert_eq!(bars.bar_start(bar).unwrap(), q(start, 1));
    }
    assert!(saved.contains("three"));
    assert!(!saved.contains("five"));
}

#[test]
fn an_older_performance_never_overwrites_a_new_tempo_or_meter() {
    let mut project = song(120, &[hold(q(2, 1), q(60, 1))], &[]);
    project.region = Region {
        at: q(1, 1),
        length: q(2, 1),
        on: true,
    };
    let take = repeated(&project, 5, false);
    let all = repeated(&project, 5, true);
    let mut faster = project.clone();
    faster.speed = q(150, 1);
    let mut other_bars = project;
    other_bars.meters = vec![meter(0, 3, 4)];
    for changed in [faster, other_bars] {
        let empty = std::collections::HashMap::new();
        assert_eq!(
            changed.try_with_recorded(&all, &empty).unwrap_err(),
            "The tempo or bars have changed since this performance."
        );
        assert_eq!(changed.with_take(&all), changed);
        let kept = changed.try_with_recorded(&take, &empty).unwrap();
        assert_eq!(kept.speed, changed.speed);
        assert_eq!(kept.meters, changed.meters);
        assert_eq!(kept.tempos, changed.tempos);
        assert!(kept.region.on);
    }
}
