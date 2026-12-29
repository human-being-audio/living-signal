//! Rebuilding the Arrangement without losing distant controls.
use crate::{Window, app, crowd};
use project::{Clip, Edit, Named, Note, Placement};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use serde_json::Value;
use std::cell::Cell;
use studio::{Buffer, Command, Rehearsal, Studio, Venue};
use timing::Quarters;

thread_local! {
    static BLOCKS: Cell<usize> = const { Cell::new(0) };
    static VERSIONS: Cell<usize> = const { Cell::new(0) };
}

pub(super) fn visited() {
    VERSIONS.set(VERSIONS.get() + 1);
}

pub(super) fn built() {
    BLOCKS.set(BLOCKS.get() + 1);
}

fn taken() -> usize {
    BLOCKS.replace(0)
}

pub(super) fn fixture() -> Runtime<Window> {
    let mut project = crowd();
    for index in 0..64 {
        let first = project.clips.len();
        for part in 1..=2 {
            project.clips.push(Clip {
                name: format!("Phrase {part}"),
                length: Quarters::whole(16),
                notes: (0..64)
                    .map(|at| Note {
                        at: Quarters::new(at, 4).unwrap(),
                        length: Quarters::new(1, 8).unwrap(),
                        key: 36 + u8::try_from(at % 5).unwrap(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            });
        }
        project.tracks[index].placements = (0..12)
            .map(|i| Placement {
                clip: u32::try_from(first + i % 2).unwrap(),
                at: Quarters::whole(16 * u32::try_from(i + usize::from(i >= 2)).unwrap()),
                length: Quarters::whole(16),
                ..Default::default()
            })
            .collect();
    }
    let mut room = Rehearsal::default();
    room.set_buffer(Buffer::Frames256);
    let mut window = Window::new(Studio::new(project, Box::new(room)));
    window.show_arrangement();
    let env = Env {
        system_dark: true,
        scale: 2.0,
    };
    let mut screen = app(move || window).headless_runtime((1_400.0, 900.0), env);
    screen.frame(0.0);
    screen
}

fn placements(screen: &Runtime<Window>) -> usize {
    let tree: Value = serde_json::from_str(&screen.accessibility_json().to_string()).expect("JSON");
    let mut pending = vec![&tree];
    let mut count = 0;
    while let Some(node) = pending.pop() {
        pending.extend(node["children"].as_array().into_iter().flatten());
        if node["role"] == "list-box-option"
            && node["name"]
                .as_str()
                .is_some_and(|name| name.contains(", Phrase "))
        {
            count += 1;
        }
    }
    count
}

#[test]
fn an_unchanged_distant_lane_is_not_built_again() {
    let mut screen = fixture();
    // Counting actual builds would also count Rune's extra verification passes.
    screen.verify_memos(rune::memo::MemoVerifyMode::Off);
    assert_eq!(placements(&screen), 768);
    assert!(taken() >= 768);
    screen.invalidate();
    screen.frame(0.0);
    assert_eq!(placements(&screen), 768);
    assert_eq!(taken(), 0, "visible and distant placements are unchanged");
    let clip = screen.state.studio.project().tracks[62].placements[0].clip as usize;
    let before = screen.state.studio.project().clips[clip].notes[3].clone();
    let after = Note {
        key: 71,
        ..before.clone()
    };
    screen.state.act(Command::Edit(Edit::Notes {
        clip,
        remove: vec![before.number],
        add: vec![after],
    }));
    screen.invalidate();
    screen.frame(0.0);
    assert_eq!(placements(&screen), 768);
    let builds = taken();
    assert!(
        (6..=12).contains(&builds),
        "one lane changed, rebuilt {builds}"
    );
}

#[test]
fn a_distant_clip_reappears_with_its_focus_and_its_new_title() {
    let mut screen = fixture();
    assert_eq!(placements(&screen), 768);
    let placed = screen.state.studio.project().tracks[63].placements[11];
    let key = format!("placed-{}", placed.id);
    let name = "Vocal chops 8, Phrase 2 at 49, 4 bars";
    screen.focus_by_role("option", name);
    screen.frame(0.0);
    assert_eq!(screen.presented_focus_key(), Some(key.as_str()));
    // Wheel input can take over while focus is moving.
    screen.wheel_xy(650.0, 350.0, 0.0, -3_000.0);
    screen.frame(0.0);
    screen.wheel_xy(650.0, 350.0, -1_300.0, 0.0);
    screen.frame(0.0);
    let (left, top) = screen.scroll_offset_f64("arrangement").unwrap();
    assert!(top > 1_000.0 && left > 100.0, "{left},{top}");
    screen.state.act(Command::Edit(Edit::Name {
        what: Named::Clip(placed.clip as usize),
        name: "Phrase 3".into(),
    }));
    screen.invalidate();
    screen.frame(0.0);
    screen.find_by_role("option", name).unwrap_err();
    assert!(
        screen
            .find_by_role("option", "Vocal chops 8, Phrase 3 at 49, 4 bars")
            .unwrap()
            .focused
    );
    screen.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::NONE,
    });
    screen.frame(0.0);
    let selected = &screen.state.arranged.selected;
    assert_eq!(selected.len(), 1);
    assert_eq!((selected[0].0, selected[0].1.id), (63, placed.id));
    assert_eq!(placements(&screen), 768);
    assert_eq!(screen.presented_focus_key(), Some(key.as_str()));
}

#[test]
fn the_same_visible_placement_must_pick_the_new_offset() {
    let mut screen = fixture();
    let old = screen.state.studio.project().tracks[0].placements[1];
    let new = Placement {
        offset: Quarters::whole(1),
        ..old
    };
    let name = "Kick 1, Phrase 2 at 5, 4 bars";
    screen.focus_by_role("option", name);
    screen.state.act(Command::Edit(Edit::Place {
        remove: vec![(0, old)],
        add: vec![(0, new)],
    }));
    screen.invalidate();
    screen.frame(0.0);
    assert_eq!(screen.state.studio.project().tracks[0].placements[1], new);
    assert_eq!(
        screen.state.studio.project().tracks[0].placements[1].id,
        old.id
    );
    assert!(screen.find_by_role("option", name).unwrap().focused);
    screen.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::NONE,
    });
    screen.frame(0.0);
    assert_eq!(screen.state.arranged.selected, [(0, new)]);
}

#[test]
fn removing_a_row_keeps_the_handler_on_the_right_track() {
    let mut screen = fixture();
    let id = screen.state.studio.project().tracks[1].placements[1].id;
    let name = "Snare 1, Phrase 2 at 5, 4 bars";
    screen.focus_by_role("option", name);
    screen.state.act(Command::Edit(Edit::RemoveTrack(0)));
    screen.invalidate();
    screen.frame(0.0);
    assert_eq!(placements(&screen), 63 * 12);
    assert_eq!(
        screen.presented_focus_key(),
        Some(format!("placed-{id}").as_str())
    );
    screen.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::NONE,
    });
    screen.frame(0.0);
    let picked = &screen.state.arranged.selected;
    assert_eq!(picked.len(), 1);
    assert_eq!((picked[0].0, picked[0].1.id), (0, id));
}

fn image(screen: &Runtime<Window>) -> Vec<[u32; 4]> {
    let mut data = Vec::new();
    for p in screen.instances() {
        data.extend(
            [p.rect, p.radii, p.fill, p.border, p.params, p.uv, p.clip]
                .map(|a| a.map(f32::to_bits)),
        );
        data.push(p.fade);
    }
    data
}

#[test]
fn a_reused_picture_is_the_same_as_a_fresh_one_after_an_edit() {
    let mut screen = fixture();
    let clip = screen.state.studio.project().tracks[0].placements[0].clip as usize;
    let before = screen.state.studio.project().clips[clip].notes[7].clone();
    let after = Note {
        key: 55,
        ..before.clone()
    };
    for edit in [
        Edit::Hue {
            track: 2,
            hue: Some(277),
        },
        Edit::Meter {
            bar: 1,
            meter: timing::Meter::new(3, 4),
        },
        Edit::Name {
            what: Named::Track(1),
            name: "Dry, Snare".into(),
        },
        Edit::Notes {
            clip,
            remove: vec![before.number],
            add: vec![after],
        },
    ] {
        screen.state.act(Command::Edit(edit));
        screen.invalidate();
        screen.frame(0.0);
        let pixels = image(&screen);
        let tree = screen.accessibility_json();
        screen.invalidate_memos_by_prefix(super::reuse::PREFIX);
        screen.invalidate();
        screen.frame(0.0);
        assert!(
            tree == screen.accessibility_json(),
            "a label, focus or position changed"
        );
        assert!(pixels == image(&screen), "drawing changed");
    }
}

#[test]
fn zoom_must_not_scan_for_reusable_rows_that_cannot_possibly_match() {
    let mut screen = fixture();
    assert!(VERSIONS.replace(0) >= 64);
    for beat in [10.0, 12.0, 14.0, 16.0] {
        *screen.state.arranged.scale().unwrap() = beat;
        screen.invalidate();
        screen.frame(0.0);
        assert_eq!(placements(&screen), 768);
        assert_eq!(VERSIONS.replace(0), 0, "all rows changed scale");
    }
}

#[test]
fn a_reader_can_choose_the_last_clip_and_see_it_without_scrolling_by_hand() {
    check_reveal(rune::a11y::Action::Click);
}

#[test]
fn a_reader_can_focus_the_last_clip_without_selecting_it() {
    check_reveal(rune::a11y::Action::Focus);
}

fn check_reveal(action: rune::a11y::Action) {
    let mut screen = fixture();
    let name = "Vocal chops 8, Phrase 2 at 49, 4 bars";
    let [x, y, _, _] = screen.find_by_role("option", name).unwrap().rect;
    assert!(x > 1400.0 && y > 900.0, "{x}, {y}");
    let chose = screen.accessibility_action_by_role("option", name, action, None);
    assert!(chose.unwrap());
    for _ in 0..12 {
        screen.frame(0.1);
    }
    let clip = screen.find_by_role("option", name).unwrap();
    let [x, y, w, h] = clip.rect;
    assert!(clip.focused);
    if action == rune::a11y::Action::Click {
        let placement = screen.state.studio.project().tracks[63].placements[11];
        assert_eq!(screen.state.arranged.selected, [(63, placement)]);
    } else {
        assert_eq!(screen.state.arranged.selected.len(), 0);
    }
    assert!(
        x >= 0.0 && y >= 0.0 && x + w <= 1401.0 && y + h <= 901.0,
        "the last clip stayed out of sight at {:?}",
        clip.rect
    );
}

#[test]
fn leaving_the_arrangement_releases_the_old_lane_drawings() {
    let mut screen = fixture();
    screen.verify_memos(rune::memo::MemoVerifyMode::Off);
    assert!(taken() >= 768);
    screen.state.show_launcher();
    screen.invalidate();
    screen.frame(0.0);
    screen.state.show_arrangement();
    screen.invalidate();
    screen.frame(0.0);
    assert_eq!(placements(&screen), 768);
    assert!(
        taken() >= 768,
        "Rune kept the old thumbnails in the Launcher"
    );
    screen.invalidate();
    screen.frame(0.0);
    assert_eq!(taken(), 0, "do not evict twice");
}
