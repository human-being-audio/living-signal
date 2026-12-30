//! The list of the takes that wait, under `Capture`.

mod coming;
mod lost;
mod passes;
mod refusals;

use std::{fs, path::PathBuf};

use desktop::jam;
use project::{Edit, Named, Project, Vault};
use rune::{Key, Mods};
use studio::{Command, Gesture, Rehearsal, Studio};

use crate::{Desk, Found, until};

/// The smallest that a window can be.
const SMALLEST: (f32, f32) = (1_064.0, 320.0);

/// Launch a scene, hear two seconds of it, and stop.
fn run(desk: &mut Desk, scene: usize) {
    desk.screen
        .state
        .act(Command::Perform(Gesture::LaunchScene(scene)));
    desk.wait(96_000);
    desk.click("Stop");
    desk.wait(48_000);
}

fn runs(count: usize, size: (f32, f32)) -> Desk {
    let mut desk = Desk::with(jam(), size);
    desk.wait(4_800);
    for scene in 0..count {
        run(&mut desk, scene % 2);
    }
    desk
}

/// As many as anybody could want, without hearing much of each.
fn many(count: usize, size: (f32, f32)) -> Desk {
    let room = Rehearsal::default();
    let mut studio = Studio::new(jam(), Box::new(room.clone()));
    let wait = |studio: &mut Studio, frames| {
        room.wait(frames);
        studio.look();
    };
    wait(&mut studio, 4_800);
    while studio.waiting_takes().count() < count {
        studio.act(Command::Perform(Gesture::LaunchScene(0)));
        wait(&mut studio, 9_600);
        studio.act(Command::Stop);
        wait(&mut studio, 9_600);
    }
    Desk::around(studio, room, size)
}

fn press(desk: &mut Desk, key: Key) {
    desk.key(key, Mods::default());
}

/// From the menu that is always there.
fn open(desk: &mut Desk) {
    desk.click("Project");
    desk.click("Takes");
}

fn command(desk: &mut Desk, letter: char, shift: bool) {
    let mods = Mods {
        cmd: true,
        shift,
        ..Mods::default()
    };
    desk.key(Key::Command(letter), mods);
}

/// The names of all rows, from top to bottom.
fn rows(desk: &Desk) -> Vec<String> {
    let mut rows: Vec<_> = desk.all();
    rows.retain(|(_, found)| found.role == "list-item");
    rows.sort_by(|(_, one), (_, other)| one.bounds[1].total_cmp(&other.bounds[1]));
    rows.into_iter().map(|(name, _)| name).collect()
}

fn focused(desk: &Desk) -> Option<String> {
    let mut all = desk.all().into_iter();
    all.find(|(_, found)| found.focused).map(|(name, _)| name)
}

fn waiting(desk: &Desk) -> usize {
    desk.screen.state.studio.waiting_takes().count()
}

const TRANSPORT: [&str; 15] = [
    "Stop",
    "Loop",
    "Metronome",
    "Tempo",
    "Time signature",
    "Latency 129 ms",
    "Show Launcher",
    "Show Arrangement",
    "Capture",
    "Undo",
    "Redo",
    "Edit",
    "Map",
    "Project",
    "Transport",
];

fn places(desk: &Desk) -> Vec<[f32; 4]> {
    let names = TRANSPORT.iter();
    names.map(|name| desk.get(name).bounds).collect()
}

/// Whoever never opens the list sees only that older takes wait.
#[test]
fn older_takes_are_told_of_where_capture_is_and_nothing_moves() {
    let mut desk = Desk::with(jam(), SMALLEST);
    desk.wait(4_800);
    let play = desk.get("Play").bounds;
    assert!(desk.find("Takes").is_none());
    let mut before = None;
    for older in 0..3 {
        desk.screen
            .state
            .act(Command::Perform(Gesture::LaunchScene(0)));
        desk.wait(96_000);
        let now = places(&desk);
        assert_eq!(*before.get_or_insert_with(|| now.clone()), now);
        assert_eq!(now[0], play, "Stop is where Play was");
        desk.click("Stop");
        desk.wait(48_000);
        assert_eq!(waiting(&desk), older + 1);
        let told = desk.find("Takes").map(|told| told.value);
        let expected = [None, Some("1 older".into()), Some("2 older".into())];
        assert_eq!(told, expected[older]);
        assert!(!desk.get("Capture").disabled);
    }
    // It is under Capture, as wide as that, and inside the strip.
    let ([x, y, width, height], told) = (desk.get("Capture").bounds, desk.get("Takes").bounds);
    assert_eq!([told[0], told[2]], [x, width]);
    assert!(
        told[1] >= y + height && told[1] + told[3] <= 50.0,
        "{told:?}"
    );
    // Capture still means the last run only.
    desk.click("Capture");
    assert_eq!(waiting(&desk), 2);
    assert!(desk.get("Capture").disabled);
    assert_eq!(desk.get("Takes").value, "2 older");
}

/// While somebody plays, `Capture` means that and not the last run.
#[test]
fn the_last_run_is_an_older_one_as_soon_as_the_next_is_played() {
    let mut desk = runs(1, SMALLEST);
    assert!(desk.find("Takes").is_none());
    desk.screen
        .state
        .act(Command::Perform(Gesture::LaunchScene(1)));
    desk.wait(96_000);
    assert_eq!(desk.get("Takes").value, "1 older");
    // It takes a moment until the new one is there. Nothing flickers meanwhile.
    desk.click("Stop");
    for _ in 0..100 {
        assert_eq!(desk.get("Takes").value, "1 older");
        desk.wait(480);
    }
    assert_eq!(waiting(&desk), 2);
}

#[test]
fn an_empty_list_says_so_and_nothing_else() {
    let mut desk = Desk::with(jam(), SMALLEST);
    open(&mut desk);
    desk.get("No takes");
    assert_eq!(rows(&desk).len(), 0);
    assert!(desk.find("Discard all").is_none());
    assert_eq!(desk.get("Takes").value, "");
    press(&mut desk, Key::Escape);
    assert!(desk.find("No takes").is_none() && desk.find("Takes").is_none());
}

struct Kept(PathBuf);

impl Kept {
    fn new(name: &str) -> Self {
        let name = format!("window-takes-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _none_yet = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("a folder");
        Self(folder)
    }

    fn desk(&self, song: Project, size: (f32, f32)) -> Desk {
        let room = Rehearsal::default();
        let mut studio = Studio::new(song, Box::new(room.clone()));
        studio.keep_in(Vault::open(&self.0).expect("a recovery folder"));
        Desk::around(studio, room, size)
    }

    /// How large all files with this ending are.
    fn bytes(&self, ending: &str) -> u64 {
        let files = fs::read_dir(&self.0).expect("the folder").flatten();
        let files = files.filter(|file| file.path().extension().is_some_and(|its| its == ending));
        files
            .filter_map(|file| Some(file.metadata().ok()?.len()))
            .sum()
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let _it_stays = fs::remove_dir_all(&self.0);
    }
}

/// Written here by hand, to have something to compare with.
fn kilobytes(bytes: u64) -> String {
    assert!(bytes > 0 && bytes < 900_000, "{bytes}");
    format!("{} KB", bytes.div_ceil(1_000))
}

/// Two and a half seconds, and four and a half. A scene that is launched replaces the rest
/// of the Arrangement, which is almost three minutes, but nobody has played that.
#[test]
fn each_take_says_when_how_long_who_and_how_large() {
    let folder = Kept::new("about");
    let mut desk = folder.desk(jam(), (1_400.0, 700.0));
    desk.wait(4_800);
    let clock = || {
        let now = std::time::SystemTime::now();
        let since = now.duration_since(std::time::UNIX_EPOCH).expect("later");
        let at = rune::LocalTime::at(since.as_millis().try_into().expect("soon enough"));
        format!("{:02}:{:02}", at.hour, at.minute)
    };
    let before = clock();
    for frames in [120_000, 216_000] {
        let launch = Command::Perform(Gesture::LaunchScene(1));
        desk.screen.state.act(launch);
        desk.wait(frames);
        desk.click("Stop");
        desk.wait(48_000);
    }
    let after = clock();
    desk.click("Takes");
    // Somebody else writes the older one, and the list asks again before long.
    until(&mut desk, |desk| {
        folder.bytes("take") > 0 && desk.get("Take 2").description.ends_with(" KB")
    });
    let size = kilobytes(folder.bytes("take"));
    let told = desk.get("Take 2").description;
    let parts: Vec<_> = told.split(" · ").collect();
    let [when, ran, tracks, bytes] = parts[..] else {
        panic!("{told}");
    };
    assert!([&*before, &*after].contains(&when), "{when}");
    assert_eq!((ran, tracks, bytes), ("0:02", "Drums, Bass", &*size));
    // The newest is in the record of the song itself, so its size isn't known.
    let newest = desk.get("Take 1").description;
    assert!(newest.ends_with(" · 0:04 · Drums, Bass"), "{newest}");
    // All of that can be seen, and whoever is on a button hears it.
    for part in [when, ran, tracks, bytes, "0:04"] {
        assert!(desk.find(part).is_some(), "{part}");
    }
    for name in ["Capture (take 2)", "Discard (take 2)"] {
        assert_eq!(desk.get(name).description, told);
    }
    desk.get(&format!("{size} on disk"));
    desk.get("Discarded takes stay for Undo until the song is closed");
}

/// The program was gone right after a Capture, and nobody knows how long the run was. How
/// much of the song it changes is something else, so nothing stands there.
#[test]
fn a_take_that_does_not_know_how_long_it_was_says_nothing_about_that() {
    let folder = Kept::new("unknown");
    let mut desk = folder.desk(jam(), SMALLEST);
    desk.wait(4_800);
    run(&mut desk, 1);
    until(&mut desk, |_| folder.bytes("kept") > 0);
    drop(desk);
    let vault = Vault::open(&folder.0).expect("a recovery folder");
    let lost = vault.lost().pop().expect("a record");
    let mut work = lost.read().expect("a good one");
    work.taken.as_mut().expect("the take").ran = None;
    let room = Rehearsal::default();
    let mut studio = Studio::new(Project::default(), Box::new(room.clone()));
    studio.recover(work).expect("fresh studio");
    let mut desk = Desk::around(studio, room, SMALLEST);
    open(&mut desk);
    let told = desk.get("Take 1").description;
    let parts: Vec<_> = told.split(" · ").collect();
    assert!(parts.len() == 2 && parts[1] == "Drums, Bass", "{told}");
}

/// The files of a take come and go without any news from the studio.
#[test]
fn an_open_list_asks_the_disk_again() {
    let folder = Kept::new("again");
    let mut desk = folder.desk(jam(), SMALLEST);
    desk.wait(4_800);
    run(&mut desk, 0);
    run(&mut desk, 1);
    desk.click("Takes");
    let says = |desk: &Desk, size: &str| desk.find(&format!("{size} on disk")).is_some();
    until(&mut desk, |desk| {
        folder.bytes("take") > 0 && says(desk, &kilobytes(folder.bytes("take")))
    });
    let news = desk.screen.state.studio.news();
    let before = folder.bytes("take");
    let files = fs::read_dir(&folder.0).expect("the folder").flatten();
    let mut files = files.map(|file| file.path());
    let file = files.find(|file| file.extension().is_some_and(|its| its == "take"));
    // Windows requires write access to change the end of a file.
    let file = fs::File::options()
        .write(true)
        .open(file.expect("one"))
        .expect("a writable take");
    let size = before + 50_000;
    file.set_len(size).expect("it grows");
    drop(file);
    assert_eq!(folder.bytes("take"), size);
    for _ in 0..12 {
        desk.wait(480);
    }
    assert_eq!(desk.screen.state.studio.news(), news, "nobody told it");
    assert!(says(&desk, &kilobytes(size)));
}

#[test]
fn one_is_captured_and_the_others_stay() {
    let mut desk = runs(3, SMALLEST);
    desk.click("Takes");
    assert_eq!(rows(&desk), ["Take 1", "Take 2", "Take 3"]);
    let ids: Vec<_> = desk.screen.state.studio.waiting_takes().collect();
    desk.click("Capture (take 2)");
    let left: Vec<_> = desk.screen.state.studio.waiting_takes().collect();
    assert_eq!(left, [ids[0], ids[2]]);
    assert_eq!(rows(&desk), ["Take 1", "Take 2"]);
    let studio = &desk.screen.state.studio;
    assert_eq!(studio.undo_name(), Some("Capture"));
    assert!(
        studio
            .project()
            .tracks
            .iter()
            .any(|t| !t.placements.is_empty())
    );
}

#[test]
fn discarded_takes_come_back_with_undo() {
    let mut desk = runs(3, SMALLEST);
    desk.click("Takes");
    let ids: Vec<_> = desk.screen.state.studio.waiting_takes().collect();
    desk.click("Discard (take 1)");
    let left: Vec<_> = desk.screen.state.studio.waiting_takes().collect();
    assert_eq!(left, ids[1..]);
    assert!(desk.get("Capture").disabled, "the last run is gone");
    desk.click("Discard all");
    assert_eq!(waiting(&desk), 0);
    desk.get("No takes");
    command(&mut desk, 'z', false);
    assert_eq!(rows(&desk).len(), 2);
    command(&mut desk, 'z', false);
    let all: Vec<_> = desk.screen.state.studio.waiting_takes().collect();
    assert_eq!(all, ids);
    assert_eq!(rows(&desk).len(), 3);
}

#[test]
fn the_keyboard_goes_through_the_list_and_back() {
    let mut desk = runs(3, SMALLEST);
    for _ in 0..40 {
        if focused(&desk).as_deref() == Some("Takes") {
            break;
        }
        press(&mut desk, Key::Tab);
    }
    assert_eq!(focused(&desk).as_deref(), Some("Takes"));
    press(&mut desk, Key::Enter);
    let mut on = |key: Key, name: &str| {
        press(&mut desk, key.clone());
        assert_eq!(focused(&desk).as_deref(), Some(name), "{key:?}");
    };
    on(Key::Up, "Capture (take 1)");
    on(Key::Down, "Capture (take 2)");
    on(Key::Right, "Discard (take 2)");
    on(Key::Right, "Discard (take 2)");
    on(Key::Down, "Discard (take 3)");
    on(Key::Down, "Discard (take 3)");
    on(Key::Home, "Discard (take 1)");
    on(Key::End, "Discard (take 3)");
    on(Key::Left, "Capture (take 3)");
    // The whole list is one stop.
    on(Key::Tab, "Discard all");
    press(&mut desk, Key::Escape);
    assert_eq!(rows(&desk).len(), 0);
    assert_eq!(focused(&desk).as_deref(), Some("Takes"));
}

/// Whoever goes through them one after the other never has to look for the place again.
#[test]
fn focus_goes_to_the_next_when_a_take_goes() {
    let mut desk = runs(3, SMALLEST);
    open(&mut desk);
    let ids: Vec<_> = desk.screen.state.studio.waiting_takes().collect();
    let mut on = |key: Key, name: &str, left: &[usize]| {
        press(&mut desk, key);
        assert_eq!(focused(&desk).as_deref(), Some(name));
        let left: Vec<_> = left.iter().map(|&i| ids[i]).collect();
        let now: Vec<_> = desk.screen.state.studio.waiting_takes().collect();
        assert_eq!(now, left);
    };
    on(Key::Right, "Discard (take 1)", &[0, 1, 2]);
    on(Key::Down, "Discard (take 2)", &[0, 1, 2]);
    on(Key::Enter, "Discard (take 2)", &[0, 2]);
    on(Key::Enter, "Discard (take 1)", &[0]);
    on(Key::Left, "Capture (take 1)", &[0]);
    on(Key::Enter, "Takes", &[]);
    // The same for all of them at once.
    let mut desk = runs(2, SMALLEST);
    open(&mut desk);
    while focused(&desk).as_deref() != Some("Discard all") {
        press(&mut desk, Key::Tab);
    }
    press(&mut desk, Key::Enter);
    assert_eq!(rows(&desk).len(), 0);
    assert_eq!(focused(&desk).as_deref(), Some("Takes"));
}

/// Redo takes one away as well, and it can be the one that somebody is on.
#[test]
fn focus_goes_to_the_next_when_redo_takes_one_away() {
    let mut desk = runs(3, SMALLEST);
    open(&mut desk);
    press(&mut desk, Key::Down);
    press(&mut desk, Key::Right);
    press(&mut desk, Key::Enter);
    command(&mut desk, 'z', false);
    assert_eq!(focused(&desk).as_deref(), Some("Discard (take 3)"));
    press(&mut desk, Key::Up);
    assert_eq!(focused(&desk).as_deref(), Some("Discard (take 2)"));
    command(&mut desk, 'z', true);
    desk.wait(480);
    assert_eq!(rows(&desk).len(), 2);
    assert_eq!(focused(&desk).as_deref(), Some("Discard (take 2)"));
}

/// What the rows say about a Capture that didn't work.
fn reasons(desk: &Desk) -> Vec<(String, Found)> {
    let first = desk.get("Take 1").bounds[1];
    let mut all = desk.all();
    all.retain(|(_, on)| on.role == "status" && on.bounds[1] > first);
    all
}

/// The song has no such track any more, and says so in the row that was asked for.
#[test]
fn a_take_that_no_longer_fits_says_why_in_its_row() {
    let mut desk = runs(2, SMALLEST);
    desk.screen.state.act(Command::Edit(Edit::RemoveTrack(0)));
    desk.wait(480);
    desk.click("Takes");
    assert!(reasons(&desk).is_empty());
    desk.click("Capture (take 1)");
    let why = desk.screen.state.studio.refused_capture();
    let why = why.expect("it can't be without its track").to_owned();
    let said = reasons(&desk);
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].0, why);
    assert!(said[0].1.bounds[1] < desk.get("Take 2").bounds[1]);
    assert_eq!(rows(&desk).len(), 2, "both are still there");
    assert_eq!(waiting(&desk), 2);
    // The other one says it in its own row.
    desk.click("Capture (take 2)");
    let said = reasons(&desk);
    assert_eq!(said.len(), 1);
    assert!(said[0].1.bounds[1] > desk.get("Take 2").bounds[1]);
    // Discarding the one beside it says nothing about it, also once that is back.
    desk.click("Discard (take 1)");
    assert_eq!((rows(&desk).len(), reasons(&desk).len()), (1, 1));
    command(&mut desk, 'z', false);
    let said = reasons(&desk);
    assert_eq!(said.len(), 1);
    assert!(said[0].1.bounds[1] > desk.get("Take 2").bounds[1]);
    // It goes with the problem.
    desk.screen.state.act(Command::Dismiss);
    desk.wait(480);
    assert!(reasons(&desk).is_empty());
    // The `Capture` in the transport says so where it always did.
    desk.click("Capture");
    assert!(desk.screen.state.studio.refused_capture().is_some());
    // Undo leads to a song that it fits.
    command(&mut desk, 'z', false);
    desk.click("Capture (take 2)");
    assert_eq!(rows(&desk), ["Take 1"]);
    assert!(reasons(&desk).is_empty());
}

/// Nothing is asked of whoever plays: Space, scenes and `Capture` do what they always do.
#[test]
fn the_song_plays_on_under_an_open_list() {
    let mut desk = runs(2, SMALLEST);
    open(&mut desk);
    desk.letter(" ");
    assert!(desk.screen.state.studio.is_playing());
    let before = places(&desk);
    assert_eq!(rows(&desk).len(), 2);
    desk.letter("2");
    desk.wait(192_000);
    assert_eq!(places(&desk), before);
    desk.click("Capture");
    desk.wait(480);
    let studio = &desk.screen.state.studio;
    assert!(studio.is_playing());
    assert!(
        studio
            .project()
            .tracks
            .iter()
            .any(|t| !t.placements.is_empty())
    );
    assert_eq!(rows(&desk).len(), 2, "that was the run that goes on");
    desk.click("Discard (take 2)");
    assert_eq!(rows(&desk).len(), 1);
    assert!(desk.screen.state.studio.is_playing());
    // It is one more as soon as it ends.
    desk.letter("1");
    desk.wait(192_000);
    desk.letter(" ");
    desk.wait(48_000);
    assert_eq!(rows(&desk).len(), waiting(&desk));
}

#[test]
fn two_hundred_takes_with_long_names_stay_inside_the_smallest_window() {
    let mut desk = many(203, SMALLEST);
    let long = "The quite long name of a track that somebody sang the second voice on";
    let count = desk.screen.state.studio.project().tracks.len();
    for track in 0..count {
        let edit = Edit::Name {
            what: Named::Track(track),
            name: format!("{long} {track}"),
        };
        desk.screen.state.act(Command::Edit(edit));
    }
    desk.wait(480);
    assert_eq!(desk.get("Takes").value, "202 older");
    open(&mut desk);
    assert_eq!(rows(&desk).len(), 200);
    desk.get("3 more");
    assert!(
        desk.get("Take 1")
            .description
            .contains(&format!("{long} 0"))
    );
    let inside = |desk: &Desk, name: &str| {
        let [x, y, width, height] = desk.get(name).bounds;
        assert!(x >= 0.0 && x + width <= SMALLEST.0, "{name} at {x}");
        assert!(y >= 50.0 && y + height <= SMALLEST.1, "{name} at {y}");
    };
    for name in ["Capture (take 1)", "Discard (take 1)", "Discard all"] {
        inside(&desk, name);
    }
    // The last one that is shown can be reached, and seen once it is.
    press(&mut desk, Key::End);
    assert_eq!(focused(&desk).as_deref(), Some("Capture (take 200)"));
    desk.wait(480);
    inside(&desk, "Capture (take 200)");
    // Several can be seen at once.
    let shown = rows(&desk).into_iter().filter(|name| {
        let [_, y, _, height] = desk.get(name).bounds;
        y >= 80.0 && y + height <= 290.0
    });
    assert!(shown.count() >= 4);
    desk.click("Discard all");
    assert_eq!(waiting(&desk), 0);
}

/// A list that ended with a whole row would look as if that were all.
#[test]
fn a_row_is_cut_in_half_when_there_are_more() {
    for height in [320.0, 333.0, 347.0, 400.0, 700.0, 1_000.0] {
        let mut desk = many(16, (SMALLEST.0, height));
        open(&mut desk);
        let [_, y, _, tall] = desk.get("Takes that wait").bounds;
        let end = y + tall;
        assert!(end + 30.0 <= height, "{height}: there is room for the rest");
        let is_cut = rows(&desk).iter().any(|row| {
            let [_, y, _, tall] = desk.get(row).bounds;
            (y + 8.0..=y + tall - 8.0).contains(&end)
        });
        assert!(is_cut, "{height}: it ends at {end}");
    }
}

#[test]
fn every_button_of_the_list_has_a_name_of_its_own() {
    let mut desk = runs(3, (1_400.0, 700.0));
    desk.click("Takes");
    let mut buttons = desk.all();
    buttons.retain(|(_, on)| on.role == "button");
    let mut names: Vec<_> = buttons.iter().map(|(name, _)| name.clone()).collect();
    names.sort_unstable();
    let count = names.len();
    names.dedup();
    assert_eq!(names.len(), count);
    for (name, found) in buttons {
        // The strip has no room for a larger one. The Project menu has the same.
        let least = if name == "Takes" { 12.0 } else { 24.0 };
        assert!(found.bounds[3] >= least, "{name} is too small to hit");
    }
    desk.click("Takes");
    assert_eq!(rows(&desk).len(), 0);
    desk.click("Project");
    let item = desk
        .all()
        .into_iter()
        .find(|(name, found)| name == "Takes" && found.role == "menu-item");
    assert!(item.expect("it is there").1.bounds[3] >= 24.0);
}

/// Only one thing opens under the transport at a time.
#[test]
fn the_list_and_the_latencies_make_way_for_each_other() {
    let mut desk = runs(2, SMALLEST);
    desk.click("Takes");
    desk.click("Latency 129 ms");
    assert!(rows(&desk).iter().all(|name| !name.starts_with("Take ")));
    desk.click("Takes");
    assert_eq!(rows(&desk).len(), 2);
    assert!(desk.find("Buffer size and latency").is_none());
}

#[test]
fn a_refusal_is_visible_and_spoken_before_and_after_capture() {
    let folder = Kept::new("refused-earlier");
    let mut desk = folder.desk(jam(), SMALLEST);
    desk.wait(4_800);
    run(&mut desk, 1);
    run(&mut desk, 0);
    assert!(desk.screen.state.studio.settle());
    drop(desk);
    let vault = Vault::open(&folder.0).unwrap();
    let lost = vault.lost().pop().unwrap();
    let mut work = lost.read().unwrap();
    let old = &mut work.takes[0];
    old.path = folder.0.join("never-written.take");
    old.label.refused = Some(project::Refusal {
        reason: project::RefusalReason::TooLarge,
        checkpoint: Some(project::VerifiedTake::Earlier(project::Taken {
            id: project::Id::new(),
            played: old.label.played,
            ran: Some(1_234),
        })),
    });
    let room = Rehearsal::default();
    let mut studio = Studio::new(Project::default(), Box::new(room.clone()));
    studio.recover(work).unwrap();
    let mut desk = Desk::around(studio, room, SMALLEST);
    open(&mut desk);
    let why = "The full take was too large to save. The first 1.234 s were verified in a separate recovery copy.";
    for pressed in [false, true] {
        if pressed {
            desk.click("Capture (take 2)");
            assert_eq!(desk.screen.state.studio.refused_capture(), Some(why));
        }
        assert_eq!(waiting(&desk), 2);
        assert!(!desk.get("Take 1").description.contains("too large"));
        for name in ["Take 2", "Capture (take 2)", "Discard (take 2)"] {
            assert!(desk.get(name).description.ends_with(why), "{name}");
        }
        let rows = reasons(&desk);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].0, why);
        let [left, top, width, height] = rows[0].1.bounds;
        assert!(top > desk.get("Take 2").bounds[1] && height > 0.0);
        assert!(left >= 0.0 && left + width <= SMALLEST.0);
    }
}
