use model::{Action, ClipId};
use project::{Does, Edit, Exact, History, Id, Mapping, Placement, Project, Reading, Trigger};
use serde_json::{Value, json};
use timing::Quarters as Q;

fn beat(n: u32) -> Q {
    Q::whole(n)
}

fn mapped() -> Project {
    Project::from_text(include_str!("songs/4-anchors.json")).expect("anchor fixture")
}

fn original() -> Project {
    let mut p = mapped();
    p.maps.pop();
    let file = p.sounds[0].id;
    p.clips[0].sounds.truncate(1);
    p.clips[0].sounds[0].reading = Reading::new(file, 0);
    p
}

fn first(p: &Project) -> [(usize, Placement); 1] {
    [(0, p.tracks[0].placements[0])]
}

fn slices(p: &mut Project) {
    let edit = p
        .slice(&first(p), &[beat(1), beat(2), beat(3)], 48_000)
        .expect("slice");
    p.apply(&edit);
}

#[test]
fn fixed_slices_stay_on_their_hit_at_a_new_tempo_and_rate() {
    for backwards in [false, true] {
        let mut p = original();
        p.clips[0].sounds[0].reading.backwards = backwards;
        slices(&mut p);
        p.speed = beat(60);
        let cut = &p.clips[2].sounds[0];
        assert_eq!(cut.offset, Q::ZERO);
        assert_eq!(cut.reading.advance, Exact::new(1, 2).unwrap());
        assert_eq!(cut.reading.limit, Some(Exact::whole(1)));
        for rate in [44_100, 48_000, 96_000] {
            let w = p.cut(cut, rate).unwrap().window().unwrap();
            let n = i64::from(rate / 2);
            let expected = if backwards {
                (3 * n, 4 * n)
            } else {
                (n, 2 * n)
            };
            assert_eq!((w.first, w.end), expected);
            assert_eq!(w.reverse, backwards);
        }
        let saved = p.to_text();
        let raw: Value = serde_json::from_str(&saved).unwrap();
        assert_eq!(raw["needs"], json!(["slice-pads"]));
        assert_eq!(p, Project::from_text(&saved).unwrap());
    }
}

#[test]
fn a_split_keeps_the_join_but_the_pad_has_its_own_attack_and_the_shared_clock() {
    let mut p = mapped();
    let before = p.song(48_000).unwrap();
    slices(&mut p);
    let after = p.song(48_000).unwrap();
    assert_eq!(after.track(0), before.track(0));
    assert_eq!(p.tracks[0].placements.len(), 4);
    assert!(p.clips[0].sounds[1].crossfade.is_some());
    for (index, (a, b, reverse)) in [(0, 1, false), (1, 2, false), (3, 4, true), (2, 3, true)]
        .into_iter()
        .enumerate()
    {
        let cut = &p.clips[index + 1].sounds[0];
        assert_eq!(cut.reading.from, Exact::whole(a));
        assert_eq!(cut.reading.to, Some(Exact::whole(b)));
        assert_eq!(cut.reading.backwards, reverse);
        assert_eq!(cut.reading.map, Some(p.maps[0].id));
        assert_eq!(cut.reading.fade_offset, Q::ZERO);
        assert_eq!(cut.reading.fade_in, Exact::ZERO);
        assert!(cut.crossfade.is_none());
        assert_eq!(cut.number, 1);
    }
    let raw: Value = serde_json::from_str(&p.to_text()).unwrap();
    assert_eq!(raw["needs"], json!(["beat-map", "slice-pads"]));
    assert_eq!(p, Project::from_text(&raw.to_string()).unwrap());
}

#[test]
fn a_slipped_turn_crosses_the_seam_only_once_and_one_undo_removes_the_bank() {
    let mut p = original();
    p.tracks[0].placements[0].offset = beat(3);
    let edit = p.slice(&first(&p), &[beat(2)], 48_000).unwrap();
    let mut h = History::new(p.clone());
    h.edit(edit.name(), |song| song.apply(&edit));
    let text = h.now().to_text();
    let pieces = &h.now().tracks[0].placements;
    assert_eq!(pieces[1].offset, beat(1));
    assert!(pieces[1].continues);
    let sounds = &h.now().clips[1].sounds;
    assert_eq!(sounds.len(), 2);
    assert_eq!(sounds[0].reading.advance, Exact::new(3, 2).unwrap());
    assert_eq!(sounds[1].at, beat(1));
    assert_eq!(sounds[1].reading.advance, Exact::ZERO);
    assert_eq!(
        h.now().clips[2].sounds[0].reading.advance,
        Exact::new(1, 2).unwrap()
    );
    assert!(h.undo());
    assert_eq!(h.now(), &p);
    assert!(h.redo());
    assert_eq!(h.now().to_text(), text);
}

#[test]
fn a_bank_stops_only_its_own_tracks_and_follows_them_by_identity() {
    let mut p = original();
    p.apply(&Edit::AddTrack);
    p.apply(&Edit::AddTrack);
    let a = first(&p)[0].1;
    let b = Placement {
        at: beat(2),
        length: beat(2),
        id: Id::new(),
        ..a
    };
    p.tracks[1].placements.push(b);
    let edit = p.slice(&[(0, a), (1, b)], &[beat(2)], 48_000).unwrap();
    p.apply(&edit);
    assert_eq!(p.banks.len(), 1);
    let bank = &p.banks[0];
    let (bank_id, one, two) = (bank.id, bank.pads[0].id, bank.pads[1].id);
    let pads = p.pads();
    let launch = |index| Action::Launch(ClipId::new(index));
    assert_eq!(
        pads.hit(one).unwrap().0.0,
        [launch(1), Action::Stop, Action::Leave]
    );
    assert_eq!(
        pads.hit(two).unwrap().0.0,
        [launch(2), launch(3), Action::Leave]
    );
    assert_eq!(p.clip_uses(), [3, 1, 1, 1]);
    p.mappings.push(Mapping {
        trigger: Trigger::Note {
            channel: 0,
            key: 36,
        },
        does: Does::Hit(two),
    });
    p.tracks[1].placements.clear();
    assert!(p.sounds_by_track()[1].contains(&p.sounds[0].id));
    p.apply(&Edit::RemoveTrack(0));
    let mut p = Project::from_text(&p.to_text()).unwrap();
    assert_eq!(p.mappings[0].does, Does::Hit(two));
    assert_eq!(p.pads().hit(two).unwrap().0.0, [launch(3), Action::Leave]);
    p.apply(&Edit::RemoveBank(bank_id));
    assert!(p.mappings.is_empty() && p.banks.is_empty());
}

#[test]
fn a_damaged_bank_and_its_mapping_stay_in_the_file_but_cannot_fire() {
    let mut p = original();
    slices(&mut p);
    let id = p.banks[0].pads[0].id;
    p.mappings.push(Mapping {
        trigger: Trigger::Note {
            channel: 0,
            key: 42,
        },
        does: Does::Hit(id),
    });
    for (path, bad) in [
        ("/banks/0/pads/2/sounds/0/track", json!("ab00000000000001")),
        ("/banks/0/pads/0/sounds/0/clip", json!("ac00000000000001")),
        ("/banks/0/pads/0/length", json!("1/65")),
        ("/banks/0/pads/0/length", Value::Null),
    ] {
        let mut raw: Value = serde_json::from_str(&p.to_text()).unwrap();
        *raw.pointer_mut(path).unwrap() = bad;
        let mut text = raw.to_string();
        for _ in 0..2 {
            let opened = Project::read(&text).unwrap();
            assert_eq!(opened.mended.len(), 2);
            assert!(opened.project.banks.is_empty());
            assert_eq!(opened.project.mappings, []);
            text = opened.project.to_text();
            let saved: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(saved["banks"], raw["banks"]);
            assert_eq!(saved["mappings"], raw["mappings"]);
        }
    }
}

#[test]
fn invalid_marks_excess_work_and_stale_plans_never_leave_half_an_edit() {
    let mut p = original();
    for marks in [
        vec![],
        vec![beat(0)],
        vec![beat(4)],
        vec![beat(2), beat(1)],
        vec![beat(1); 128],
        vec![Q::new(1, 65).unwrap()],
    ] {
        p.slice(&first(&p), &marks, 48_000).unwrap_err();
    }
    let edit = p.slice(&first(&p), &[beat(2)], 48_000).unwrap();
    p.speed = beat(174);
    let before = p.clone();
    p.apply(&edit);
    assert_eq!(p, before);
    p.tracks[0].placements[0].length = beat(4_000_000);
    p.slice(&first(&p), &[beat(2)], 48_000).unwrap_err();
}

#[test]
fn saving_never_activates_a_single_object_in_place_of_a_list() {
    let original = include_str!("songs/4-slices.json");
    let clean = Project::from_text(original).unwrap();
    for key in ["banks", "maps"] {
        for add in [false, true] {
            let mut raw: Value = serde_json::from_str(original).unwrap();
            let broken = raw[key][0].take();
            raw[key] = broken.clone();
            let mut text = raw.to_string();
            for pass in 0..4 {
                let opened = Project::read(&text).unwrap();
                let mut song = opened.project;
                let name = if key == "maps" {
                    "beat map"
                } else {
                    "slice bank"
                };
                assert!(
                    opened.mended.iter().any(|part| part.contains(name)),
                    "{:?}",
                    opened.mended
                );
                let count = usize::from(add && pass > 0);
                if key == "maps" {
                    assert_eq!(song.maps.len(), count);
                    assert_eq!(song.clips[0].sounds, []);
                } else {
                    assert_eq!(song.banks.len(), count);
                    assert_eq!(song.mappings, []);
                }
                if add && pass == 0 {
                    if key == "maps" {
                        let mut new = clean.maps[0].clone();
                        new.id = Id::new();
                        song.maps.push(new);
                    } else {
                        let mut new = clean.banks[0].clone();
                        new.id = Id::new();
                        for pad in &mut new.pads {
                            pad.id = Id::new();
                        }
                        song.banks.push(new);
                    }
                }
                text = song.to_text();
                let saved: Value = serde_json::from_str(&text).unwrap();
                if add {
                    assert_eq!(saved[key][0]["unreadable"], broken);
                } else {
                    assert_eq!(saved[key], broken);
                }
            }
        }
    }
}

#[test]
fn slicing_across_a_wrap_keeps_the_second_turn_after_removing_the_first() {
    for explicit in [false, true] {
        let mut p = original();
        let first_piece = &mut p.tracks[0].placements[0];
        first_piece.offset = beat(3);
        first_piece.id = Id::numbered(42);
        first_piece.rolls = explicit.then_some(project::Rolls {
            seed: first_piece.id,
            turn: 0,
        });
        p.clips[0].notes = vec![project::Note {
            number: 17,
            key: 60,
            at: beat(2),
            length: beat(1),
            chance: 400,
            ..project::Note::default()
        }];
        p.clips[0] = p.clips[0].clone().numbered();
        let before = p.song(48_000).unwrap();
        let edit = p.slice(&first(&p), &[beat(2)], 48_000).unwrap();
        p.try_apply(&edit).unwrap();
        assert_eq!(p.song(48_000).unwrap().track(0), before.track(0));
        p.tracks[0].placements.remove(0);
        assert_eq!(
            p.tracks[0].placements[0].draws(),
            project::Rolls {
                seed: Id::numbered(42),
                turn: 1
            }
        );
        let song = p.song(48_000).unwrap();
        let keys = model::Performance::new(&song)
            .play(&song, 0, timing::Occurrence::new(96_000))
            .unwrap()
            .notes;
        assert_eq!(keys, []);
    }
}
