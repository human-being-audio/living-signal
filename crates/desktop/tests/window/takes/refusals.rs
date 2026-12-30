//! A take that could not be kept as a file in a real recovery record.

use project::{Id, OnePass, Refusal, RefusalReason};
use rune::LiveRegion;
use timing::Quarters;

use super::*;

/// Resume with one full take and an older one whose file was refused.
/// Keep the original folder separate so a test can return the missing file.
fn resume(folder: &Kept, count: usize, passes: bool) -> (Desk, PathBuf, PathBuf) {
    let mut desk = folder.desk(jam(), SMALLEST);
    desk.wait(4_800);
    run(&mut desk, 1);
    run(&mut desk, 0);
    assert!(desk.screen.state.studio.settle());
    drop(desk);
    let source = Vault::open(&folder.0).expect("original");
    let old = source.lost().pop().expect("performances");
    let mut work = old.read().expect("original song");
    let place = folder.0.join("restart");
    let copy = Vault::open(&place).expect("recovery folder");
    let full = work.takes.pop().expect("older take");
    for _ in 2..count {
        let mut label = full.label.clone();
        label.id = Id::new();
        let other = copy.kept_take(label);
        fs::copy(&full.path, &other.path).expect("other take");
        work.takes.push(other);
    }
    let mut label = full.label;
    label.refused = Some(Refusal {
        reason: RefusalReason::TooLarge,
        checkpoint: None,
    });
    if passes {
        label.passes.push(OnePass {
            number: 0,
            length: Quarters::whole(4),
            milliseconds: 2_000,
            ran: 2_000,
            tracks: vec![],
            lost: None,
            is_whole: true,
            captured: None,
        });
    }
    let missing = copy.kept_take(label);
    let path = missing.path.clone();
    work.takes.push(missing);
    copy.keep(&work).expect("restart record");
    drop(copy);
    let room = Rehearsal::default();
    let mut studio = Studio::new(Project::default(), Box::new(room.clone()));
    studio.resume_latest(Vault::open(&place).expect("restart"));
    assert!(studio.problems().any(|why| why.contains("too large")));
    let mut desk = Desk::around(studio, room, SMALLEST);
    open(&mut desk);
    assert_eq!(waiting(&desk), count);
    (desk, full.path, path)
}

#[test]
fn capture_reads_the_refusal_once_per_press_even_when_already_on_screen() {
    let folder = Kept::new("already-shown");
    let (mut desk, _, _) = resume(&folder, 2, false);
    press(&mut desk, Key::End);
    let why = "The full take was too large to save. No earlier part was verified.";
    assert_eq!(reasons(&desk)[0].0, why);
    let _opening = desk.screen.take_announcements();
    for _ in 0..2 {
        press(&mut desk, Key::Enter);
        assert_eq!(focused(&desk).as_deref(), Some("Capture (take 2)"));
        assert_eq!(
            desk.screen.take_announcements(),
            [(why.to_owned(), LiveRegion::Polite)]
        );
        desk.screen.frame(0.0);
        assert_eq!(desk.screen.take_announcements(), Vec::new());
    }
}

#[test]
fn arriving_by_keyboard_shows_the_reason_before_capture() {
    let folder = Kept::new("offscreen");
    let (mut desk, _, _) = resume(&folder, 8, false);
    press(&mut desk, Key::End);
    for (name, key) in [
        ("Capture (take 8)", Key::Right),
        ("Discard (take 8)", Key::Home),
    ] {
        assert_eq!(focused(&desk).as_deref(), Some(name));
        let [_, top, _, height] = desk.get("Takes that wait").bounds;
        let [_, y, _, h] = desk
            .get("The full take was too large to save. No earlier part was verified.")
            .bounds;
        assert!(desk.get(name).bounds[1] >= top);
        assert!(y >= top && y + h <= top + height, "{top} {height} {y} {h}");
        press(&mut desk, key);
    }
    assert_eq!(focused(&desk).as_deref(), Some("Discard (take 1)"));
}

#[test]
fn a_missing_file_never_offers_passes_from_a_damaged_label() {
    let folder = Kept::new("no-phantom-passes");
    let (mut desk, _, _) = resume(&folder, 2, true);
    assert!(desk.find("Passes (take 2)").is_none());
    desk.click("Capture (take 2)");
    assert_eq!(reasons(&desk).len(), 1);
}

#[test]
fn discarding_the_refused_take_retires_only_its_problem() {
    let folder = Kept::new("only-refusal");
    let (mut desk, _, _) = resume(&folder, 2, false);
    desk.screen.state.studio.report("Other problem".into());
    desk.click("Discard (take 2)");
    assert_eq!(waiting(&desk), 1);
    let messages: Vec<_> = desk.screen.state.studio.problems().collect();
    assert_eq!(messages, ["Other problem"]);
    desk.screen.state.act(Command::Undo);
    desk.screen.frame(0.0);
    assert_eq!(waiting(&desk), 2);
    assert_eq!(reasons(&desk).len(), 1);
}

#[test]
fn discard_all_clears_a_refusal_from_a_capture_attempt() {
    let folder = Kept::new("all-refusal");
    let (mut desk, _, _) = resume(&folder, 2, false);
    desk.click("Capture (take 2)");
    assert!(desk.screen.state.studio.refused_capture().is_some());
    desk.click("Discard all");
    assert_eq!(waiting(&desk), 0);
    assert_eq!(desk.screen.state.studio.problem(), None);
}

#[test]
fn recovering_the_missing_file_clears_the_startup_refusal() {
    let folder = Kept::new("fixed-refusal");
    let (mut desk, original, missing) = resume(&folder, 2, false);
    fs::copy(original, missing).expect("returned take");
    desk.click("Capture (take 2)");
    assert_eq!(desk.screen.state.studio.undo_name(), Some("Capture"));
    assert_eq!(desk.screen.state.studio.problem(), None);
    command(&mut desk, 'z', false);
    assert_eq!(waiting(&desk), 2);
    assert!(
        desk.screen
            .state
            .studio
            .takes()
            .list
            .iter()
            .all(|take| take.refusal.is_none())
    );
    assert!(reasons(&desk).is_empty());
}

#[test]
fn returning_a_take_clears_the_saved_warning_even_after_undo() {
    let folder = Kept::new("returned-label");
    let (mut desk, original, missing) = resume(&folder, 2, false);
    let id = desk.screen.state.studio.takes().list[1].id;
    fs::copy(original, &missing).expect("returned take");
    desk.click("Capture (take 2)");
    assert_eq!(desk.screen.state.studio.undo_name(), Some("Capture"));
    command(&mut desk, 'z', false);
    assert!(desk.screen.state.studio.settle());
    desk.screen.state.studio.close();
    drop(desk);
    let vault = Vault::open(&folder.0.join("restart")).expect("vault");
    let work = vault.lost()[0].read().expect("newest recovery record");
    let kept = work
        .takes
        .iter()
        .find(|take| take.label.id == id)
        .expect("still available");
    assert!(kept.path.is_file());
    assert_eq!(kept.label.refused, None);
}

#[test]
fn a_returned_take_can_still_need_its_track() {
    let folder = Kept::new("returned-track");
    let (mut desk, original, missing) = resume(&folder, 2, false);
    fs::copy(original, missing).expect("returned take");
    desk.screen.state.act(Command::Edit(Edit::RemoveTrack(0)));
    desk.wait(480);
    desk.click("Capture (take 2)");
    let studio = &desk.screen.state.studio;
    let why = studio.refused_capture().expect("missing track");
    assert!(why.contains("removed"), "{why}");
    assert!(!studio.problems().any(|s| s.contains("too large")));
    assert_eq!(studio.takes().list[1].refusal, None);
    assert_eq!(reasons(&desk)[0].0, why);
}
