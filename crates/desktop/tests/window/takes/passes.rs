//! The passes of a take that went round a loop, under its row.

use project::{Edit, Project, Region};
use rune::Key;
use studio::{Command, Gesture, Rehearsal, Studio};
use timing::Quarters;

use super::{SMALLEST, coming::listening, focused, open, press, reasons, rows, run, waiting};
use crate::{Desk, until};

fn repeat(studio: &mut Studio, at: u32, length: u32) {
    studio.act(Command::Edit(Edit::Loop(Region {
        at: Quarters::whole(at),
        length: Quarters::whole(length),
        on: true,
    })));
}

/// The example at another tempo. At 120 BPM a beat has 24,000 frames.
fn song(speed: u32) -> Project {
    Project {
        speed: Quarters::whole(speed),
        ..desktop::jam()
    }
}

/// From the first beat to the eighth, back to the fourth, and there again. That is four
/// seconds, then two, and then 65,808 frames, because the devices keep back 6,192.
fn play(desk: &mut Desk) {
    repeat(&mut desk.screen.state.studio, 4, 4);
    run_on(desk, 360_000);
    until(desk, |desk| {
        let takes = desk.screen.state.studio.takes().list;
        !takes[0].passes.is_empty()
    });
    desk.wait(480);
}

fn run_on(desk: &mut Desk, frames: usize) {
    let launch = Command::Perform(Gesture::LaunchScene(1));
    desk.screen.state.act(launch);
    desk.wait(frames);
    desk.click("Stop");
    desk.wait(48_000);
}

/// One that never looped, and then one that did.
fn looped(size: (f32, f32)) -> Desk {
    let mut desk = Desk::with(song(120), size);
    desk.wait(4_800);
    run(&mut desk, 0);
    play(&mut desk);
    assert_eq!(waiting(&desk), 2);
    desk.click("Takes");
    desk
}

/// Some that never looped, and then one that went round so often that nobody can count
/// along. Every beat has 3,000 frames, and that is also the shortest loop.
fn often(passes: usize, older: usize, size: (f32, f32)) -> Desk {
    let room = Rehearsal::default();
    let mut studio = Studio::new(song(960), Box::new(room.clone()));
    let wait = |studio: &mut Studio, frames| {
        room.wait(frames);
        studio.look();
    };
    wait(&mut studio, 4_800);
    while studio.waiting_takes().count() < older {
        studio.act(Command::Perform(Gesture::LaunchScene(0)));
        wait(&mut studio, 9_600);
        studio.act(Command::Stop);
        wait(&mut studio, 9_600);
    }
    repeat(&mut studio, 0, 1);
    studio.act(Command::Perform(Gesture::LaunchScene(1)));
    for _ in 0..passes.div_ceil(4) {
        wait(&mut studio, 4 * 3_000);
    }
    studio.act(Command::Stop);
    wait(&mut studio, 9_600);
    let mut desk = Desk::around(studio, room, size);
    until(&mut desk, |desk| {
        let takes = desk.screen.state.studio.takes().list;
        takes[0].passes.len() >= passes - 4
    });
    desk
}

fn in_song(desk: &Desk) -> Vec<u64> {
    let take = desk.screen.state.studio.takes().list.swap_remove(0);
    let passes = take.passes.into_iter().filter(|pass| pass.is_in_song);
    passes.map(|pass| pass.number + 1).collect()
}

const OPENER: &str = "Passes (take 1)";

#[test]
fn a_take_that_looped_opens_to_show_its_passes() {
    let mut desk = looped((1_400.0, 700.0));
    assert_eq!(rows(&desk), ["Take 1", "Take 2"]);
    assert!(desk.find("Passes (take 2)").is_none(), "it never looped");
    let opener = desk.get(OPENER);
    assert_eq!(opener.value, "3 passes");
    assert_eq!(opener.description, "Capture means pass 2");
    let plain = desk.get("Take 2").bounds[3];
    desk.click(OPENER);
    let all = ["Take 1", "Pass 3", "Pass 2", "Pass 1", "Take 2"];
    assert_eq!(rows(&desk), all);
    desk.get("Passes of take 1");
    let told = [
        ("Pass 1", "0:04 · Drums, Bass"),
        ("Pass 2", "0:02 · Drums, Bass · Capture means this one"),
        ("Pass 3", "0:01 · Drums, Bass · Not whole"),
    ];
    for (pass, about) in told {
        assert_eq!(desk.get(pass).description, about);
        let button = format!("Capture (take 1, {})", pass.to_lowercase());
        assert_eq!(desk.get(&button).description, about);
    }
    // All of that can be seen too.
    for seen in [
        "3 passes",
        "0:04",
        "0:01",
        "Capture means this one",
        "Not whole",
    ] {
        assert!(desk.find(seen).is_some(), "{seen}");
    }
    assert_eq!(desk.get("Take 2").bounds[3], plain);
    desk.click(OPENER);
    assert_eq!(rows(&desk), ["Take 1", "Take 2"]);
}

/// Nobody has said anything about the others.
#[test]
fn a_captured_pass_leaves_its_take_in_the_list_and_both_say_so() {
    let mut desk = looped((1_400.0, 700.0));
    desk.click(OPENER);
    let song = desk.screen.state.studio.project().clone();
    desk.click("Capture (take 1, pass 1)");
    desk.wait(480);
    assert_ne!(*desk.screen.state.studio.project(), song);
    assert_eq!(in_song(&desk), [1]);
    assert_eq!(rows(&desk).len(), 5);
    assert_eq!(
        desk.get("Pass 1").description,
        "0:04 · Drums, Bass · In the song"
    );
    let told = "Capture means pass 2 · pass 1 is in the song";
    assert_eq!(desk.get(OPENER).description, told);
    assert!(desk.find(told).is_some() && desk.find("In the song").is_some());
    // It can't be there twice, and pressing that says nothing.
    let button = desk.get("Capture (take 1, pass 1)");
    assert!(button.disabled && button.focused);
    desk.click("Capture (take 1, pass 1)");
    assert_eq!(desk.screen.state.studio.problem(), None);
    super::command(&mut desk, 'z', false);
    assert_eq!(in_song(&desk).len(), 0);
    assert_eq!(*desk.screen.state.studio.project(), song);
    assert_eq!(desk.get("Pass 1").description, "0:04 · Drums, Bass");
    let button = desk.get("Capture (take 1, pass 1)");
    assert!(button.focused && !button.disabled);
}

/// Both were played at the same place in the song.
#[test]
fn a_pass_whose_place_is_taken_says_why_in_its_own_row() {
    let mut desk = looped((1_400.0, 700.0));
    desk.click(OPENER);
    desk.click("Capture (take 1, pass 3)");
    desk.wait(480);
    assert_eq!((in_song(&desk), reasons(&desk).len()), (vec![3], 0));
    let place = |desk: &Desk, row: &str| desk.get(row).bounds[1];
    desk.click("Capture (take 1, pass 2)");
    desk.wait(480);
    // Whatever had to make room has done so.
    (0..20).for_each(|_| desk.wait(480));
    let why = desk.screen.state.studio.refused_capture();
    let why = why.expect("there is something already").to_owned();
    let said = reasons(&desk);
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].0, why);
    let at = said[0].1.bounds[1];
    assert!(place(&desk, "Pass 2") < at && at < place(&desk, "Pass 1"));
    // There is room for it, so it pushes none of them out of sight.
    let [_, first, _, inner] = desk.get("Passes of take 1").bounds;
    for pass in ["Pass 3", "Pass 2", "Pass 1"] {
        let [_, top, _, tall] = desk.get(pass).bounds;
        assert!(top >= first && top + tall <= first + inner + 2.0, "{pass}");
    }
    assert!(first + inner < place(&desk, "Take 2"));
    assert_eq!(in_song(&desk), [3]);
    // The same for the take itself, whose row is another.
    desk.click("Capture (take 1)");
    (0..20).for_each(|_| desk.wait(480));
    let said = reasons(&desk);
    assert_eq!(said.len(), 1);
    assert!(said[0].1.bounds[1] < place(&desk, OPENER));
    // Undo makes room.
    super::command(&mut desk, 'z', false);
    desk.click("Capture (take 1, pass 2)");
    desk.wait(480);
    assert_eq!((in_song(&desk), reasons(&desk).len()), (vec![2], 0));
}

#[test]
fn the_keyboard_goes_through_the_passes_and_back() {
    let mut desk = looped(SMALLEST);
    let is_on = |desk: &Desk, name: &str| assert_eq!(focused(desk).as_deref(), Some(name));
    is_on(&desk, "Capture (take 1)");
    press(&mut desk, Key::Down);
    is_on(&desk, OPENER);
    // Folded there is nothing between this and the next take.
    press(&mut desk, Key::Down);
    is_on(&desk, "Capture (take 2)");
    press(&mut desk, Key::Up);
    press(&mut desk, Key::Right);
    assert_eq!(rows(&desk).len(), 5);
    is_on(&desk, OPENER);
    let ways = [
        (Key::Down, "Capture (take 1, pass 3)"),
        (Key::Down, "Capture (take 1, pass 2)"),
        (Key::End, "Capture (take 1, pass 1)"),
        (Key::Down, "Capture (take 2)"),
        (Key::Up, "Capture (take 1, pass 1)"),
        (Key::Home, "Capture (take 1, pass 3)"),
        (Key::Up, OPENER),
        (Key::Right, "Capture (take 1, pass 3)"),
        (Key::Left, OPENER),
        (Key::End, "Capture (take 2)"),
        (Key::Home, "Capture (take 1)"),
    ];
    for (key, name) in ways {
        press(&mut desk, key);
        is_on(&desk, name);
    }
    press(&mut desk, Key::Down);
    press(&mut desk, Key::Down);
    press(&mut desk, Key::Enter);
    desk.wait(480);
    assert_eq!(in_song(&desk), [3]);
    is_on(&desk, "Capture (take 1, pass 3)");
    press(&mut desk, Key::Left);
    press(&mut desk, Key::Left);
    is_on(&desk, OPENER);
    assert_eq!(rows(&desk).len(), 2);
    // Return does the same as the arrows.
    press(&mut desk, Key::Enter);
    assert_eq!(rows(&desk).len(), 5);
    press(&mut desk, Key::Down);
    press(&mut desk, Key::Escape);
    assert_eq!(rows(&desk).len(), 0);
    is_on(&desk, "Takes");
}

#[test]
fn focus_goes_to_the_next_take_when_the_one_of_a_pass_goes() {
    let mut desk = looped(SMALLEST);
    let take = desk.screen.state.studio.takes().list[0].id;
    for downs in [1, 3] {
        desk.click(OPENER);
        press(&mut desk, Key::Home);
        (0..downs).for_each(|_| press(&mut desk, Key::Down));
        let was = focused(&desk).expect("something");
        assert!(was.contains("ass"), "{was}");
        desk.screen.state.act(Command::DiscardTake(take));
        desk.wait(480);
        desk.wait(480);
        assert_eq!(rows(&desk), ["Take 1"]);
        assert_eq!(focused(&desk).as_deref(), Some("Capture (take 1)"));
        desk.screen.state.act(Command::Undo);
        desk.wait(480);
        assert_eq!(rows(&desk).first().map(String::as_str), Some("Take 1"));
        if rows(&desk).len() > 2 {
            desk.click(OPENER);
        }
    }
}

#[test]
fn one_take_is_open_at_a_time() {
    let mut desk = looped((1_400.0, 700.0));
    play(&mut desk);
    assert_eq!(waiting(&desk), 3);
    desk.click(OPENER);
    assert_eq!(rows(&desk).len(), 6);
    desk.click("Passes (take 2)");
    let all = ["Take 1", "Take 2", "Pass 3", "Pass 2", "Pass 1", "Take 3"];
    assert_eq!(rows(&desk), all);
    desk.get("Capture (take 2, pass 3)");
}

/// The passes of a run have a place of their own, which isn't larger for more of them.
#[test]
fn thousands_of_passes_push_nothing_away() {
    let mut desk = often(2_048, 1, SMALLEST);
    open(&mut desk);
    desk.click(OPENER);
    let count = desk.screen.state.studio.takes().list[0].passes.len();
    assert!(count > 2_000, "{count}");
    assert_eq!(desk.get(OPENER).value, format!("{count} passes"));
    let shown = rows(&desk);
    // Only those near what can be seen are there at all.
    assert!(shown.len() < 40, "{}", shown.len());
    let newest = format!("Pass {count}");
    assert!(shown.contains(&newest) && !shown.contains(&"Pass 1".into()));
    let [_, top, _, tall] = desk.get("Takes that wait").bounds;
    let [_, first, _, inner] = desk.get("Passes of take 1").bounds;
    assert!(first >= top && first + inner <= top + tall);
    // The older take is right below.
    let older = desk.get("Take 2").bounds;
    assert!(older[1] < first + inner + 30.0);
    // The oldest is one key away, and can be captured.
    press(&mut desk, Key::Down);
    press(&mut desk, Key::End);
    (0..30).for_each(|_| desk.wait(480));
    let oldest = "Capture (take 1, pass 1)";
    assert_eq!(focused(&desk).as_deref(), Some(oldest));
    let [_, y, _, height] = desk.get(oldest).bounds;
    let [_, first, _, inner] = desk.get("Passes of take 1").bounds;
    assert!(first <= y && y + height <= first + inner);
    press(&mut desk, Key::Enter);
    desk.wait(480);
    assert_eq!(in_song(&desk), [1]);
}

/// There are more passes, and more takes, than either place can show.
#[test]
fn a_pass_is_cut_in_half_when_there_are_more() {
    for height in [320.0, 400.0, 700.0] {
        let mut desk = often(40, 16, (SMALLEST.0, height));
        open(&mut desk);
        desk.click(OPENER);
        (0..30).for_each(|_| desk.wait(480));
        // The rows of the passes are there beyond their place too, so each list is held
        // against its own rows.
        for (list, own) in [("Passes of take 1", "Pass "), ("Takes that wait", "Take ")] {
            let [_, y, _, tall] = desk.get(list).bounds;
            let end = y + tall;
            let mut rows = rows(&desk);
            rows.retain(|row| row.starts_with(own));
            let is_cut = rows.iter().any(|row| {
                let [_, y, _, tall] = desk.get(row).bounds;
                (y + 8.0..=y + tall.min(28.0) - 8.0).contains(&end)
            });
            assert!(is_cut, "{height}: {list} ends at {end}");
        }
    }
}

/// Somebody who unfolds the last take that can be seen sees its passes.
#[test]
fn passes_are_brought_into_view_when_they_are_unfolded() {
    let mut desk = looped(SMALLEST);
    (0..5).for_each(|_| play(&mut desk));
    open(&mut desk);
    let opener = "Passes (take 6)";
    for _ in 0..20 {
        if focused(&desk).as_deref() == Some(opener) {
            break;
        }
        press(&mut desk, Key::Down);
    }
    assert_eq!(focused(&desk).as_deref(), Some(opener));
    press(&mut desk, Key::Enter);
    (0..30).for_each(|_| desk.wait(480));
    let [_, top, _, tall] = desk.get("Takes that wait").bounds;
    let [_, y, _, height] = desk.get("Passes of take 6").bounds;
    assert!(top <= y && y + height <= top + tall + 0.5, "{y}, {height}");
}

#[test]
fn every_button_of_a_pass_has_a_name_of_its_own() {
    let mut desk = looped((1_400.0, 700.0));
    play(&mut desk);
    desk.click(OPENER);
    let mut buttons = desk.all();
    buttons.retain(|(_, on)| on.role == "button");
    let mut names: Vec<_> = buttons.iter().map(|(name, _)| name.clone()).collect();
    names.sort_unstable();
    let count = names.len();
    names.dedup();
    assert_eq!(names.len(), count);
    for (name, found) in buttons {
        let least = if name == "Takes" { 12.0 } else { 24.0 };
        assert!(found.bounds[3] >= least, "{name} is too small to hit");
    }
}

/// The area is so low there that the reason would be below what can be seen.
#[test]
fn a_reason_is_brought_into_view_in_the_smallest_window() {
    let mut desk = often(40, 1, SMALLEST);
    open(&mut desk);
    desk.click(OPENER);
    let count = desk.screen.state.studio.takes().list[0].passes.len();
    for pass in [count, count - 1] {
        desk.click(&format!("Capture (take 1, pass {pass})"));
    }
    (0..30).for_each(|_| desk.wait(480));
    let said = reasons(&desk);
    assert_eq!(said.len(), 1);
    let [_, top, _, tall] = desk.get("Passes of take 1").bounds;
    let [_, y, _, height] = said[0].1.bounds;
    assert!(
        top <= y && y + height <= top + tall,
        "{y} and {height} in {top} and {tall}"
    );
}

/// All passes of a take can be there, and the end of them below what is seen.
#[test]
fn a_reason_is_brought_into_view_when_the_passes_do_not_scroll() {
    for height in [320.0, 400.0, 480.0] {
        let mut desk = looped((SMALLEST.0, height));
        (0..5).for_each(|_| play(&mut desk));
        let take = desk.screen.state.studio.takes().list[5].id;
        open(&mut desk);
        desk.screen.state.show_passes(take);
        for pass in [2, 0] {
            desk.screen.state.act(Command::CapturePass { take, pass });
            desk.wait(480);
        }
        (0..30).for_each(|_| desk.wait(480));
        let why = desk.screen.state.studio.refused_capture();
        let why = why.expect("the place is taken").to_owned();
        // The strip has a status as well, and the first take is above it by now.
        let mut said = reasons(&desk);
        said.retain(|(words, _)| *words == why);
        assert_eq!(said.len(), 1, "{height}");
        let [_, top, _, tall] = desk.get("Takes that wait").bounds;
        let [_, y, _, high] = said[0].1.bounds;
        assert!(top <= y && y + high <= top + tall + 0.5, "{height}: {y}");
    }
}

/// Whoever has scrolled away with a wheel is still where the keyboard was.
#[test]
fn a_pass_that_is_scrolled_away_keeps_focus() {
    let mut desk = often(400, 1, SMALLEST);
    open(&mut desk);
    desk.click(OPENER);
    let count = desk.screen.state.studio.takes().list[0].passes.len();
    press(&mut desk, Key::Down);
    press(&mut desk, Key::Down);
    let [x, y, width, height] = desk.get("Passes of take 1").bounds;
    let (x, y) = (x + width / 2.0, y + height / 2.0);
    desk.screen.wheel(x, y, -5_000.0);
    (0..30).for_each(|_| desk.wait(480));
    let far = rows(&desk)
        .iter()
        .any(|row| *row == format!("Pass {}", count - 178));
    assert!(far, "{:?}", rows(&desk));
    press(&mut desk, Key::Down);
    (0..30).for_each(|_| desk.wait(480));
    let next = format!("Capture (take 1, pass {})", count - 2);
    assert_eq!(focused(&desk), Some(next));
}

/// The takes were scrolled as well, so that all of the passes are out of sight.
#[test]
fn the_keyboard_brings_a_pass_back_with_the_place_that_it_is_in() {
    let mut desk = often(40, 30, SMALLEST);
    open(&mut desk);
    desk.click(OPENER);
    press(&mut desk, Key::Down);
    press(&mut desk, Key::Down);
    let [x, y, width, height] = desk.get("Takes that wait").bounds;
    // At the edge, where the takes are and the passes aren't.
    desk.screen.wheel(x + 4.0, y + height / 2.0, -5_000.0);
    (0..30).for_each(|_| desk.wait(480));
    let [_, first, _, inner] = desk.get("Passes of take 1").bounds;
    assert!(first + inner < y, "{first}, {inner} high");
    press(&mut desk, Key::Down);
    (0..30).for_each(|_| desk.wait(480));
    let on = focused(&desk).expect("a pass");
    assert!(on.starts_with("Capture (take 1, pass "), "{on}");
    let [left, top, wide, tall] = desk.get(&on).bounds;
    assert!(top >= y && top + tall <= y + height, "{top}, {tall} high");
    assert!(left >= x && left + wide <= x + width);
}

/// A screen reader can unfold another take without going there.
#[test]
fn focus_goes_to_the_line_of_the_passes_when_they_are_folded() {
    let mut desk = looped((1_400.0, 700.0));
    play(&mut desk);
    let other = desk.screen.state.studio.takes().list[1].id;
    open(&mut desk);
    desk.click(OPENER);
    press(&mut desk, Key::Down);
    press(&mut desk, Key::Down);
    let was = focused(&desk).expect("a pass");
    assert!(was.starts_with("Capture (take 1, pass "), "{was}");
    desk.screen.state.show_passes(other);
    desk.wait(480);
    desk.wait(480);
    assert!(desk.find("Capture (take 2, pass 1)").is_some());
    assert_eq!(focused(&desk).as_deref(), Some(OPENER));
}

/// Its recording needs files of its own first, and somebody else makes those.
#[test]
fn a_pass_on_its_way_says_so_and_its_take_stays() {
    let mut desk = listening();
    run(&mut desk, 0);
    play(&mut desk);
    run(&mut desk, 0);
    // The one in the middle has passes. The tempo is that of the example.
    let take = desk.screen.state.studio.takes().list[1].clone();
    let passes = take.passes.len();
    assert_eq!(desk.get("Takes").value, "2 older");
    desk.click("Takes");
    desk.click("Passes (take 2)");
    let room = desk.room.clone();
    let held = room.hold_files();
    desk.click("Capture (take 2, pass 1)");
    desk.wait(480);
    let studio = &desk.screen.state.studio;
    assert_eq!(studio.pass_on_its_way(), Some((take.id, 0)));
    assert_eq!(desk.get("Pass 1").value, "Capturing");
    assert!(desk.get("Pass 1").description.ends_with(" · Capturing"));
    assert_eq!(desk.get("Take 2").value, "", "nobody wants all of it");
    assert_eq!(desk.get("Takes").value, "2 older");
    let quiet = [
        "Capture (take 1)",
        "Capture (take 2)",
        "Discard (take 2)",
        "Capture (take 2, pass 1)",
        "Capture (take 2, pass 2)",
        "Discard all",
    ];
    for name in quiet {
        assert!(desk.get(name).disabled, "{name}");
    }
    assert!(!desk.get("Discard (take 1)").disabled);
    drop(held);
    until(&mut desk, |desk| {
        assert_eq!(desk.get("Takes").value, "2 older");
        !desk.screen.state.studio.is_capturing()
    });
    desk.wait(480);
    assert_eq!(rows(&desk).len(), 3 + passes);
    assert!(desk.get("Pass 1").description.ends_with(" · In the song"));
    let focus = Some("Capture (take 2, pass 1)".into());
    assert_eq!((focused(&desk), waiting(&desk)), (focus, 3));
}
