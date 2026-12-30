//! The musical draw belongs to a placement, across edits and saves.

#[path = "chance/crop.rs"]
mod crop;
#[path = "chance/identity.rs"]
mod identity;

use model::{NoteEvent, Performance};
use project::{Chord, Clip, Edit, Hit, Id, Note, Phrase, Placement, Project, Rolls, Track};
use serde_json::{Value, json};
use timing::{Occurrence, Quarters};

const fn q(n: u32) -> Quarters {
    Quarters::whole(n)
}
const fn seed() -> Id {
    Id::numbered(42)
}

fn song() -> Project {
    let note = Note {
        number: 17,
        at: q(1),
        length: q(2),
        key: 60,
        chance: 500,
        ..Note::default()
    };
    let p = Placement {
        id: seed(),
        length: q(24),
        ..Placement::default()
    };
    Project {
        clips: vec![
            Clip {
                length: q(4),
                notes: vec![note],
                ..Clip::default()
            }
            .numbered(),
        ]
        .into(),
        tracks: vec![Track {
            placements: vec![p],
            ..Track::default()
        }]
        .into(),
        ..Project::default()
    }
}

fn placed(s: &Project) -> Vec<(usize, Placement)> {
    s.tracks[0].placements.iter().map(|&p| (0, p)).collect()
}

fn phrase(s: &mut Project, edit: Phrase) {
    let plan = s.phrase(&placed(s), edit).expect("available");
    s.apply(&plan);
}

fn notes(s: &Project) -> Vec<(Occurrence, NoteEvent)> {
    let song = s.song(48_000).expect("valid placements");
    Performance::new(&song)
        .play(&song, 0, Occurrence::new(2_000_000))
        .expect("fits")
        .notes
}

fn beat(b: i64, down: bool) -> (Occurrence, NoteEvent) {
    let event = if down {
        NoteEvent::on(60)
    } else {
        NoteEvent::off(60)
    };
    (Occurrence::new(b * 24_000), event)
}

fn heard() -> Vec<(Occurrence, NoteEvent)> {
    // Note 17, seed 42 draws 368,455,14,331,773,493 on its first visit.
    [1, 5, 9, 13, 21]
        .into_iter()
        .flat_map(|b| [beat(b, true), beat(b + 2, false)])
        .collect()
}

fn text(s: &Project) -> Value {
    serde_json::from_str(&s.to_text()).expect("song")
}
fn again(s: &Project) -> Project {
    Project::from_text(&s.to_text()).expect("reopen")
}

#[test]
fn the_file_names_chance_only_when_it_needs_it() {
    let mut s = song();
    let v = text(&s);
    assert_eq!(v["needs"], json!(["note-chance"]));
    let n = &v["clips"][0]["notes"][0];
    assert_eq!(
        (n["number"].as_u64(), n["chance"].as_u64()),
        (Some(17), Some(500))
    );
    assert!(n.get("rolls_as").is_none());
    assert!(v["tracks"][0]["placements"][0].get("rolls").is_none());
    assert_eq!(notes(&again(&s)), heard());
    s.clips[0].notes[0].chance = 1000;
    let usual = text(&s);
    assert!(usual.get("needs").is_none());
    assert!(usual["clips"][0]["notes"][0].get("chance").is_none());
}

#[test]
fn a_split_carries_its_seed_and_completed_turns_through_a_save() {
    let mut s = song();
    phrase(&mut s, Phrase::Split { at: q(10) });
    let p = &s.tracks[0].placements;
    assert_eq!(p.len(), 2);
    assert_ne!(p[1].id, seed());
    assert_eq!(
        p[1].rolls,
        Some(Rolls {
            seed: seed(),
            turn: 2
        })
    );
    assert_eq!(p[1].offset, q(2));
    let mut v = text(&s);
    let draw = &mut v["tracks"][0]["placements"][1]["rolls"];
    assert_eq!(*draw, json!({"seed":"000000000000002a","turn":2}));
    draw["later"] = json!("retain");
    let reopened = Project::from_text(&v.to_string()).unwrap();
    assert_eq!(notes(&reopened), heard());
    assert_eq!(
        text(&reopened)["tracks"][0]["placements"][1]["rolls"]["later"],
        "retain"
    );
}

#[test]
fn trimming_a_hole_and_slipping_left_count_whole_turns() {
    let mut trimmed = song();
    phrase(&mut trimmed, Phrase::TrimTo { at: q(12) });
    assert_eq!(
        trimmed.tracks[0].placements[0].draws(),
        Rolls {
            seed: seed(),
            turn: 3
        }
    );
    assert_eq!(notes(&again(&trimmed)), &heard()[6..]);

    let mut cut = song();
    cut.clips.push(Clip {
        length: q(4),
        ..Clip::default()
    });
    cut.apply(&Edit::Place {
        remove: vec![],
        add: vec![(
            0,
            Placement {
                at: q(4),
                length: q(8),
                clip: 1,
                ..Placement::default()
            },
        )],
    });
    assert_eq!(
        cut.tracks[0].placements[2].draws(),
        Rolls {
            seed: seed(),
            turn: 3
        }
    );
    assert_eq!(notes(&again(&cut)), [&heard()[..2], &heard()[6..]].concat());

    let mut slipped = song();
    phrase(
        &mut slipped,
        Phrase::Slip {
            by: Quarters::new(-3, 1).unwrap(),
        },
    );
    let p = again(&slipped).tracks[0].placements[0];
    assert_eq!(
        (p.draws(), p.offset),
        (
            Rolls {
                seed: seed(),
                turn: -1
            },
            q(1)
        )
    );
    let expected: Vec<_> = [0, 4, 8, 12, 16]
        .into_iter()
        .flat_map(|b| [beat(b, true), beat(b + 2, false)])
        .collect();
    assert_eq!(notes(&slipped), expected);
}

#[test]
fn a_bad_draw_cannot_play_as_a_certainty() {
    for (key, value) in [
        ("chance", json!(-1)),
        ("chance", json!(1001)),
        ("chance", json!(0.5)),
        ("chance", Value::Null),
        ("rolls_as", json!(0)),
        ("rolls_as", Value::Null),
        ("from_roll", Value::Null),
        ("from_roll", json!({"number": 4})),
        ("from_roll", json!({"number": 0, "turn": 1})),
        ("from_roll", json!({"number": 3, "turn": 4_294_967_296_u64})),
    ] {
        let mut v = text(&song());
        v["clips"][0]["notes"][0][key] = value;
        let opened = Project::read(&v.to_string()).unwrap();
        assert_eq!(opened.mended.len(), 1, "{:?}", opened.mended);
        assert_eq!(opened.project.clips[0].notes, []);
        assert_eq!(notes(&opened.project), []);
    }
    for bad in [
        json!({}),
        json!({"seed":"0000000000000000"}),
        Value::Null,
        json!({"seed":"000000000000002a","turn":"3"}),
    ] {
        let mut v = text(&song());
        v["tracks"][0]["placements"][0]["rolls"] = bad;
        let opened = Project::read(&v.to_string()).unwrap();
        assert_eq!(opened.mended.len(), 1, "{:?}", opened.mended);
        assert_eq!(notes(&opened.project), []);
    }
}

#[test]
fn the_last_signed_turn_fits_exactly_once() {
    let mut s = song();
    let p = &mut s.tracks[0].placements[0];
    p.rolls = Some(Rolls {
        seed: seed(),
        turn: i64::MAX,
    });
    p.length = q(4);
    assert_eq!(again(&s).tracks[0].placements, s.tracks[0].placements);
    s.tracks[0].placements[0].length = Quarters::new(9, 2).unwrap();
    let opened = Project::read(&s.to_text()).unwrap();
    assert_eq!(opened.mended.len(), 1, "{:?}", opened.mended);
    assert_eq!(opened.project.tracks[0].placements, []);
}

fn split() -> Project {
    let mut s = song();
    phrase(&mut s, Phrase::Split { at: q(10) });
    s
}

fn together(p: &[Placement]) -> Id {
    assert_eq!(p.len(), 2);
    let family = p[0].draws().seed;
    assert_eq!(p[0].draws().turn, 0);
    assert_eq!(
        p[1].draws(),
        Rolls {
            seed: family,
            turn: 2
        }
    );
    assert!(p[1].continues);
    family
}

#[test]
fn one_reroll_changes_one_connected_phrase_and_undo_replays_the_same_keys() {
    let mut history = project::History::new(split());
    let right = placed(history.now())[1];
    let edit = history.now().phrase(&[right], Phrase::RollAgain).unwrap();
    history.edit(edit.name(), |s| s.apply(&edit));
    assert_eq!(history.undo_name(), Some("Roll again"));
    let rolled = history.now().to_text();
    assert_ne!(together(&again(history.now()).tracks[0].placements), seed());
    let score = history.now().song(48_000).unwrap();
    assert_eq!(score.track(0).len(), 1);
    assert!(history.undo());
    assert_eq!(together(&history.now().tracks[0].placements), seed());
    assert_eq!(notes(history.now()), heard());
    assert!(history.redo());
    assert_eq!(history.now().to_text(), rolled);
}

#[test]
fn duplicate_and_make_independent_preserve_both_halves_of_the_draw() {
    let mut s = split();
    let group = placed(&s);
    let duplicate = s.duplicate(&group).unwrap();
    s.apply(&duplicate);
    let p = &s.tracks[0].placements;
    assert_eq!(together(&p[..2]), seed());
    let copy = together(&p[2..]);
    assert_ne!(copy, seed());
    assert_eq!(copy, p[2].id);
    let before = notes(&s);
    let separate = s.make_independent(&group).unwrap();
    s.apply(&separate);
    let p = &s.tracks[0].placements;
    assert_ne!(p[0].clip, p[2].clip);
    assert_eq!(together(&p[..2]), seed());
    assert_eq!(together(&p[2..]), copy);
    assert_eq!(notes(&again(&s)), before);
}

#[test]
fn the_first_cut_paste_carries_the_draw_and_lanes_and_a_copy_changes_only_the_draw() {
    use project::{Address, Control, Step};
    let mut s = split();
    s.controls.push(Control {
        turns: Address::new(s.tracks[0].id, "volume"),
        steps: vec![Step::new(q(1), 0.75), Step::new(q(3), 0.25)],
        ..Control::default()
    });
    let old = placed(&s);
    let lanes = s.copy_lanes(&old).unwrap();
    let cut = s
        .follow(Edit::Place {
            remove: old.clone(),
            add: vec![],
        })
        .unwrap();
    s.apply(&cut);
    assert_eq!(placed(&s), []);
    let shifted = |by| {
        old.iter()
            .map(|&(track, mut p)| {
                p.at = p.at.plus(q(by)).unwrap();
                (track, p)
            })
            .collect()
    };
    let restore = s.paste_cut(shifted(4), Some(&lanes)).unwrap();
    s.apply(&restore);
    assert_eq!(together(&s.tracks[0].placements), seed());
    let copy = s.paste_lanes(shifted(28), &lanes).unwrap();
    s.apply(&copy);
    assert_ne!(together(&s.tracks[0].placements[2..]), seed());
    let lane = &s.controls[0].steps;
    for b in [5, 29] {
        assert!(lane.contains(&Step::new(q(b), 0.75)));
    }
    // A Cut that has been undone leaves a live original. Pasting
    // from the same clipboard must not give the copy that identity.
    let copy = s.paste_cut(shifted(52), Some(&lanes)).unwrap();
    s.apply(&copy);
    assert_ne!(together(&s.tracks[0].placements[4..]), seed());
}

fn triad() -> Project {
    let mut s = song();
    let note = s.clips[0].notes[0].clone();
    for key in [64, 67] {
        s.clips[0].notes.push(Note {
            key,
            number: 0,
            ..note.clone()
        });
    }
    s.clips[0] = s.clips[0].clone().numbered();
    s
}

fn select(s: &Project, indices: &[usize]) -> Vec<Hit> {
    let clip = &s.clips[0];
    indices
        .iter()
        .map(|&i| Hit {
            clip: clip.id,
            note: clip.notes[i].clone(),
        })
        .collect()
}

fn chord(s: &mut Project, hits: &[usize], change: Chord) -> Vec<Hit> {
    let before = select(s, hits);
    let preview = s.preview_chord(&before, change).expect("preview");
    let edit = s.chord(&before, change).expect("change");
    assert!(matches!(&edit, Edit::Chord(group) if group.after() == preview));
    s.apply(&edit);
    preview
}

fn numbers(s: &Project) -> Vec<u32> {
    s.clips[0]
        .notes
        .iter()
        .map(|n| n.draw_number().expect("numbered").get())
        .collect()
}

#[test]
fn roll_together_in_either_order_and_separate_the_first_note() {
    for order in [[0, 1, 2], [2, 1, 0]] {
        let mut s = triad();
        chord(&mut s, &order, Chord::RollTogether);
        assert_eq!(numbers(&again(&s)), [17, 17, 17]);
        let mut attacks = notes(&s);
        let mut expected = Vec::new();
        for at in [1, 5, 9, 13, 21] {
            for delay in [0, 2] {
                for key in [60, 64, 67] {
                    let e = if delay == 0 {
                        NoteEvent::on(key)
                    } else {
                        NoteEvent::off(key)
                    };
                    expected.push((Occurrence::new((at + delay) * 24_000), e));
                }
            }
        }
        attacks.sort_by_key(|a| a.0);
        assert_eq!(attacks, expected);
        chord(&mut s, &[0], Chord::RollSeparately);
        assert_eq!(numbers(&s), [17, 18, 18]);
        chord(&mut s, &[2, 0], Chord::RollTogether);
        assert_eq!(numbers(&s), [17, 18, 17]);
        chord(&mut s, &[2, 0, 1], Chord::RollSeparately);
        assert_eq!(numbers(&s), [17, 18, 19]);
    }
}

#[test]
fn a_common_chance_delta_stops_together_at_both_limits() {
    let mut s = triad();
    chord(&mut s, &[1], Chord::Chance(375));
    let chances = |s: &Project| {
        s.clips[0]
            .notes
            .iter()
            .map(|n| n.chance)
            .collect::<Vec<_>>()
    };
    chord(&mut s, &[0, 1, 2], Chord::ChanceBy(i32::MIN));
    assert_eq!(chances(&s), [125, 0, 125]);
    chord(&mut s, &[0, 1, 2], Chord::ChanceBy(i32::MAX));
    assert_eq!(chances(&again(&s)), [1000, 875, 1000]);
    let bad = select(&s, &[0]);
    assert!(matches!(
        s.chord(&bad, Chord::Chance(1001)),
        Err("Try a smaller change")
    ));
    let stale = select(&s, &[1]);
    chord(&mut s, &[1], Chord::Chance(1000));
    assert!(matches!(
        s.chord(&stale, Chord::Chance(400)),
        Err("Select the notes again")
    ));
}

#[test]
fn paste_and_duplicate_part_of_a_shared_draw_without_the_original_leader() {
    let mut s = triad();
    chord(&mut s, &[0, 1, 2], Chord::RollTogether);
    let copied = s.copy_notes(&select(&s, &[2, 1])).unwrap();
    let edit = s.paste_notes(&copied, s.clips[0].id, q(8)).unwrap();
    s.apply(&edit);
    assert_eq!(numbers(&s), [17, 17, 17, 20, 20]);
    chord(&mut s, &[1, 2], Chord::Duplicate { step: q(1) });
    assert_eq!(numbers(&again(&s)), [17, 17, 17, 20, 20, 22, 22]);
}

#[test]
fn a_phrase_split_before_it_had_chance_keeps_the_draw_after_the_left_is_gone() {
    let mut s = song();
    s.clips[0].notes[0].chance = 1000;
    phrase(&mut s, Phrase::Split { at: q(10) });
    assert_eq!(s.tracks[0].placements[1].rolls, None);
    chord(&mut s, &[0], Chord::Chance(500));
    assert_eq!(together(&s.tracks[0].placements), seed());
    assert_eq!(notes(&s), heard());
    s.tracks[0].placements.remove(0);
    let mut expected = vec![beat(10, true), beat(11, false)];
    for at in [13, 21] {
        expected.extend([beat(at, true), beat(at + 2, false)]);
    }
    assert_eq!(notes(&again(&s)), expected);
}

#[test]
fn a_file_can_name_the_leader_just_on_the_other_notes() {
    let mut v = text(&triad());
    v["clips"][0]["notes"][1]["rolls_as"] = json!(17);
    let mut s = Project::from_text(&v.to_string()).unwrap();
    let notes = &s.clips[0].notes;
    assert_eq!(notes[0].rolls_as.unwrap().get(), 17);
    let edit = s.again(0, &notes[..2], q(1)).unwrap();
    s.apply(&edit);
    assert_eq!(numbers(&again(&s)), [17, 17, 19, 20, 20]);
    chord(&mut s, &[0], Chord::RollSeparately);
    assert_eq!(numbers(&s), [17, 18, 19, 20, 20]);
}

#[test]
fn a_shared_chance_clip_charges_the_fields_of_each_captured_turn_once() {
    let notes = (0..16)
        .map(|step| {
            let mut note = Note {
                at: Quarters::new(i64::from(step), 4).unwrap(),
                length: Quarters::new(1, 4).unwrap(),
                key: 60,
                chance: if step == 0 { 500 } else { 1000 },
                number: 17 + step,
                ..Note::default()
            };
            if step != 0 {
                note.extra
                    .get_or_insert_with(Default::default)
                    .unknown
                    .insert("x".into(), json!(true));
            }
            note
        })
        .collect();
    let p = Project {
        speed: q(174),
        clips: vec![
            Clip {
                length: q(4),
                notes,
                ..Clip::default()
            }
            .numbered(),
        ]
        .into(),
        tracks: (0..64).map(|_| Track::default()).collect(),
        ..Project::default()
    };
    let p = Project::from_text(&p.to_text()).unwrap();
    let song = p.song(48_000).unwrap();
    let scene = model::Scene(vec![model::Action::Launch(model::ClipId::new(0)); 64]);
    let mut live = Performance::new(&song);
    live.commit(&song, &scene, Quarters::ZERO).unwrap();

    // Each of 15 certain notes costs 3. 64 tracks spend 2,880 per bar.
    // Cross 196,608 between 68 and 69, then 262,144 between 91 and 92.
    for (bars, warning) in [(68, false), (69, true), (91, true)] {
        let take = live.take(&song, q(4 * bars)).unwrap();
        assert!(!take.near_take_limit());
        let record = p
            .take_checkpoint(&take, &std::collections::HashMap::new())
            .unwrap();
        assert_eq!(record.near_limit, warning, "bar {bars}");
        for track in &record.project.tracks {
            assert_eq!(track.placements.len(), bars as usize);
            let last = &record.project.clips[track.placements[bars as usize - 1].clip as usize];
            assert_eq!(
                last.notes
                    .iter()
                    .filter(|n| n
                        .extra
                        .as_ref()
                        .is_some_and(|e| e.unknown.get("x") == Some(&Value::Bool(true))))
                    .count(),
                15
            );
        }
    }
    let take = live.take(&song, q(4 * 92)).unwrap();
    assert!(!take.near_take_limit());
    let error = p
        .take_checkpoint(&take, &std::collections::HashMap::new())
        .unwrap_err();
    assert_eq!(
        error,
        "Capture would repeat too many extra fields on notes or sounds."
    );
}
