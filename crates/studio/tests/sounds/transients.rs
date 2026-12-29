//! Attacks are read from the part of each file that actually plays.

use super::{Folder, RATE, START, add, empty, fs, q, studio};
use project::{Edit, Onto, Phrase, Placement, SoundChange, SoundSettings, TempoPoint};
use studio::{Command, Studio};

fn hits(s: &mut Studio, folder: &Folder, name: &str, frames: usize, edges: &[usize], onto: Onto) {
    let file = folder.0.join(name);
    let mut sound = vec![[0.0; 2]; frames];
    for &frame in edges {
        sound[frame] = [0.8, -0.8];
    }
    fs::write(&file, sound::write(RATE, &sound)).expect("a temporary sound");
    add(s, &file, onto);
}

fn all(s: &Studio) -> Vec<(usize, Placement)> {
    let tracks = s.project().tracks.iter();
    tracks
        .enumerate()
        .flat_map(|(i, t)| t.placements.iter().map(move |&p| (i, p)))
        .collect()
}

fn frames(s: &Studio) -> Vec<i64> {
    let marks = s.transients(&all(s)).expect("a selection");
    (0..marks.len())
        .map(|i| marks.get(i, 0).expect("a detected attack").frame)
        .collect()
}

#[test]
fn simultaneous_transients_across_tracks_make_one_point_each() {
    let folder = Folder::new("points");
    let (mut s, _) = studio(empty());
    hits(
        &mut s,
        &folder,
        "Drum.wav",
        48_000,
        &[2_117, 24_001, 35_000],
        START,
    );
    let second = Onto::At {
        track: 1,
        at: q(1, 1),
    };
    hits(
        &mut s,
        &folder,
        "Hat.wav",
        48_000,
        &[11_000, 24_000],
        second,
    );
    let mut selected = all(&s);
    selected.reverse();
    let found = s.transients(&selected).unwrap();
    assert_eq!(found.len(), 4);
    assert_eq!(found.index_at(q(1, 1)), 1);
    assert_eq!(found.index_at(q(35_000, 24_000)), 2);
    assert_eq!(found.index_at(q(4, 1)), 3);
    for (i, (track, frame, age)) in [
        (0, 2_117, 2_117),
        (0, 24_001, 24_001),
        (0, 35_000, 35_000),
        (1, 48_000, 24_000),
    ]
    .into_iter()
    .enumerate()
    {
        let mark = found.get(i, 0).unwrap();
        assert_eq!((mark.track, mark.frame, mark.age), (track, frame, age));
        assert_eq!(mark.at, q(frame, 24_000));
    }
    assert!(found.get(4, 0).is_none());
    assert_eq!(found.get(1, -1).unwrap().at, q(1, 1));
    assert_eq!(found.get(1, 1).unwrap().at, q(24_002, 24_000));
    let at = found.get(1, 0).unwrap().at;
    let cut = s
        .project()
        .phrase(&selected, Phrase::TrimTo { at })
        .unwrap();
    s.act(Command::Edit(cut));
    assert_eq!(frames(&s), [24_001, 35_000, 48_000]);
    assert_eq!(all(&s)[1].1.offset, q(1, 24_000));
    s.act(Command::Undo);
    assert_eq!(frames(&s), [2_117, 24_001, 35_000, 48_000]);
}

#[test]
fn a_window_in_reverse_uses_the_other_end_and_stops_at_the_file() {
    let folder = Folder::new("backwards-edges");
    let (mut s, _) = studio(empty());
    hits(
        &mut s,
        &folder,
        "Hit.wav",
        60_000,
        &[1_000, 25_000, 54_001],
        START,
    );
    let change = SoundChange::Set(SoundSettings {
        gain: None,
        speed: None,
        reverse: Some(true),
        fade_in: Some(15_000),
        fade_out: Some(3_000),
    });
    let edit = s.project().edit_sound(0, None, RATE, change).unwrap();
    s.act(Command::Edit(edit));
    assert_eq!(frames(&s), [5_998, 34_999, 58_999]);
    let found = s.transients(&all(&s)).unwrap();
    let first = found.get(0, -1_000_000).unwrap();
    assert_eq!((first.frame, first.age), (0, 0));
    let last = found.get(2, i64::MAX).unwrap();
    assert_eq!((last.frame, last.age), (59_999, 59_999));
    assert!(last.window.unwrap().reverse);
    let edit = s
        .project()
        .phrase(&all(&s), Phrase::Split { at: q(1, 1) })
        .unwrap();
    s.act(Command::Edit(edit));
    assert_eq!(frames(&s), [5_998, 34_999, 58_999]);
    let right = s.transients(&all(&s)[1..]).unwrap();
    assert_eq!(right.get(0, i64::MIN).unwrap().frame, 24_000);
}

#[test]
fn slip_and_repeats_cross_a_tempo_change_in_their_own_time() {
    let folder = Folder::new("tempo-edges");
    let mut song = empty();
    song.tempos.push(TempoPoint {
        at: q(2, 1),
        speed: q(60, 1),
        ramp: false,
    });
    let (mut s, _) = studio(song);
    hits(
        &mut s,
        &folder,
        "Tick.wav",
        95_000,
        &[100, 24_100, 60_000],
        START,
    );
    let original = all(&s);
    let longer = Placement {
        offset: q(1, 1),
        length: q(8, 1),
        ..original[0].1
    };
    s.act(Command::Edit(Edit::Place {
        remove: original,
        add: vec![(0, longer)],
    }));
    // Base is -24,000. The next turn starts after two quarters of 24,000
    // frames each and one of 48,000. A last partial turn begins at 288,000.
    assert_eq!(
        frames(&s),
        [100, 36_000, 96_100, 120_100, 156_000, 288_100, 312_100]
    );
    let found = s.transients(&all(&s)).unwrap();
    assert_eq!(found.get(4, 0).unwrap().at, q(17, 4));
    assert_eq!(found.get(0, 0).unwrap().age, 24_100);
}

#[test]
fn silence_has_no_marks_and_a_missing_placement_is_refused() {
    let folder = Folder::new("no-edges");
    let (mut s, _) = studio(empty());
    hits(&mut s, &folder, "Quiet.wav", 40_000, &[], START);
    let mut selected = all(&s);
    let found = s.transients(&selected).unwrap();
    assert!(found.is_empty());
    assert!(found.get(0, 0).is_none());
    selected[0].1.id = project::Id::new();
    assert_eq!(
        s.transients(&selected).unwrap_err(),
        "Select the clips again"
    );
}

#[test]
fn a_frame_on_a_ramp_has_its_own_beat_for_a_trim() {
    let folder = Folder::new("ramp-edge");
    let mut song = empty();
    song.tempos = vec![
        TempoPoint {
            at: q(0, 1),
            speed: q(120, 1),
            ramp: true,
        },
        TempoPoint {
            at: q(5, 1),
            speed: q(180, 1),
            ramp: false,
        },
    ];
    let (mut s, _) = studio(song);
    hits(&mut s, &folder, "Pulse.wav", 72_000, &[48_000], START);
    let selected = all(&s);
    let marks = s.transients(&selected).unwrap();
    let t = marks.get(0, 0).unwrap();
    // Five beats in two seconds. In the first second the average speed is
    // 135 BPM, so the attack lands on 2 and 1/4.
    assert_eq!(t.at, q(9, 4));
    let edit = s
        .project()
        .phrase(&selected, Phrase::TrimTo { at: t.at })
        .unwrap();
    s.act(Command::Edit(edit));
    assert_eq!(frames(&s), [48_000]);
    assert_eq!(all(&s)[0].1.offset, q(9, 4));
}

#[test]
fn even_a_quiet_short_loop_cannot_expand_forever() {
    let folder = Folder::new("many-turns");
    let (mut s, _) = studio(empty());
    hits(&mut s, &folder, "No clicks.wav", 8_192, &[], START);
    let old = all(&s);
    let huge = Placement {
        length: q(262_148, 1),
        ..old[0].1
    };
    s.act(Command::Edit(Edit::Place {
        remove: old,
        add: vec![(0, huge)],
    }));
    let why = s.transients(&all(&s)).unwrap_err();
    assert_eq!(why, "Choose a smaller stretch of music to find transients");
}

#[test]
fn a_changed_speed_moves_each_attack_to_the_nearest_playing_frame() {
    let folder = Folder::new("speed-edges");
    let (mut s, _) = studio(empty());
    hits(
        &mut s,
        &folder,
        "Hit.wav",
        60_000,
        &[1_001, 25_000, 54_001],
        START,
    );
    // Double speed. A mark exactly between two samples moves later.
    for (reverse, expected) in [
        (false, [501, 12_500, 27_001]),
        (true, [2_999, 17_500, 29_499]),
    ] {
        let change = SoundChange::Set(SoundSettings {
            speed: model::Speed::new(2, 1),
            reverse: Some(reverse),
            ..SoundSettings::default()
        });
        let edit = s.project().edit_sound(0, None, RATE, change).unwrap();
        s.act(Command::Edit(edit));
        assert_eq!(frames(&s), expected);
        let marks = s.transients(&all(&s)).unwrap();
        let last = marks.get(2, i64::MAX).unwrap();
        assert_eq!((last.frame, last.age), (29_999, 29_999));
    }
    let edit = s
        .project()
        .phrase(&all(&s), Phrase::Split { at: q(1, 1) })
        .unwrap();
    s.act(Command::Edit(edit));
    assert_eq!(frames(&s), [2_999, 17_500, 29_499]);
    let right = s.transients(&all(&s)[1..]).unwrap();
    assert_eq!(right.get(0, i64::MIN).unwrap().frame, 24_000);
}

#[test]
fn anchors_move_detected_hits_and_mirror_the_boundary_on_reverse() {
    let folder = Folder::new("beats-and-hits");
    let (mut s, _) = studio(empty());
    hits(
        &mut s,
        &folder,
        "Beats.wav",
        96_000,
        &[25_000, 50_000, 73_000],
        START,
    );
    assert_eq!(frames(&s), [25_000, 50_000, 73_000]);
    let mut draft = s.project().beat_anchors(0, 0).unwrap();
    draft.insert(q(2, 1), 50_000).unwrap();
    s.act(Command::Edit(draft.edit().unwrap()));
    assert_eq!(frames(&s), [24_000, 48_000, 72_000]);
    let found = s.transients(&all(&s)).unwrap();
    assert_eq!(found.get(1, 0).unwrap().beat.unwrap().length, 96_000);
    let reverse = s
        .project()
        .edit_sound(0, None, RATE, SoundChange::Reverse)
        .unwrap();
    s.act(Command::Edit(reverse));
    // One original frame takes 24/23 frames on the second leg
    // and 24/25 on the first. Round the boundary up in song time.
    assert_eq!(frames(&s), [23_999, 47_999, 72_000]);
    s.act(Command::Undo);
    assert_eq!(frames(&s), [24_000, 48_000, 72_000]);
    s.act(Command::Undo);
    assert_eq!(frames(&s), [25_000, 50_000, 73_000]);
}

#[test]
fn slices_keep_both_mics_together_and_adjust_one_frame_at_a_time() {
    use studio::SliceBy;
    let folder = Folder::new("slice-mics");
    let (mut s, _) = studio(empty());
    hits(&mut s, &folder, "Top.wav", 48_000, &[1_200, 24_001], START);
    hits(
        &mut s,
        &folder,
        "Bottom.wav",
        48_000,
        &[1_200, 24_002, 36_000],
        Onto::At {
            track: 1,
            at: q(0, 1),
        },
    );
    let before = s.project().clone();
    let mut draft = s.slices(&all(&s)).unwrap();
    // One mark for the two transients a frame apart.
    assert_eq!(draft.suggest(SliceBy::Transients).unwrap(), 1);
    let marks: Vec<_> = draft.marks().iter().map(|m| m.frame).collect();
    assert_eq!(marks, [1_200, 24_001, 36_000]);
    assert_eq!(draft.detail(24_001).unwrap().track, 0);
    draft.move_to(1, 24_000).unwrap();
    draft.move_to(1, 1_201).unwrap_err();
    draft.remove(0);
    assert_eq!(draft.add(12_000).unwrap(), 0);
    let edit = draft.edit(&s).unwrap();
    s.act(Command::Edit(edit));
    assert_eq!(s.problem(), None);
    let bank = &s.project().banks[0];
    assert_eq!(bank.pads.len(), 4);
    assert!(bank.pads.iter().all(|pad| pad.sounds.len() == 2));
    assert_eq!(all(&s).len(), 8);
    for (i, (_, p)) in all(&s).iter().enumerate() {
        assert_eq!(p.at, q(i64::try_from(i % 4).unwrap(), 2));
        // Add sound rounds a two-beat file up to the whole bar. The
        // last pad and placement keep those two beats of rest.
        assert_eq!(p.length, if i % 4 == 3 { q(5, 2) } else { q(1, 2) });
    }
    draft.edit(&s).unwrap_err();
    assert_eq!(s.undo_name(), Some("Slice sound"));
    s.act(Command::Undo);
    assert_eq!(s.project(), &before);
    s.act(Command::Redo);
    assert_eq!(s.project().banks.len(), 1);
}

#[test]
fn even_a_quiet_sound_has_the_grid_a_waveform_and_mirrored_anchor_marks() {
    use studio::SliceBy;
    let folder = Folder::new("slice-quiet");
    let (mut s, _) = studio(empty());
    hits(&mut s, &folder, "Quiet.wav", 96_000, &[], START);
    let mut draft = s.slices(&all(&s)).unwrap();
    assert_eq!(draft.suggest(SliceBy::Transients).unwrap(), 0);
    assert_eq!(draft.marks(), []);
    draft.edit(&s).unwrap_err();
    draft.suggest(SliceBy::Grid(q(1, 4))).unwrap();
    assert_eq!(draft.marks().len(), 15);
    assert_eq!(draft.detail(6_000).unwrap().age, 6_000);
    draft.suggest(SliceBy::Grid(q(1, 64))).unwrap_err();
    assert_eq!(draft.marks().len(), 15);
    let mut clock = s.project().beat_anchors(0, 0).unwrap();
    clock.insert(q(1, 1), 23_500).unwrap();
    s.act(Command::Edit(clock.edit().unwrap()));
    draft.edit(&s).unwrap_err();
    let changed = s
        .project()
        .edit_sound(0, None, RATE, SoundChange::Reverse)
        .unwrap();
    s.act(Command::Edit(changed));
    let mut draft = s.slices(&all(&s)).unwrap();
    draft.suggest(SliceBy::Anchors).unwrap();
    assert_eq!(draft.marks().len(), 1);
    let mark = draft.marks()[0];
    assert_eq!((mark.at, mark.frame), (q(3, 1), 72_000));
    s.act(Command::Edit(draft.edit(&s).unwrap()));
    assert_eq!(s.project().banks[0].pads[0].length, q(3, 1));
}
