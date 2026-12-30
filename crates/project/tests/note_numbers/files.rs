//! The numbers are in the file, and in every other that has the same notes.

use super::*;

const LAST: u64 = 4_294_967_295;

/// A song with one clip, whose notes and cuts have these numbers. Nothing is none.
fn file(notes: &[Value], cuts: &[Value], highest: &Value) -> Value {
    let sound = "00000000000000aa";
    let with = |mut part: Value, name: &str, number: &Value| {
        if !number.is_null() {
            part[name] = number.clone();
        }
        part
    };
    let note = |(at, number)| {
        let note = json!({"at": at, "length": "1", "key": 60});
        with(note, "number", number)
    };
    let cut = |(at, number)| {
        let reading = json!({"sound": sound, "from": "0"});
        with(json!({"at": at, "reading": reading}), "number", number)
    };
    let beats = || (0..).map(|at: u32| at.to_string());
    let clip = json!({
        "id": "00000000000000c1", "name": "Riff", "length": "16",
        "notes": beats().zip(notes).map(note).collect::<Vec<_>>(),
        "sounds": beats().zip(cuts).map(cut).collect::<Vec<_>>(),
    });
    let clip = with(clip, "numbers", highest);
    json!({"format": "song", "version": 4, "clips": [clip],
        "sounds": [{"id": sound, "name": "Rain", "file": "Rain.wav", "hash": "ab",
            "rate": 48_000, "frames": 96_000, "channels": 2}]})
}

/// Nobody is told anything about numbers.
fn opened(file: &Value) -> Project {
    let opened = Project::read(&file.to_string()).expect("a song");
    assert_eq!(opened.mended, [""; 0]);
    opened.project
}

fn saved(song: &Project) -> Value {
    let text = song.to_text();
    assert_eq!(Project::from_text(&text).expect("a song").to_text(), text);
    serde_json::from_str(&text).expect("a file")
}

/// In the order of their beats.
fn of_notes(song: &Project) -> Vec<u32> {
    let mut all: Vec<_> = song.clips[0].notes.iter().collect();
    all.sort_by_key(|note| note.at);
    all.iter().map(|note| note.number).collect()
}

fn of_cuts(song: &Project) -> Vec<u32> {
    let mut all: Vec<_> = song.clips[0].sounds.iter().collect();
    all.sort_by_key(|cut| cut.at);
    all.iter().map(|cut| cut.number).collect()
}

#[test]
fn a_number_is_in_the_file_and_stays() {
    let written = file(&[json!(17), json!(5)], &[json!(23), json!(5)], &json!(null));
    let song = opened(&written);
    assert_eq!(
        (of_notes(&song), of_cuts(&song)),
        (vec![17, 5], vec![23, 5])
    );
    assert_eq!(song.clips[0].numbers, 23);
    let again = saved(&song);
    assert_eq!(again["clips"][0]["notes"][0]["number"], 17);
    assert_eq!(again["clips"][0]["sounds"][1]["number"], 5);
    assert_eq!(again["clips"][0].get("numbers"), None, "the cut says it");
    // Whatever comes next is new to both.
    let mut song = History::new(song);
    apply(&mut song, &add(0, note(6, 72)));
    assert_eq!(of_notes(song.now()), [17, 5, 24]);
}

#[test]
fn the_highest_number_is_written_once_nothing_has_it_any_more() {
    let remove = |song: &mut History, number: u32| {
        let edit = Edit::Notes {
            clip: 0,
            remove: vec![number],
            add: vec![],
        };
        apply(song, &edit);
    };
    let highest = |song: &History| saved(song.now())["clips"][0].get("numbers").cloned();
    let mut first = song();
    assert_eq!(highest(&first), None);
    remove(&mut first, 2);
    assert_eq!(highest(&first), None, "the third is still there");
    remove(&mut first, 3);
    assert_eq!(highest(&first), Some(json!(3)));
    let mut next = History::new(Project::from_text(&first.now().to_text()).expect("a song"));
    assert_eq!(next.now().clips[0].numbers, 3);
    apply(&mut next, &add(0, note(6, 72)));
    assert_eq!(of_notes(next.now()), [1, 4], "3 was another one");
    assert_eq!(highest(&next), None);
}

/// Notes and cuts go by the same rules, each list for itself. All of these open without a
/// word, because nothing is different that anybody has made.
#[test]
fn whatever_a_file_says_each_gets_a_number_of_its_own() {
    let many = || json!("many");
    let table: [(&[Value], Value, &[u32], u32); 15] = [
        (&[json!(null), json!(null)], json!(null), &[1, 2], 2),
        (&[json!(0), json!(4)], json!(null), &[5, 4], 5),
        // Two people have each added one to a copy.
        (&[json!(7), json!(7)], json!(null), &[7, 8], 8),
        (
            &[json!(7), json!(0), json!(7), json!(3)],
            json!(null),
            &[7, 8, 9, 3],
            9,
        ),
        // The highest is no lower than what is there.
        (&[json!(9), json!(2)], json!(3), &[9, 2], 9),
        (&[json!(9), json!(null)], json!(20), &[9, 21], 21),
        (&[json!(2)], many(), &[2], 2),
        // Those are no numbers.
        (&[many(), json!(4)], json!(null), &[5, 4], 5),
        (&[json!(-1), json!(1.5)], json!(null), &[1, 2], 2),
        (&[json!([3]), json!({"number": 3})], json!(null), &[1, 2], 2),
        (&[json!(LAST + 1), json!(u64::MAX)], json!(null), &[1, 2], 2),
        // Nothing could come after the last one.
        (&[json!(8), json!(LAST)], json!(null), &[1, 2], 2),
        (&[json!(8), json!(6)], json!(LAST), &[1, 2], 2),
        (
            &[json!(LAST), json!(LAST), json!(1)],
            json!(null),
            &[1, 2, 3],
            3,
        ),
        // One more has room here, and then it is as above.
        (&[json!(LAST - 1), json!(null)], json!(null), &[1, 2], 2),
    ];
    for (numbers, highest, expected, last) in table {
        let song = opened(&file(numbers, &[], &highest));
        assert_eq!(of_notes(&song), expected, "{numbers:?}");
        assert_eq!(song.clips[0].numbers, last, "{numbers:?}");
        let song = opened(&file(&[], numbers, &highest));
        assert_eq!(of_cuts(&song), expected, "{numbers:?}");
        assert_eq!(song.clips[0].numbers, last, "{numbers:?}");
        saved(&song);
    }
    let full = opened(&file(&[json!(LAST - 1)], &[], &json!(null)));
    assert_eq!(of_notes(&full), [4_294_967_294], "as it was");
}

/// It is still in the file, so its number is taken.
#[test]
fn a_sound_that_is_only_kept_keeps_its_number_too() {
    let mut written = file(&[json!(2)], &[json!(1), json!(8)], &json!(null));
    written["clips"][0]["sounds"][1]["at"] = json!("-3");
    let Opened { project, mended } = Project::read(&written.to_string()).expect("a song");
    assert_eq!(
        mended,
        ["a sound in Riff, which can't be played and is kept"]
    );
    let again: Value = serde_json::from_str(&project.to_text()).expect("a file");
    assert_eq!(again["clips"], written["clips"]);
    let mut song = History::new(project);
    apply(&mut song, &add(0, note(6, 72)));
    assert_eq!(of_notes(song.now()), [2, 9]);
}

/// A note that can't be played is left out, and nothing else gets its number.
#[test]
fn a_note_that_is_left_out_has_had_its_number() {
    let mut written = file(&[json!(8), json!(2)], &[], &json!(null));
    written["clips"][0]["notes"][0]["length"] = json!("-1");
    let opened = Project::read(&written.to_string()).expect("a song");
    assert_eq!(opened.mended.len(), 1, "{:?}", opened.mended);
    let song = opened.project;
    assert_eq!(of_notes(&song), [2]);
    assert_eq!(saved(&song)["clips"][0]["numbers"], 8);
}

/// The song as it was saved, the one that isn't yet, and the take that was played over
/// either of them are apart in a record, and the older takes are in files. Whoever is
/// second in one of them is first in another. `WebAssembly` has no files to try this on.
#[cfg(not(target_family = "wasm"))]
#[test]
fn a_note_has_the_same_number_in_every_file() {
    use project::{KeptTake, Label, Unsaved, Vault};

    let mut song = song();
    let before = song.now().clone();
    let edit = Edit::Notes {
        clip: 0,
        remove: vec![1],
        add: vec![note(1, 62), note(6, 72)],
    };
    apply(&mut song, &edit);
    let after = song.now().clone();
    let old = [(1, 60, q(0, 1)), (2, 64, q(2, 1)), (3, 67, q(4, 1))];
    let new = [
        (2, 64, q(2, 1)),
        (3, 67, q(4, 1)),
        (4, 62, q(1, 1)),
        (5, 72, q(6, 1)),
    ];
    assert_eq!(notes(&before.clips[0]), old);
    assert_eq!(notes(&after.clips[0]), new);
    let taken = |on: &Project| {
        let mut take = on.clone();
        take.clips.push(clip(Id::numbered(0x30), vec![note(0, 50)]));
        take
    };

    let folder = std::env::temp_dir().join(format!("same-numbers-{}", Id::new().get()));
    let vault = Vault::open(&folder).expect("a folder of its own");
    let label = |id: u64| Label {
        id: Id::numbered(id),
        played: 1_798_000_000_000,
        ran: None,
        length: q(4, 1),
        milliseconds: 2_000,
        tracks: vec![],
        tapes: [].into(),
        borrowed: [].into(),
        lost: None,
        refused: None,
        captured: None,
        passes: vec![],
    };
    let labels = [label(0x71), label(0x72)];
    for (label, on) in labels.iter().zip([&before, &after]) {
        vault
            .keep_take(label.id, on, &taken(on))
            .expect("there is room");
    }
    let unsaved = Unsaved {
        path: None,
        revision: None,
        project: after.clone(),
        before: Some(before.clone()),
        take: Some(taken(&after)),
        taken: None,
        takes: labels.map(|label| vault.kept_take(label)).to_vec(),
        sounds: [].into(),
        tapes: [].into(),
    };
    vault.keep(&unsaved).expect("there is room");
    drop(vault);

    let vault = Vault::open(&folder).expect("the same folder");
    let read = vault.lost().pop().expect("a record").read().expect("whole");
    assert_eq!(notes(&read.before.expect("a song").clips[0]), old);
    assert_eq!(notes(&read.project.clips[0]), new);
    assert_eq!(notes(&read.take.expect("a take").clips[0]), new);
    let songs = |take: &KeptTake| take.read().expect("a take");
    let [(on, take), (later, last)] = [songs(&read.takes[0]), songs(&read.takes[1])];
    for (song, expected) in [(on, &old[..]), (take, &old), (later, &new), (last, &new)] {
        assert_eq!(notes(&song.clips[0]), expected);
    }
    drop(vault);
    std::fs::remove_dir_all(&folder).expect("its own folder");
}
