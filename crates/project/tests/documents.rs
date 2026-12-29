use model::{Action, ClipId, NoteEvent, Performance, Scene};
use project::{
    Address, Clip, Control, Device, Does, Edit, Mapping, Note, OpenError, Placement, Project, Row,
    Settings, Slot, Step, Track, Trigger,
};
use timing::{Latency, Occurrence, Quarters, Tempo, TempoMap};

fn q(top: i64, bottom: u32) -> Quarters {
    Quarters::new(top, bottom).expect("a real fraction")
}

fn sketch() -> Project {
    let clip = |name: &str, key| Clip {
        name: name.into(),
        length: q(4, 1),
        notes: vec![Note {
            at: q(1, 4),
            length: q(1, 3),
            key,
            ..Note::default()
        }],
        ..Clip::default()
    };
    let placement = Placement {
        clip: 1,
        at: q(0, 1),
        length: q(16, 1),
        offset: q(1, 1),
        ..Placement::default()
    };
    let mut song = Project {
        name: "Sketch".into(),
        speed: q(17_433, 100),
        clips: vec![clip("Kick", 36), clip("Reese", 29)].into(),
        tracks: vec![
            Track {
                name: "Drums".into(),
                devices: ["kick", "drive"]
                    .map(|kind| Device::new(kind, Settings::new()))
                    .to_vec(),
                ..Track::default()
            },
            Track {
                name: "Bass".into(),
                nudge_microseconds: -10_000,
                placements: vec![placement],
                ..Track::default()
            },
        ]
        .into(),
        scenes: vec![Row {
            name: "Drop".into(),
            slots: vec![Slot::Clip(0), Slot::Stop],
            ..Row::default()
        }]
        .into(),
        controls: vec![Control {
            name: "Oversampling".into(),
            steps: vec![Step::new(q(8, 1), 1.0)],
            ..Control::default()
        }],
        mappings: vec![
            Mapping {
                trigger: Trigger::Note {
                    channel: 9,
                    key: 36,
                },
                does: Does::LaunchSlot { track: 1, row: 0 },
            },
            Mapping {
                trigger: Trigger::Control {
                    channel: 0,
                    number: 20,
                },
                does: Does::BackToArrangement(None),
            },
        ],
        ..Project::default()
    };
    song.controls[0].turns = Address::new(song.tracks[0].devices[1].id, "");
    song
}

#[test]
fn what_is_written_reads_back_the_same() {
    let project = sketch();
    let text = project.to_text();
    assert_eq!(Project::from_text(&text).unwrap(), project);
    assert!(
        text.contains("\"17433/100\"") && text.contains("\"1/3\""),
        "exact, and readable"
    );
    assert!(text.ends_with('\n'));
}

#[test]
fn an_exact_moment_survives_however_odd_it_is() {
    // Where an unquantized launch at 44.1 kHz and 174.33 BPM might land.
    let tempo = Tempo::at_speed(44_100, q(17_433, 100)).unwrap();
    let at = tempo
        .quarters_at(timing::ProjectFrame::new(1_234_567))
        .plus(q(1, 7))
        .unwrap();
    let mut project = sketch();
    project.controls[0].steps[0].at = at;
    let read = Project::from_text(&project.to_text()).unwrap();
    assert_eq!(read.controls[0].steps[0].at, at);
}

#[test]
fn a_project_becomes_a_song_at_any_sample_rate() {
    let project = sketch();
    for rate in [44_100, 48_000, 96_000] {
        let song = project.song(rate).unwrap();
        let tempo = Tempo::at_speed(rate, project.speed).unwrap();
        assert_eq!(song.tempo(), &TempoMap::steady(tempo).unwrap());
        assert_eq!((song.track_count(), song.control_count()), (2, 1));
        assert_eq!(song.track(1)[0].offset, q(1, 1));
        assert_eq!(song.clip(ClipId::new(1)).unwrap().notes()[0].key, 29);
    }
    // Ten milliseconds early.
    assert_eq!(project.nudges(48_000).unwrap(), [0, -480]);
    assert_eq!(project.nudges(44_100).unwrap(), [0, -441]);
    assert_eq!(
        project.scene(0).unwrap(),
        Scene(vec![Action::Launch(ClipId::new(0)), Action::Stop])
    );
    assert_eq!(project.scene(1), None);
}

#[test]
fn an_empty_slot_leaves_its_track_alone_and_a_short_row_is_filled_up() {
    let mut project = sketch();
    project.scenes[0].slots = vec![Slot::Empty];
    assert_eq!(project.scene(0).unwrap(), Scene(vec![Action::Leave; 2]));
    project.scenes[0].slots = vec![Slot::BackToArrangement, Slot::Empty];
    let back = Scene(vec![Action::BackToArrangement, Action::Leave]);
    assert_eq!(project.scene(0).unwrap(), back);
}

#[test]
fn a_take_is_written_into_the_project_and_nothing_else_changes() {
    let project = sketch();
    let song = project.song(48_000).unwrap();
    let mut performance = Performance::new(&song);
    performance
        .commit(&song, &project.scene(0).unwrap(), q(4, 1))
        .unwrap();
    let take = performance.capture(&song, q(8, 1)).unwrap();
    let written = project.with_take(&take);
    assert_eq!(written.song(48_000).unwrap(), take);
    assert_eq!(written.tracks[0].placements.len(), 1);
    let mut undone = written;
    for (track, original) in undone.tracks.iter_mut().zip(&project.tracks) {
        track.placements.clone_from(&original.placements);
    }
    undone.controls.clone_from(&project.controls);
    assert_eq!(
        undone, project,
        "names, nudges, clips and scenes are as they were"
    );
}

#[test]
fn recording_waits_for_capture_even_if_a_new_clip_takes_its_place() {
    let mut project = sketch();
    let song = project.song(48_000).unwrap();
    let mut performance = Performance::new(&song);
    performance.press(0, Occurrence::new(100), Latency::ZERO, NoteEvent::on(60));
    let take = performance.take(&song, q(4, 1)).unwrap();
    project.clips.push(Clip {
        name: "New".into(),
        length: q(4, 1),
        ..Clip::default()
    });
    let written = project.with_take(&take);
    assert_eq!(written.clips[2], project.clips[2]);
    assert_eq!(written.tracks[0].placements[0].clip, 3);
    assert_eq!(written.clips[3].notes[0].key, 60);
}

#[test]
fn recorded_placements_follow_their_clips_even_after_reordering_and_editing() {
    let mut project = sketch();
    let song = project.song(48_000).unwrap();
    let mut performance = Performance::new(&song);
    performance
        .commit(&song, &project.scene(0).unwrap(), q(4, 1))
        .unwrap();
    let take = performance.take(&song, q(8, 1)).unwrap();
    let old = project.clips.remove(0);
    project.clips.push(old);
    project.clips[1].notes[0].key = 40;
    project.tracks[1].placements[0].clip = 0;
    project.scenes[0].slots[0] = Slot::Clip(1);
    let written = project.with_take(&take);
    assert_eq!(written.clips, project.clips);
    assert_eq!(written.tracks[0].placements[0].clip, 1);
    assert_eq!(written.tracks[1].placements[0].clip, 0);
}

#[test]
fn a_pending_take_wraps_its_offset_in_the_shortened_source_clip() {
    let mut project = sketch();
    let source = project.clips[1].id;
    let song = project.song(48_000).unwrap();
    let mut performance = Performance::new(&song);
    performance
        .commit(&song, &project.scene(0).unwrap(), q(4, 1))
        .unwrap();
    let take = performance.take(&song, q(8, 1)).unwrap();
    let old = project.clips.remove(0);
    project.clips.push(old);
    project.tracks[1].placements[0].clip = 0;
    project.scenes[0].slots[0] = Slot::Clip(1);
    project.apply(&Edit::Length {
        clip: 0,
        length: q(3, 4),
    });
    let written = project.with_take(&take);
    let bass = &written.tracks[1].placements;
    assert_eq!(bass.len(), 2);
    for placed in bass {
        assert_eq!(written.clips[placed.clip as usize].id, source);
        assert_eq!(placed.offset, q(1, 4));
    }
    written.song(48_000).expect("the take can play");
}

#[test]
fn a_clip_missing_from_the_project_is_brought_back_only_once() {
    let mut project = sketch();
    let song = project.song(48_000).unwrap();
    let mut performance = Performance::new(&song);
    let scene = project.scene(0).unwrap();
    for beat in [0, 3] {
        performance.commit(&song, &scene, q(beat, 1)).unwrap();
    }
    let take = performance.take(&song, q(6, 1)).unwrap();
    project.clips[0] = Clip {
        name: "Replacement".into(),
        length: q(4, 1),
        ..Clip::default()
    };
    let written = project.with_take(&take);
    assert_eq!(written.clips.len(), 3);
    assert_eq!(written.clips[0], project.clips[0]);
    assert_eq!(written.clips[2].notes[0].key, 36);
    let placements = &written.tracks[0].placements;
    assert_eq!((placements[0].clip, placements[1].clip), (2, 2));
    assert_eq!(written.scenes[0].slots[0], Slot::Clip(0));
}

#[test]
fn played_notes_become_numbered_clips() {
    let mut project = sketch();
    let mut played = |key, number| {
        let song = project.song(48_000).unwrap();
        let mut performance = Performance::new(&song);
        for (frame, event) in [(100, NoteEvent::on(key)), (9_100, NoteEvent::off(key))] {
            performance.press(0, Occurrence::new(frame), Latency::ZERO, event);
        }
        let take = performance.capture(&song, q(8, 1)).unwrap();
        project = project.with_take(&take);
        assert_eq!(project.song(48_000).unwrap(), take);
        let clip = project.clips.last().unwrap();
        assert_eq!(clip.name, format!("Take {number}"));
        assert_eq!(clip.length, q(4, 1));
        assert_eq!(clip.notes.last().unwrap().key, key);
    };
    played(60, 1);
    played(62, 2);
    assert_eq!(project.clips.len(), 4);
}

#[test]
fn what_we_do_not_recognize_is_kept() {
    let text = sketch().to_text();
    let text = text
        .replacen(
            "\"name\": \"Sketch\"",
            "\"name\": \"Sketch\", \"mood\": [\"dark\", 7]",
            1,
        )
        .replacen(
            "\"name\": \"Bass\"",
            "\"name\": \"Bass\", \"color\": \"#c33\"",
            1,
        )
        .replacen(
            "\"name\": \"Kick\"",
            "\"name\": \"Kick\", \"swing\": {\"by\": 0.5}",
            1,
        );
    let project = Project::from_text(&text).unwrap();
    let again = project.to_text();
    for kept in [
        "\"mood\"",
        "\"dark\"",
        "\"color\": \"#c33\"",
        "\"swing\"",
        "0.5",
    ] {
        assert!(again.contains(kept), "{kept} was lost");
    }
}

#[test]
fn a_project_from_a_newer_version_is_named_as_that() {
    let text = sketch()
        .to_text()
        .replacen("\"version\": 4", "\"version\": 5", 1);
    assert_eq!(
        Project::from_text(&text),
        Err(OpenError::Newer { version: 5 })
    );
    // Even if nothing else about it makes sense to us.
    let text = "{\"format\": \"song\", \"version\": 9, \"name\": 4}";
    assert_eq!(
        Project::from_text(text),
        Err(OpenError::Newer { version: 9 })
    );
    let other = "{\"format\": \"recipe\", \"version\": 1}";
    assert_eq!(Project::from_text(other), Err(OpenError::NotASong));
    assert_eq!(
        Project::from_text("not even JSON"),
        Err(OpenError::NotASong)
    );
}

#[test]
fn a_project_that_could_not_be_played_says_what_is_wrong() {
    let broken = |change: fn(&mut Project)| {
        let mut project = sketch();
        change(&mut project);
        let Err(OpenError::Broken(reason)) = Project::from_text(&project.to_text()) else {
            panic!("it was accepted");
        };
        reason
    };
    let says = |reason: String, words: &str| assert!(reason.contains(words), "{reason}");
    says(broken(|p| p.speed = q(0, 1)), "tempo");
    says(
        broken(|p| p.tracks[1].placements[0].clip = 9),
        "a clip on Bass",
    );
    says(broken(|p| p.clips[0].notes[0].length = q(9, 1)), "clip 0");
    says(
        broken(|p| p.scenes[0].slots[0] = Slot::Clip(7)),
        "launches nothing",
    );
    says(
        broken(|p| p.controls[0].steps[0].at = q(-1, 1)),
        "control 0",
    );
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % sides as u64).expect("small")
    }
}

#[test]
fn damaged_files_are_refused_or_read_and_never_crash() {
    let good = sketch().to_text().into_bytes();
    let (mut refused, mut read) = (0, 0);
    for seed in 1..=20_000 {
        let mut dice = Dice(seed);
        let mut bad = good.clone();
        for _ in 0..=dice.below(4) {
            let at = dice.below(bad.len().max(1));
            match dice.below(5) {
                0 => bad.truncate(at),
                1 if at < bad.len() => bad[at] = dice.below(256).try_into().expect("a byte"),
                2 => bad.splice(at..at, *b"999999999999999999").for_each(drop),
                3 => bad.splice(at..at, *b"-").for_each(drop),
                _ => {
                    let to = (at + dice.below(40)).min(bad.len());
                    bad.drain(at.min(to)..to);
                }
            }
        }
        match Project::from_text(&String::from_utf8_lossy(&bad)) {
            Err(_) => refused += 1,
            Ok(project) => {
                read += 1;
                // Whatever was read can be played and written.
                project.song(48_000).unwrap();
                assert_eq!(Project::from_text(&project.to_text()).unwrap(), project);
            }
        }
    }
    assert!(
        refused > 10_000 && read > 500,
        "{refused} refused, {read} read"
    );
}

/// A clip that repeats a million times in a moment would hang whatever tried to
/// play it.
#[test]
fn a_song_that_would_take_for_ever_to_play_is_refused() {
    let with = |change: fn(&mut Project)| {
        let mut project = sketch();
        change(&mut project);
        Project::from_text(&project.to_text())
    };
    let refused = with(|project| {
        project.clips[0].notes.clear();
        project.clips[0].length = q(1, 65);
    });
    assert!(matches!(refused, Err(OpenError::Broken(_))));
    with(|project| {
        project.clips[0].notes.clear();
        project.clips[0].length = q(1, 64);
    })
    .unwrap();
    for (speed, plays) in [(1_000, true), (1_001, false), (1, true), (0, false)] {
        let mut project = sketch();
        project.speed = q(speed, 1);
        let opened = Project::from_text(&project.to_text());
        assert_eq!(opened.is_ok(), plays, "{speed} BPM");
    }
}
