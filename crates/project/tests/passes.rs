//! A pass of a loop is kept as what it changes in the song, and is a whole song again
//! wherever somebody asks for it. `WebAssembly` has no files to try this on.
#![cfg(not(target_family = "wasm"))]

use std::{collections::HashMap, fs, io::ErrorKind, path::PathBuf};

use project::{
    Address, Clip, Control, Device, Id, Label, Note, Pass, Placement, Project, Settings, Step,
    Track, Vault, What,
};
use timing::Quarters;

/// A folder of its own, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!("passes-{name}-{}", std::process::id())))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

const fn q(beats: u32) -> Quarters {
    Quarters::whole(beats)
}

/// A clip of one bar that is all one key.
fn clip(name: &str, key: u8) -> Clip {
    let note = Note {
        length: q(1),
        key,
        ..Note::default()
    };
    Clip {
        name: name.into(),
        length: q(4),
        notes: vec![note],
        ..Clip::default()
    }
}

fn placed(clip: u32, at: u32, length: u32) -> Placement {
    Placement {
        clip,
        at: q(at),
        length: q(length),
        ..Placement::default()
    }
}

const fn step(at: u32, value: f64) -> Step {
    Step::new(q(at), value)
}

/// Drums for four bars, nothing on the bass, and a lane that stays where it is.
fn song() -> Project {
    let track = |name: &str, placements| Track {
        name: name.into(),
        placements,
        devices: vec![Device::new("drive", Settings::new())],
        ..Track::default()
    };
    let drums = track("Drums", vec![placed(0, 0, 16)]);
    let bass = track("Bass", vec![]);
    let turns = Address::new(bass.devices[0].id, What::OVERSAMPLING);
    Project {
        name: "Jam".into(),
        clips: vec![clip("Drums", 36), clip("Fill", 38)].into(),
        tracks: vec![drums, bass].into(),
        controls: vec![Control {
            name: "Oversampling".into(),
            turns,
            steps: vec![step(0, 0.0)],
            ..Control::default()
        }],
        ..Project::default()
    }
}

/// Somebody plays the bass in the second bar, and turns the drive there.
fn played(on: &Project, key: u8) -> model::Song {
    let mut take = on.clone();
    let new = u32::try_from(take.clips.len()).expect("a few");
    take.clips.push(clip("By hand", key));
    take.tracks[1].placements = vec![placed(new, 4, 4)];
    take.controls[0].steps = vec![step(0, 0.0), step(4, 1.0), step(8, 0.0)];
    let song = |project: &Project| project.song(48_000).expect("a song");
    song(&take).recovered_against(&song(on)).expect("the same")
}

/// What is on the bass, by where it begins and the key of its first note.
fn bass(song: &Project) -> Vec<(Quarters, Quarters, u8)> {
    let placed = song.tracks[1].placements.iter();
    let placed = placed.map(|p| (p.at, p.length, song.clips[p.clip as usize].notes[0].key));
    placed.collect()
}

fn lane(song: &Project) -> Vec<(Quarters, f64)> {
    let steps = song.controls[0].steps.iter();
    steps.map(|step| (step.at, step.value)).collect()
}

fn label(id: Id) -> Label {
    Label {
        id,
        played: 1_798_000_000_123,
        ran: None,
        length: q(4),
        milliseconds: 2_000,
        tracks: vec![],
        tapes: [].into(),
        borrowed: [].into(),
        lost: None,
        refused: None,
        captured: None,
        passes: vec![],
    }
}

#[test]
fn each_pass_is_a_whole_song_again() {
    let folder = Folder::new("whole");
    let vault = Vault::open(&folder.0).unwrap();
    let song = song();
    let passes = [(0, 40), (7, 41)];
    let passes =
        passes.map(|(number, key)| Pass::of(number, &song, &played(&song, key), &[].into()));
    let passes = passes.map(Result::unwrap);
    let id = Id::new();
    let (before, take) = passes[1].on(&song).unwrap();
    vault
        .keep_passes(id, &before, &take, (&song, &passes))
        .unwrap();
    let kept = vault.kept_take(label(id));
    assert_eq!(kept.read().unwrap(), (before, take));
    for (pass, key) in passes.iter().zip([40, 41]) {
        for (before, after) in
            [pass.on(&song), Ok(kept.read_pass(pass.number).unwrap())].map(Result::unwrap)
        {
            assert_eq!(before, song);
            assert_eq!(bass(&after), [(q(4), q(4), key)]);
            assert_eq!(lane(&after), [(q(0), 0.0), (q(4), 1.0), (q(8), 0.0)]);
            // Everything else is as it was.
            assert_eq!(after.tracks[0], song.tracks[0]);
            assert_eq!(after.clips.len(), 3);
            assert_eq!(after.clips[0], song.clips[0]);
        }
    }
    // The passes hold what they change, and not the drums.
    let text = fs::read_to_string(&kept.path).unwrap();
    let all: serde_json::Value = serde_json::from_str(&text).unwrap();
    let text = all["passes"].to_string();
    assert!(
        text.contains("placements") || text.contains("tracks"),
        "{text}"
    );
    assert!(!text.contains("Drums") && !text.contains("Fill"), "{text}");
    assert!(kept.read_pass(3).is_err(), "nobody has played this one");
}

/// Somebody has put a clip where the bass was played. The song that Undo leads back to is
/// neither the one from before the run nor the one from after that edit.
#[test]
fn a_pass_brings_what_it_was_played_over() {
    let folder = Folder::new("over");
    let vault = Vault::open(&folder.0).unwrap();
    let first = song();
    let pass = played(&first, 40);
    let mut later = first.clone();
    later.tracks[1].placements = vec![placed(1, 4, 4), placed(1, 12, 4)];
    later.tracks[0].placements = vec![placed(0, 0, 8)];
    let pass = Pass::of(2, &later, &pass, &HashMap::new()).unwrap();
    // The take itself can be another pass, which was not in the way.
    let id = Id::new();
    vault
        .keep_passes(id, &first, &first, (&later, std::slice::from_ref(&pass)))
        .unwrap();
    let kept = vault.kept_take(label(id));
    assert_eq!(kept.read().unwrap(), (first.clone(), first));
    for (before, after) in [pass.on(&later).unwrap(), kept.read_pass(2).unwrap()] {
        assert_eq!(bass(&before), [(q(12), q(4), 38)]);
        assert_eq!(bass(&after), [(q(4), q(4), 40), (q(12), q(4), 38)]);
        for song in [&before, &after] {
            assert_eq!(song.tracks[0], later.tracks[0]);
        }
    }
}

#[test]
fn a_pass_that_nobody_can_read_leaves_the_take_as_it_is() {
    let folder = Folder::new("damage");
    let vault = Vault::open(&folder.0).unwrap();
    let song = song();
    let pass = Pass::of(1, &song, &played(&song, 40), &[].into()).unwrap();
    let id = Id::new();
    let take = pass.on(&song).unwrap().1;
    vault
        .keep_passes(id, &song, &take, (&song, &[pass]))
        .unwrap();
    let kept = vault.kept_take(label(id));
    kept.read_pass(1).unwrap();
    let good = fs::read_to_string(&kept.path).unwrap();
    let clip = take.clips.last().unwrap().id;
    for (from, to) in [
        ("\"passes\":[".to_owned(), "\"passes\":[1,".to_owned()),
        // A clip that nobody has.
        (format!("\"clip\":\"{clip}\""), format!("\"clip\":\"{id}\"")),
    ] {
        // The take comes after them, and has the same clip.
        let (passes, take_itself) = good.split_once("\"take\":").expect("a take");
        assert!(passes.contains(&from), "{from}");
        let bad = format!("{}\"take\":{take_itself}", passes.replace(&from, &to));
        fs::write(&kept.path, bad).unwrap();
        assert_eq!(kept.read().unwrap(), (song.clone(), take.clone()));
        kept.read_pass(1).unwrap_err();
    }
}

/// The take is what matters. Its passes only come with it if they can.
#[test]
fn passes_that_cannot_be_kept_do_not_cost_the_take() {
    let folder = Folder::new("without");
    let vault = Vault::open(&folder.0).unwrap();
    let (song, id) = (song(), Id::new());
    let played = played(&song, 40);
    let pass = Pass::of(1, &song, &played, &[].into()).unwrap();
    let take = pass.on(&song).unwrap().1;
    vault.keep_take(id, &song, &take).unwrap();
    let kept = vault.kept_take(label(id));
    let by_itself = fs::read(&kept.path).unwrap();
    // It plays a clip that isn't there, so nobody can read it back.
    let mut broken = song.clone();
    broken.tracks[0].placements = vec![placed(99, 0, 4)];
    let room = by_itself.len() as u64;
    for (most, on, says) in [
        (room, &song, "too large"),
        (u64::MAX, &broken, "can't be read again"),
    ] {
        fs::remove_file(&kept.path).unwrap();
        let vault = Vault::open(&folder.0).unwrap().with_files_up_to(most);
        let passes = std::slice::from_ref(&pass);
        let why = vault.keep_passes(id, &song, &take, (on, passes)).unwrap();
        assert!(
            why.as_ref().is_some_and(|why| why.contains(says)),
            "{why:?}"
        );
        drop(vault);
        // Whoever comes next has what there is without them, and can capture it.
        assert_eq!(fs::read(&kept.path).unwrap(), by_itself);
        let (before, after) = kept.read().unwrap();
        assert_eq!(before, song);
        let captured = before.try_with_recorded(&played, &HashMap::new()).unwrap();
        assert_eq!(bass(&captured), [(q(4), q(4), 40)]);
        assert_eq!(bass(&after), [(q(4), q(4), 40)]);
        kept.read_pass(1).unwrap_err();
    }
    // If not even the take fits, that is what is wrong.
    let vault = vault.with_files_up_to(room - 1);
    let passes = [pass];
    let error = vault.keep_passes(id, &song, &take, (&song, &passes));
    assert_eq!(error.unwrap_err().kind(), ErrorKind::FileTooLarge);
}

/// Then it isn't the passes that are in the way, and they come along the next time.
#[test]
fn a_folder_that_takes_nothing_does_not_cost_the_passes() {
    let folder = Folder::new("folder");
    let vault = Vault::open(&folder.0).unwrap();
    let (song, id) = (song(), Id::new());
    let pass = Pass::of(1, &song, &played(&song, 40), &[].into()).unwrap();
    let take = pass.on(&song).unwrap().1;
    let kept = vault.kept_take(label(id));
    // Something else is where the file goes.
    fs::create_dir_all(kept.path.join("other")).unwrap();
    let passes = [pass];
    vault
        .keep_passes(id, &song, &take, (&song, &passes))
        .unwrap_err();
    fs::remove_dir_all(&kept.path).unwrap();
    let left_out = vault.keep_passes(id, &song, &take, (&song, &passes));
    assert_eq!(left_out.unwrap(), None);
    assert_eq!(bass(&kept.read_pass(1).unwrap().1), [(q(4), q(4), 40)]);
}

/// There can be hundreds of passes in an hour, each over the same two bars.
#[test]
fn a_pass_of_a_long_song_has_only_its_own_bars() {
    let mut song = song();
    song.tracks[0].placements = (0..500).map(|bar| placed(0, bar * 4, 4)).collect();
    let mut take = song.clone();
    take.tracks[0].placements[2] = placed(1, 8, 2);
    take.tracks[0].placements.insert(3, placed(0, 10, 2));
    let model = |project: &Project| project.song(48_000).expect("a song");
    let played = model(&take).recovered_against(&model(&song)).unwrap();
    let pass = Pass::of(1, &song, &played, &[].into()).unwrap();
    let after = pass.on(&song).unwrap().1;
    let line = |song: &Project| {
        let line = song.tracks[0].placements.iter();
        let line = line.map(|p| (p.clip, p.at, p.length));
        line.collect::<Vec<_>>()
    };
    let bar = |bar: u32| (0, q(bar * 4), q(4));
    let mut expected: Vec<_> = (0..2).map(bar).collect();
    expected.extend([(1, q(8), q(2)), (0, q(10), q(2))]);
    expected.extend((3..500).map(bar));
    assert_eq!(line(&after), expected);
    // Those of the other bars are still the same ones.
    let same = |bar: usize| song.tracks[0].placements[bar].id;
    let placements = &after.tracks[0].placements;
    assert_eq!((placements[0].id, placements[500].id), (same(0), same(499)));
    // One for the new clip, one for each of its notes and names, and two placements.
    assert!(pass.cost().unwrap() < 10, "{pass:?}");
}

/// Its tracks have other ids.
#[test]
fn a_pass_does_not_go_into_another_song() {
    let song = song();
    let pass = Pass::of(1, &song, &played(&song, 40), &[].into()).unwrap();
    let mut other = song.clone();
    other.tracks[1].id = Id::new();
    pass.on(&other).unwrap_err();
}

#[test]
fn a_recovered_loop_pass_keeps_the_ramp_before_and_after_the_turn() {
    let folder = Folder::new("line");
    let mut base = Project::from_text(include_str!("songs/4-line-parts.json")).unwrap();
    base.controls[0].steps = vec![Step::line(q(0), 0.0), Step::new(q(2), 1.0)];
    let song = base.song(48_000).unwrap();
    let end = Quarters::new(3, 2).unwrap();
    let looping = timing::Loop::new(Quarters::new(1, 2).unwrap(), end).unwrap();
    let mut playing = model::Performance::new(&song).in_loop(looping).unwrap();
    playing
        .turn(&song, 0, 0.9, Quarters::new(1577, 750).unwrap())
        .unwrap();
    let takes = playing.takes(&song, Quarters::new(5, 2).unwrap()).unwrap();
    assert_eq!(takes.len(), 2);
    let pass = Pass::of(1, &base, &takes[1].song, &HashMap::new()).unwrap();
    let (before, take) = pass.on(&base).unwrap();
    let id = Id::new();
    {
        let vault = Vault::open(&folder.0).unwrap();
        assert_eq!(
            vault
                .keep_passes(id, &before, &take, (&base, &[pass]))
                .unwrap(),
            None
        );
    }
    let vault = Vault::open(&folder.0).unwrap();
    let kept = vault.kept_take(label(id));
    for (was, recovered) in [kept.read().unwrap(), kept.read_pass(1).unwrap()] {
        assert_eq!(was, base);
        assert_eq!(recovered, take);
        let lane = &recovered.controls[0];
        assert_eq!(lane.steps.len(), 5);
        assert_eq!(lane.steps[0].source_line.as_ref().unwrap().length, q(2));
        assert_eq!(lane.steps[3].source_line.as_ref().unwrap().offset, end);
        assert_eq!(lane.value_at(q(1)), Some(0.5));
        assert_eq!(lane.value_at(Quarters::new(827, 750).unwrap()), Some(0.9));
        assert_eq!(lane.value_at(Quarters::new(7, 4).unwrap()), Some(0.875));
        recovered.song(48_000).expect("the recovered pass plays");
    }
}
