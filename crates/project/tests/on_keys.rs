//! Hand-counted source edges. A sample takes the part played by
//! this placement, even when another one plays the rest of the file.

use std::path::Path;

use model::{ClipGain, Speed};
use project::{
    Anchor, BeatMap, Clip, Cut, Device, Edit, Exact, Id, Layer, Placement, Project, Reading,
    Sample, Settings, Sound, TempoPoint, Track, racks::INSTRUMENT,
};
use timing::Quarters as Q;

const RATE: u32 = 48_000;
fn q(n: u32) -> Q {
    Q::whole(n)
}

fn half() -> Q {
    Q::new(1, 2).expect("half")
}

fn file() -> Sound {
    Sound::new(Path::new("Hammer.wav"), "31".repeat(32), (RATE, 100_000, 2))
}

fn song() -> Project {
    let file = file();
    let mut p = Project {
        speed: q(120),
        ..Project::default()
    };
    p.clips.push(Clip {
        length: q(4),
        sounds: vec![Cut {
            reading: Reading::new(file.id, 0),
            ..Cut::default()
        }],
        ..Clip::default()
    });
    p.sounds.push(file);
    p.tracks.push(Track {
        placements: vec![Placement {
            at: q(1),
            offset: q(1),
            length: half(),
            ..Placement::default()
        }],
        ..Track::default()
    });
    p
}

fn from(p: &Project, rate: u32, index: usize) -> Result<Sample, &'static str> {
    let selected: Vec<_> = p.tracks[0]
        .placements
        .iter()
        .map(|&here| (0, here))
        .collect();
    p.selected_sounds(&selected, rate)?.on_keys(p, index)
}

fn edges(s: Sample) -> (u64, u64) {
    (s.from, s.end)
}

#[test]
fn one_musical_gate_at_three_halves_speed_in_both_directions() {
    for (backwards, range) in [(false, (36_000, 54_000)), (true, (46_000, 64_000))] {
        let mut p = song();
        let gain = ClipGain::from_tenths(-75).unwrap();
        let speed = Speed::new(3, 2).unwrap();
        let r = &mut p.clips[0].sounds[0].reading;
        r.to = Some(Exact::whole(100_000));
        r.backwards = backwards;
        r.gain = gain;
        r.speed = speed;
        r.fade_in = Exact::new(1, 100).unwrap();
        r.fade_out = Exact::new(1, 20).unwrap();
        let before = p.clone();
        for rate in [44_100, 48_000, 96_000] {
            let draft = from(&p, rate, 0).unwrap();
            assert_eq!(edges(draft), range);
            assert_eq!(
                (draft.backwards, draft.gain, draft.speed),
                (backwards, gain, speed)
            );
            let read = draft.reading(&p.sounds[0]).unwrap();
            assert_eq!(read.from, Exact::whole(range.0));
            assert_eq!(read.to, Some(Exact::whole(range.1)));
            assert_eq!(read.fade_in, Exact::ZERO);
            assert_eq!(read.fade_out, Exact::ZERO);
            assert_eq!(read.advance, Exact::ZERO);
            assert_eq!(read.limit, None);
        }
        assert_eq!(p, before);
    }
}

#[test]
fn a_shared_half_frame_boundary_is_rounded_once_in_file_order() {
    let mut p = song();
    let map = BeatMap {
        rate: RATE,
        points: vec![
            Anchor::new(q(0), 0),
            Anchor::new(q(2), 40_001),
            Anchor::new(q(4), 100_000),
        ],
        ..BeatMap::default()
    };
    let r = &mut p.clips[0].sounds[0].reading;
    r.map = Some(map.id);
    r.to = Some(Exact::whole(4));
    p.maps.push(map);
    for (backwards, offset, range) in [
        (false, 0, (0, 20_001)),
        (false, 1, (20_001, 40_001)),
        (true, 0, (70_001, 100_000)),
        (true, 2, (20_001, 40_001)),
        (true, 3, (0, 20_001)),
    ] {
        p.clips[0].sounds[0].reading.backwards = backwards;
        let place = &mut p.tracks[0].placements[0];
        place.at = q(offset);
        place.offset = q(offset);
        place.length = q(1);
        for rate in [44_100, 48_000, 96_000] {
            let selection = from(&p, rate, 0).unwrap();
            assert_eq!(edges(selection), range);
            assert_eq!(selection.backwards, backwards);
            assert_eq!(selection.speed, Speed::NORMAL);
            assert_eq!(selection.reading(&p.sounds[0]).unwrap().map, None);
        }
    }
}

#[test]
fn a_late_turn_stops_at_the_cut_or_at_the_next_attack() {
    let mut p = song();
    let id = p.sounds[0].id;
    p.clips[0].sounds.push(Cut {
        at: q(2),
        reading: Reading::new(id, 7_000),
        ..Cut::default()
    });
    p.tracks[0].placements[0] = Placement {
        at: q(6),
        offset: q(3),
        length: q(4),
        ..Placement::default()
    };
    // Second attack for a quarter, first attack after wrapping.
    assert_eq!(edges(from(&p, RATE, 1).unwrap()), (31_000, 55_000));
    assert_eq!(edges(from(&p, RATE, 0).unwrap()), (0, 48_000));
    p.tracks[0].placements[0].length = q(1);
    from(&p, RATE, 0).unwrap_err();
    p.tracks[0].placements.push(Placement {
        at: q(10),
        length: q(1),
        offset: half(),
        ..Placement::default()
    });
    assert_eq!(edges(from(&p, RATE, 0).unwrap()), (12_000, 36_000));
    p.tracks[0].placements.reverse();
    assert_eq!(edges(from(&p, RATE, 0).unwrap()), (12_000, 36_000));
}

#[test]
fn a_change_of_tempo_counts_the_time_skipped_before_and_inside_the_cut() {
    let mut p = song();
    p.tempos.push(TempoPoint {
        at: q(1),
        speed: q(60),
        ramp: false,
    });
    let cut = &mut p.clips[0].sounds[0];
    cut.at = half();
    cut.offset = half();
    cut.reading.advance = Exact::new(1, 4).unwrap();
    cut.reading.limit = Some(Exact::new(1, 1).unwrap());
    // A quarter at 120, a half at 60, and 12,000 frames already skipped.
    // The earlier limit of one second clips the last 12,000.
    assert_eq!(edges(from(&p, RATE, 0).unwrap()), (36_000, 48_000));
    let s = p.clip_sounds(0, RATE).unwrap();
    assert_eq!(edges(s.on_keys(&p, 0).unwrap()), (24_000, 48_000));
    p.tempos.clear();
    s.on_keys(&p, 0).unwrap_err();
}

#[test]
fn arrangement_slices_and_pads_give_the_same_keyed_attacks() {
    for backwards in [false, true] {
        let mut p = song();
        p.clips[0].sounds[0].reading.backwards = backwards;
        let whole = Placement {
            length: q(4),
            ..Placement::default()
        };
        p.tracks[0].placements = vec![whole];
        let slice = p.slice(&[(0, whole)], &[q(1), q(2), q(3)], RATE).unwrap();
        p.try_apply(&slice).unwrap();
        for (i, origin) in [0, 24_000, 48_000, 72_000].into_iter().enumerate() {
            let attack = if backwards { 76_000 - origin } else { origin };
            let expected = (attack, attack + 24_000);
            for rate in [44_100, 48_000, 96_000] {
                let turn = p.tracks[0].placements[i];
                let arr = p.selected_sounds(&[(0, turn)], rate).unwrap();
                let pad = p.clip_sounds(i + 1, rate).unwrap();
                assert_eq!(edges(arr.on_keys(&p, 0).unwrap()), expected);
                assert_eq!(edges(pad.on_keys(&p, 0).unwrap()), expected);
            }
        }
    }
}

#[test]
fn a_new_sampler_and_its_file_are_a_single_edit_without_a_clip() {
    let file = file();
    let mut selection = Sample::whole(&file);
    selection.from = 231;
    selection.end = 1_645;
    selection.backwards = true;
    let edit = Edit::Sample {
        on: None,
        selection,
        import: Some(Box::new(file.clone())),
    };
    let mut history = project::History::new(Project::default());
    let before = history.now().clone();
    let name = history.now().called(&edit);
    history.edit(name, |p| p.apply(&edit));
    let p = history.now().clone();
    assert_eq!(history.undo_name(), Some("New sampler"));
    assert_eq!(p.tracks.len(), 1);
    assert_eq!(p.tracks[0].name, "Hammer");
    assert_eq!(p.tracks[0].placements, [] as [Placement; 0]);
    assert!(p.clips.is_empty());
    let keys = &p.tracks[0].devices[0];
    assert!(keys.accepts_sample());
    assert_eq!(keys.settings, Settings::new());
    let reading = keys.reading.as_ref().unwrap();
    assert_eq!(
        (reading.from, reading.to),
        (Exact::whole(231), Some(Exact::whole(1_645)))
    );
    assert!(reading.backwards);
    assert_eq!(p.sounds.len(), 1);
    assert_eq!(p.sounds[0], file);
    assert_eq!(Project::from_text(&p.to_text()).unwrap(), p);
    assert!(history.undo());
    assert_eq!(history.now(), &before);
    assert!(history.redo());
    assert_eq!(history.now(), &p);
}

#[test]
fn a_replacement_preserves_the_layer_knobs_lanes_and_extra_fields() {
    let mut p = song();
    let layer = Layer::new("Hammer");
    let mut reading = Reading::new(p.sounds[0].id, 19);
    reading.unknown.insert("future".into(), 99.into());
    let voice = Device::sampler(reading).inside(&layer);
    let id = voice.id;
    p.tracks[0].devices = vec![Device::rack(INSTRUMENT, vec![layer]), voice];
    p.try_apply(&Edit::set(id, "root", 48)).unwrap();
    p.try_apply(&Edit::Automate {
        at: project::Address::new(id, "tune"),
        name: "Tune".into(),
        value: 31.,
        line: true,
    })
    .unwrap();
    let before = p.clone();
    let mut file = file();
    file.hash = "83".repeat(32);
    let mut selection = Sample::whole(&file);
    selection.end = 11;
    let change = Edit::Sample {
        on: Some(id),
        selection,
        import: Some(Box::new(file.clone())),
    };
    p.try_apply(&change).unwrap();
    assert_eq!(p.called(&change), "Set sample");
    assert_eq!(p.sounds.len(), 2);
    assert_eq!(p.sounds[1], file);
    let d = &p.tracks[0].devices[1];
    let r = d.reading.as_ref().unwrap();
    assert_eq!(
        (r.sound, r.from, r.to),
        (file.id, Exact::ZERO, Some(Exact::whole(11)))
    );
    assert_eq!(r.unknown["future"], 99);
    let mut restored = d.clone();
    restored
        .reading
        .clone_from(&before.tracks[0].devices[1].reading);
    assert_eq!(restored, before.tracks[0].devices[1]);
    assert_eq!(p.controls, before.controls);
    assert_eq!(p.clips, before.clips);
    let after = p.clone();
    p.try_apply(&change).unwrap();
    assert_eq!(p, after);
    assert_eq!(Project::from_text(&p.to_text()).unwrap(), p);
}

#[test]
fn no_import_or_track_after_a_refusal() {
    let mut p = song();
    let other = Device::new("bass", Settings::new());
    let id = other.id;
    p.tracks[0].devices.push(other);
    let mut big = file();
    big.frames = 1_048_577;
    let mut s = Sample::whole(&big);
    assert_eq!(s.end, 1_048_577);
    let before = p.clone();
    let try_it = |p: &mut Project, on, selection, import| {
        let why = p
            .try_apply(&Edit::Sample {
                on,
                selection,
                import,
            })
            .expect_err("refusal");
        assert_eq!(p, &before);
        why
    };
    try_it(&mut p, None, s, Some(Box::new(big.clone())));
    s.end -= 1;
    assert_eq!(
        try_it(&mut p, Some(id), s, Some(Box::new(big.clone()))),
        "Choose the sampler again"
    );
    try_it(&mut p, Some(Id::new()), s, Some(Box::new(big.clone())));
    try_it(&mut p, None, s, None);
    try_it(&mut p, None, s, Some(Box::new(file())));
    let collision = Sound {
        id: p.sounds[0].id,
        ..big.clone()
    };
    try_it(
        &mut p,
        None,
        Sample {
            sound: collision.id,
            ..s
        },
        Some(Box::new(collision)),
    );
    p.try_apply(&Edit::Sample {
        on: None,
        selection: s,
        import: Some(Box::new(big)),
    })
    .unwrap();
    assert_eq!(p.tracks.len(), 2);
    assert_eq!(p.sounds.len(), 2);
}
