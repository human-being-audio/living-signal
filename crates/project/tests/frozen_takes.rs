//! Recovery records with takes that were never captured, as the program wrote them.
//! `frozen.rs` says what these files are for.
//! `WebAssembly` has no files to try this on.
#![cfg(not(target_family = "wasm"))]

use std::{collections::HashMap, fs, path::PathBuf};

use project::{Exact, Id, Label, LostSound, Project, Recorded, Sound, Taken, Unsaved, Vault};
use serde_json::Value;
use timing::Quarters;

const TAKE: &str = include_str!("songs/4-take.kept");
const TAKES: &str = include_str!("songs/4-takes.kept");
const SECOND: &str = include_str!("songs/4-takes-2.take");
const THIRD: &str = include_str!("songs/4-takes-3.take");

/// A folder of its own with a record in it, removed afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str, record: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("frozen-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).expect("a folder");
        fs::write(folder.join("0123456789abcdef.kept"), record).expect("a file");
        Self(folder)
    }

    /// What a program that starts now finds there.
    fn read(&self) -> Unsaved {
        let vault = Vault::open(&self.0).expect("the folder");
        let lost = vault.lost();
        assert_eq!(lost.len(), 1);
        lost[0].read().expect("it can be read")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).expect("its own folder");
    }
}

fn json(text: &str) -> Value {
    serde_json::from_str(text).expect("a file that the program wrote")
}

/// A song from the program is the one in a file, to the last field.
#[track_caller]
fn assert_same(song: Option<&Project>, file: &Value) {
    let song = song.map(|song| json(&song.to_text()));
    assert_eq!(song.as_ref(), Some(file));
}

/// As the program takes it up again: on the song that it was played on.
fn again(song: &Project, take: &Project) -> model::Song {
    let original = song.song(48_000).expect("it can be played");
    let take = take.song(48_000).expect("it can be played");
    take.recovered_against(&original).expect("the same tracks")
}

/// Where the clips of a track are, as `name at+length from offset`.
fn placed(song: &Project, track: usize) -> Vec<String> {
    let placements = song.tracks[track].placements.iter();
    placements
        .map(|placed| {
            let name = &song.clips[placed.clip as usize].name;
            let [at, length, offset] =
                [placed.at, placed.length, placed.offset].map(Quarters::ratio);
            let beats = |(over, under)| {
                if under == 1 {
                    format!("{over}")
                } else {
                    format!("{over}/{under}")
                }
            };
            format!(
                "{name} {}+{} from {}",
                beats(at),
                beats(length),
                beats(offset)
            )
        })
        .collect()
}

#[test]
fn a_take_that_was_never_captured_is_still_there() {
    let folder = Folder::new("take", TAKE);
    let (read, file) = (folder.read(), json(TAKE));
    assert_same(Some(&read.project), &file["project"]);
    assert_same(read.take.as_ref(), &file["take"]);
    assert_eq!(file["project"], json(include_str!("songs/4-all.json")));
    let taken = Taken {
        id: Id::numbered(0x7a4e_0000_0000_0001),
        played: 1_798_300_800_123,
        ran: None,
    };
    assert_eq!(read.taken, Some(taken));
    assert_eq!((read.before, read.takes.len()), (None, 0));
    assert_eq!(read.path, Some("/songs/Everything.song".into()));
    let one = (0x7a_0000_0000_0001, "/somewhere/one.tape".into());
    assert_eq!(read.tapes, [one].into());
    let sounds: Vec<_> = read
        .sounds
        .values()
        .filter_map(|path| path.to_str())
        .collect();
    let names = ["Sand", "Tape", "Glass", "Level"].map(|name| format!("/somewhere/{name}.wav"));
    assert_eq!(sounds, names);
}

/// In the take, somebody sang into "Takes" from beat 2 to 5, launched the scenes "Drop" and
/// "Break", and played key 61 on "Keys". The recording is one file by now, and its first
/// frame was heard on frame −48,000 of the song.
#[test]
fn a_take_that_was_never_captured_can_be_captured() {
    let folder = Folder::new("capturing", TAKE);
    let read = folder.read();
    let take = again(&read.project, &read.take.expect("the take"));
    let sung = Sound {
        id: Id::numbered(7),
        ..Sound::new(
            std::path::Path::new("Sung"),
            "0f".repeat(32),
            (48_000, 960_000, 1),
        )
    };
    let recorded = Recorded {
        sound: sung,
        first: -48_000,
    };
    let recorded = HashMap::from([(0x7a_0000_0000_0001, recorded)]);
    let captured = read.project.try_with_recorded(&take, &recorded);
    let captured = captured.expect("nothing has changed since");

    assert_eq!(placed(&captured, 0)[0], "Take 1 0+8 from 0");
    let clip = &captured.clips[captured.tracks[0].placements[0].clip as usize];
    let sung = captured.sounds.last().expect("the recording");
    assert_eq!((sung.id, &*sung.name), (Id::numbered(7), "Sung"));
    let cuts: Vec<_> = clip
        .sounds
        .iter()
        .map(|cut| (cut.reading.sound, cut.reading.from))
        .collect();
    assert_eq!(cuts, [(sung.id, Exact::whole(48_000))]);

    let keys = placed(&captured, 4);
    assert!(keys.contains(&"Take 2 4+4 from 0".into()), "{keys:?}");
    let played = captured.clips.last().expect("the notes");
    let by_hand: Vec<_> = played.notes.iter().filter(|note| note.key == 61).collect();
    let [note] = by_hand[..] else {
        panic!("one note was played by hand")
    };
    assert_eq!(
        (note.at.ratio(), note.length.ratio()),
        ((5_879, 4_000), (18, 25))
    );
    // The clip that "Drop" has for "Cuts", from where the scene landed.
    assert!(placed(&captured, 1).contains(&"Backwards 4+5 from 0".into()));
}

/// A record names older takes, which have files of their own. The newest is in
/// the record. Since it was played somebody has moved a clip under it, so there is also the
/// song from before that.
#[test]
fn the_takes_before_it_are_still_there() {
    let folder = Folder::new("takes", TAKES);
    let [second, third] = [2, 3].map(|take| Id::numbered(0x7a4e_0000_0000_0000 + take));
    for (id, text) in [(second, SECOND), (third, THIRD)] {
        fs::write(folder.0.join(format!("{id}.take")), text).expect("a file");
    }
    let (read, file) = (folder.read(), json(TAKES));
    assert_same(Some(&read.project), &file["project"]);
    assert_same(read.take.as_ref(), &file["take"]);
    assert_same(read.before.as_ref(), &file["before"]);
    // It fits the song that it was played on.
    let (before, take) = (read.before.expect("a song"), read.take.expect("a take"));
    let played = again(&before, &take);
    let captured = before.try_with_recorded(&played, &HashMap::new());
    assert!(captured.is_ok(), "{captured:?}");
    assert_eq!(read.path, None);
    assert_eq!(
        read.taken.map(|taken| taken.played),
        Some(1_798_300_700_456)
    );

    let track = |id: u64, name: &str| (Id::numbered(0x7100_0000_0000_0000 + id), name.to_owned());
    let labels = [
        Label {
            id: second,
            played: 1_798_299_880_000,
            ran: None,
            length: Quarters::whole(16),
            milliseconds: 8_000,
            tracks: vec![track(2, "Cuts"), track(3, "Drums"), track(4, "Bass")],
            tapes: [].into(),
            borrowed: [].into(),
            lost: None,
            refused: None,
            captured: None,
            passes: vec![],
        },
        Label {
            id: third,
            played: 1_798_299_820_000,
            ran: None,
            length: Quarters::whole(8),
            milliseconds: 4_000,
            tracks: vec![track(2, "Cuts")],
            tapes: [Id::numbered(0x7a_0000_0000_0002)].into(),
            borrowed: [].into(),
            lost: Some(LostSound {
                places: 2,
                microseconds: 30_000,
                at: Quarters::from_ratio(5, 2).expect("a place"),
                is_all: true,
            }),
            refused: None,
            captured: None,
            passes: vec![],
        },
    ];
    let named: Vec<_> = read.takes.iter().map(|take| take.label.clone()).collect();
    assert_eq!(named, labels);
    for (take, text) in read.takes.iter().zip([SECOND, THIRD]) {
        let (before, after) = take.read().expect("it can be read");
        assert_same(Some(&before), &json(text)["before"]);
        assert_same(Some(&after), &json(text)["take"]);
        again(&before, &after);
    }
}

/// How much of a take was lost is a remark. The take is worth more than that.
#[test]
fn a_take_stays_if_what_it_has_lost_cannot_be_read() {
    let whole = Folder::new("remark", TAKES).read();
    let (from, to) = (r#""microseconds":30000"#, r#""microseconds":-1"#);
    assert_eq!(TAKES.matches(from).count(), 1);
    let read = Folder::new("remark", &TAKES.replace(from, to)).read();
    let mut expected: Vec<_> = whole.takes.iter().map(|take| take.label.clone()).collect();
    assert!(expected.last().expect("a take").lost.is_some());
    expected.last_mut().expect("a take").lost = None;
    let named: Vec<_> = read.takes.iter().map(|take| take.label.clone()).collect();
    assert_eq!(named, expected);
}
