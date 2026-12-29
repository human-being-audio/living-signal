//! Songs that somebody has damaged, merged, or written with a newer program. All of them
//! open, and say what is wrong with them.

#[path = "mending/merging.rs"]
mod merging;

use std::{collections::BTreeSet, path::Path};

use project::{
    Cut, Device, Does, Edit, Exact, OpenError, Opened, Project, Reading, Settings, Slot, Sound,
};
use serde_json::{Map, Value, json};
use timing::Quarters;
use touch::{Tuning, Velocity};

const EVERYTHING: &str = include_str!("songs/4-everything.json");

/// A song with everything in it, as it is written now.
fn written() -> Value {
    let mut song = Project::from_text(EVERYTHING).expect("it opens");
    let kick = song
        .clips
        .iter()
        .position(|clip| clip.name == "Kick")
        .expect("it is there");
    let note = &mut song.clips[kick].notes[0];
    note.velocity = Velocity::from_7_bits(33);
    note.release = Velocity::from_7_bits(44);
    note.tuning = Tuning::new(1 << 23);
    note.press_order = std::num::NonZeroU16::new(1);
    note.release_order = std::num::NonZeroU16::new(2);
    let mut sound = Sound::new(Path::new("Vocal.wav"), "0f".repeat(32), (44_100, 90_000, 2));
    sound.lost = vec![project::Gap::new(44_100, Some(441))];
    let reading = Reading {
        gain: model::ClipGain::from_tenths(-125).expect("inside the gain range"),
        from: Exact::new(133_201, 3).expect("a place between two frames"),
        to: Some(Exact::whole(89_999)),
        backwards: true,
        speed: model::Speed::new(4, 3).expect("a little faster"),
        fade_in: Exact::new(17, 48_000).expect("a time"),
        fade_out: Exact::new(29, 48_000).expect("a time"),
        advance: Exact::new(101, 48_000).expect("a time"),
        ..Reading::new(sound.id, 0)
    };
    let mut before = reading.clone();
    before.gain = model::ClipGain::from_tenths(35).expect("inside the gain range");
    // The highest one is gone.
    song.clips[kick].numbers = 90;
    song.clips[kick].sounds = vec![Cut {
        number: 1,
        reading,
        length: Quarters::new(1, 2),
        offset: Quarters::whole(1),
        crossfade: Some(Box::new(project::Crossfade {
            reading: before,
            before: Quarters::new(1, 4).expect("a sixteenth"),
            unknown: Map::new(),
        })),
        ..Cut::default()
    }];
    song.sounds.push(sound);
    let first = song
        .tracks
        .iter_mut()
        .flat_map(|t| &mut t.placements)
        .next()
        .expect("one placement");
    first.continues = true;
    song.tracks[0].hue = Some(178);
    let last = song.tracks.len() - 1;
    let mut newer = Device::new("gate", Settings::new());
    newer.sound = 7;
    song.tracks[last].devices.push(newer);
    serde_json::from_str(&song.to_text()).expect("it is JSON")
}

fn read(value: &Value) -> Opened {
    Project::read(&value.to_string()).expect("it opens")
}

fn part<'a>(list: &'a mut Value, name: &str) -> &'a mut Value {
    let mut parts = list.as_array_mut().into_iter().flatten();
    parts.find(|part| part["name"] == name).expect(name)
}

/// Goes through every object, with the names that lead to it.
fn each(value: &mut Value, path: &str, seen: &mut impl FnMut(&str, &mut Map<String, Value>)) {
    match value {
        Value::Object(object) => {
            seen(path, object);
            let ours = object.iter_mut().filter(|(name, _)| *name != "later");
            for (name, inside) in ours {
                // What is in here is another's business, or named by an id.
                let name = if path.ends_with("slots") { "*" } else { name };
                each(inside, &format!("{path}/{name}"), seen);
            }
        }
        Value::Array(all) => all.iter_mut().for_each(|one| each(one, path, seen)),
        _ => {}
    }
}

/// These say one thing and have nothing beside it, or are somebody else's.
fn is_closed(path: &str) -> bool {
    ["/settings", "/trigger", "/does", "/slots"]
        .iter()
        .any(|closed| path.contains(closed) && !path.ends_with("/slots/*"))
}

#[test]
fn whatever_a_newer_program_adds_to_any_part_is_written_back() {
    let (mut song, mut count) = (written(), 0);
    each(&mut song, "", &mut |path, object| {
        if !is_closed(path) {
            count += 1;
            object.insert("later".into(), json!({ "number": count, "from": path }));
        }
    });
    assert!(count > 60, "{count}");
    let Opened { project, mended } = read(&song);
    assert_eq!(mended, [""; 0]);
    let again: Value = serde_json::from_str(&project.to_text()).unwrap();
    assert_eq!(again, song);

    // It stays with its part, whatever happens to the others.
    let mut less = project;
    less.apply(&Edit::RemoveTrack(0));
    let less: Value = serde_json::from_str(&less.to_text()).unwrap();
    let voice = |song: &Value| {
        let mut song = song.clone();
        part(&mut song["tracks"], "Voice").clone()
    };
    for list in ["placements", "sends"] {
        assert_eq!(voice(&less)[list], voice(&song)[list]);
    }
    assert_eq!(voice(&less)["mix"], voice(&song)["mix"]);
}

/// A slot that does something new is not launched, and not lost either. It could as well be
/// damaged, and somebody who presses it hears nothing. So it is said.
#[test]
fn something_new_in_a_slot_or_on_a_pad_waits_for_a_newer_program() {
    let mut song = written();
    let track = part(&mut song["tracks"], "Bass")["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let new = json!({ "does": "shuffle", "clips": [1, 2] });
    part(&mut song["scenes"], "In")["slots"][&track] = new.clone();
    let pads = song["mappings"].as_array_mut().unwrap();
    pads.push(json!({ "trigger": { "foot": 3 }, "does": "applaud" }));
    let before = pads.len();
    let Opened {
        mut project,
        mended,
    } = read(&song);
    let said = [
        "a slot of In that can't be read, which is kept",
        "a pad that can't be read, which is kept",
    ];
    assert_eq!(mended, said);
    assert_eq!(project.mappings.len(), before - 1);
    let row = project
        .scenes
        .iter()
        .position(|row| row.name == "In")
        .unwrap();
    let bass = project
        .tracks
        .iter()
        .position(|on| on.name == "Bass")
        .unwrap();
    assert_eq!(
        project.scenes[row]
            .slots
            .get(bass)
            .copied()
            .unwrap_or_default(),
        Slot::Empty
    );
    let again: Value = serde_json::from_str(&project.to_text()).unwrap();
    assert_eq!(again, song);
    // Until somebody puts something else there.
    project.apply(&Edit::Slot {
        track: bass,
        row,
        slot: Slot::Stop,
    });
    let mut again: Value = serde_json::from_str(&project.to_text()).unwrap();
    assert_eq!(
        part(&mut again["scenes"], "In")["slots"][&track],
        json!({ "does": "stop" })
    );
}

#[test]
fn a_short_positive_clip_does_not_cost_the_arrangement() {
    let mut song = written();
    let before = read(&song).project;
    part(&mut song["clips"], "Kick")["length"] = "1/128".into();
    let Opened { project, mended } = read(&song);
    assert_eq!(mended, ["the length of Kick"]);
    assert_eq!(project.tracks, before.tracks);
    for (after, before) in project.clips.iter().zip(&before.clips) {
        assert_eq!(after.notes, before.notes);
        if after.name == "Kick" {
            assert_eq!(after.length, Quarters::whole(4));
        } else {
            assert_eq!(after, before);
        }
    }
}

/// What is done to a song.
type Damage = fn(&mut Value);

/// It opens, and exactly this is said about it.
#[track_caller]
fn assert_said(expected: &str, damage: Damage) {
    let mut song = written();
    damage(&mut song);
    let Opened { project, mended } = read(&song);
    assert_eq!(mended.len(), 1, "{expected}: {mended:?}");
    assert!(mended[0].contains(expected), "{expected}: {mended:?}");
    // From then on it is a song like any other, and nobody takes damage for sound.
    let again = Project::from_text(&project.to_text());
    assert_eq!(again.as_ref(), Ok(&project), "{expected}");
    // What is kept in the file is no reason to refuse it.
    let strict = Project::from_text(&song.to_string());
    if expected.ends_with("is kept") {
        assert_eq!(strict, Ok(project), "{expected}");
    } else {
        assert!(matches!(strict, Err(OpenError::Broken(_))), "{expected}");
    }
}

#[test]
fn a_damaged_song_opens_and_says_what_was_wrong() {
    let damages: [(&str, Damage); 15] = [
        ("a clip on Voice that isn't there", |song| {
            part(&mut song["tracks"], "Voice")["placements"][0]["clip"] = "00000000000000aa".into();
        }),
        ("where Drums goes", |song| {
            part(&mut song["tracks"], "Drums")["into"] = "00000000000000aa".into();
        }),
        ("where Voice sends", |song| {
            part(&mut song["tracks"], "Voice")["sends"][0]["to"] = "00000000000000aa".into();
        }),
        ("a slot of In that launches nothing", |song| {
            let id = part(&mut song["tracks"], "Bass")["id"]
                .as_str()
                .unwrap()
                .to_owned();
            part(&mut song["scenes"], "In")["slots"][&id] = json!({ "clip": "00000000000000aa" });
        }),
        ("a slot of In on a track that isn't there", |song| {
            part(&mut song["scenes"], "In")["slots"]["00000000000000aa"] =
                json!({ "does": "stop" });
        }),
        ("the volume or pan of Bass", |song| {
            part(&mut song["tracks"], "Bass")["mix"]["volume"] = 60.0.into();
        }),
        ("the loop", |song| song["loop"]["length"] = "0".into()),
        ("the tempo", |song| song["tempos"][0]["speed"] = "-3".into()),
        ("the time signatures", |song| {
            song["meters"][0]["unit"] = 5.into();
        }),
        ("the timing of Bass", |song| {
            part(&mut song["tracks"], "Bass")["nudge_microseconds"] = i64::MAX.into();
        }),
        ("where Track 5 goes", |song| {
            // It goes round in a circle.
            let id = part(&mut song["tracks"], "Drums")["id"].clone();
            part(&mut song["tracks"], "Track 5")["into"] = id;
        }),
        ("clips on Voice that covered each other", |song| {
            let placed = part(&mut song["tracks"], "Voice")["placements"]
                .as_array_mut()
                .unwrap();
            let mut again = placed[0].clone();
            again["id"] = "00000000000000ab".into();
            placed.push(again);
        }),
        ("a note in Kick", |song| {
            part(&mut song["clips"], "Kick")["notes"][0]["length"] = "-1".into();
        }),
        ("a point of Cutoff", |song| {
            part(&mut song["controls"], "Cutoff")["steps"][0]["at"] = "-4".into();
        }),
        ("something on Bass that can't be read", |song| {
            part(&mut song["tracks"], "Bass")["nudge_microseconds"] = "late".into();
        }),
    ];
    for (expected, damage) in damages {
        assert_said(expected, damage);
    }
}

#[test]
fn what_does_nothing_in_a_damaged_song_is_kept_and_said() {
    let damages: [(&str, Damage); 5] = [
        ("Cutoff, which turns nothing and is kept", |song| {
            part(&mut song["controls"], "Cutoff")["turns"]["part"] = "00000000000000aa".into();
        }),
        (
            "what the ducker on Voice listens to, which is kept",
            |song| {
                let devices = part(&mut song["tracks"], "Voice")["devices"]
                    .as_array_mut()
                    .unwrap();
                let ducker = devices
                    .iter_mut()
                    .find(|device| device["kind"] == "ducker")
                    .unwrap();
                ducker["inputs"][0]["part"] = "00000000000000aa".into();
            },
        ),
        (
            "Again, which turns what another one does and is kept",
            |song| {
                let controls = song["controls"].as_array_mut().unwrap();
                let mut again = controls.last().unwrap().clone();
                again["id"] = "00000000000000ab".into();
                again["name"] = "Again".into();
                controls.push(again);
            },
        ),
        (
            "a sound in Kick, which can't be played and is kept",
            |song| {
                let cut = &mut part(&mut song["clips"], "Kick")["sounds"][0];
                cut["reading"]["from"] = "90000".into();
            },
        ),
        ("a sound in Kick, which can't be read and is kept", |song| {
            let cut = &mut part(&mut song["clips"], "Kick")["sounds"][0];
            cut["join"]["reading"]["speed"] = "0".into();
        }),
    ];
    for (expected, damage) in damages {
        assert_said(expected, damage);
    }
}

/// Nothing of ours can write a note on a key that there isn't, and nothing plays it.
#[test]
fn a_note_on_a_key_that_there_is_not_is_left_out() {
    let mut song = written();
    let notes = part(&mut song["clips"], "Kick")["notes"]
        .as_array_mut()
        .unwrap();
    let on = |key: u32| json!({ "at": "0", "length": "1/4", "key": key });
    notes.extend([on(127), on(128), on(200), on(255)]);
    let count = notes.len();
    let Opened { project, mended } = read(&song);
    assert_eq!(mended, ["a note in Kick (3 times)"]);
    let kick = project
        .clips
        .iter()
        .find(|clip| clip.name == "Kick")
        .unwrap();
    assert_eq!(kick.notes.len(), count - 3);
    assert_eq!(kick.notes.iter().map(|note| note.key).max(), Some(127));
    let strict = Project::from_text(&song.to_string());
    assert!(matches!(strict, Err(OpenError::Broken(_))));
}

/// A part that can be read stays, whatever is wrong beside it.
#[test]
fn as_little_as_possible_is_left_out() {
    let mut song = written();
    let voice = part(&mut song["tracks"], "Voice");
    let count = |list: &Value| list.as_array().unwrap().len();
    let (placements, devices) = (count(&voice["placements"]), count(&voice["devices"]));
    voice["placements"][0]["at"] = json!(["not", "a", "beat"]);
    let Opened { project, mended } = read(&song);
    let voice = project.tracks.iter().find(|on| on.name == "Voice").unwrap();
    assert_eq!(voice.placements.len(), placements - 1);
    assert_eq!(voice.devices.len(), devices);
    assert_eq!(mended.len(), 1, "{mended:?}");
}

struct Dice(u64);

impl Dice {
    fn below(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % sides.max(1) as u64).expect("less than the sides")
    }
}

/// Some of its values, in any order. Something that reads a struct can take these for one.
fn listed(object: &Map<String, Value>, dice: &mut Dice) -> Value {
    let mut values: Vec<_> = object.values().cloned().collect();
    for last in (1..values.len()).rev() {
        values.swap(last, dice.below(last + 1));
    }
    if dice.below(2) == 0 {
        values.truncate(1 + dice.below(values.len()));
    }
    values.into()
}

/// Do something to one of the values in here, picked at random.
fn damage(value: &mut Value, dice: &mut Dice) {
    let others = [
        json!(null),
        json!(-1),
        json!(1e300),
        json!("x"),
        json!([]),
        json!({}),
        json!("7/0"),
        json!("00000000000000aa"),
        json!(true),
        json!("-1/3"),
        json!(u64::MAX),
        json!("18446744073709551615"),
        json!("18446744073709551615/2"),
        json!("1/18446744073709551615"),
        json!("1099511627776"),
    ];
    let count = match value {
        Value::Object(object) => object.len(),
        Value::Array(all) => all.len(),
        _ => 0,
    };
    if let Value::Object(object) = value
        && dice.below(12) == 0
    {
        *value = listed(object, dice);
        return;
    }
    if count == 0 || dice.below(12) == 0 {
        *value = others[dice.below(others.len())].clone();
        return;
    }
    let at = dice.below(count);
    match value {
        Value::Object(object) => {
            let name = object.keys().nth(at).expect("it is inside").clone();
            if dice.below(10) == 0 {
                object.remove(&name);
            } else {
                damage(&mut object[&name], dice);
            }
        }
        Value::Array(all) => match dice.below(10) {
            0 => drop(all.remove(at)),
            1 => all.push(all[at].clone()),
            2 => all.swap(at, 0),
            _ => damage(&mut all[at], dice),
        },
        _ => {}
    }
}

/// Whatever happens to the parts of a song, it opens, and what is left is a song.
#[test]
fn a_song_opens_whatever_is_done_to_its_parts() {
    is_a_song_whatever_is_done_to(&written(), 3_000);
}

/// The same with far more sounds in it.
#[test]
fn a_song_of_sounds_opens_whatever_is_done_to_its_parts() {
    let whole = serde_json::from_str(include_str!("songs/4-all.json")).unwrap();
    is_a_song_whatever_is_done_to(&whole, 400);
}

/// Both copies of a reading can lose a clock or an anchor.
#[test]
fn a_song_with_beat_anchors_opens_after_damage() {
    let whole = serde_json::from_str(include_str!("songs/4-anchors.json")).unwrap();
    is_a_song_whatever_is_done_to(&whole, 600);
}

/// Each kind of part as a list of its values.
#[test]
fn a_song_opens_whatever_part_of_it_is_a_list() {
    let mut paths = BTreeSet::new();
    each(&mut written(), "", &mut |path, _| {
        paths.insert(path.to_owned());
    });
    assert!(paths.len() > 30, "{paths:#?}");
    let mut dice = Dice(1);
    for path in paths.iter().filter(|path| !path.is_empty()) {
        for _ in 0..40 {
            let mut song = written();
            let names: Vec<_> = path.split('/').skip(1).collect();
            let place = object_at(&mut song, &names).expect("the part at the end of the path");
            *place = listed(place.as_object().expect("an object"), &mut dice);
            is_a_song(&song, path);
        }
    }
}

/// The first object at the end of a path. All slots are `*`.
fn object_at<'a>(value: &'a mut Value, names: &[&str]) -> Option<&'a mut Value> {
    match (value, names) {
        (Value::Array(all), _) => all.iter_mut().find_map(|one| object_at(one, names)),
        (value, []) => value.is_object().then_some(value),
        (value, ["*", rest @ ..]) => {
            let mut slots = value.as_object_mut()?.values_mut();
            slots.find_map(|slot| object_at(slot, rest))
        }
        (value, [name, rest @ ..]) => object_at(value.get_mut(name)?, rest),
    }
}

fn is_a_song_whatever_is_done_to(whole: &Value, times: u64) {
    let mut kept_ones = 0;
    for seed in 1..=times {
        let mut dice = Dice(seed);
        let mut song = whole.clone();
        for _ in 0..=dice.below(6) {
            let lists = song.as_object_mut().expect("a song");
            let names: Vec<_> = lists.keys().cloned().collect();
            let name = &names[dice.below(names.len())];
            if !["format", "version", "needs"].contains(&name.as_str()) {
                damage(&mut lists[name], &mut dice);
            }
        }
        kept_ones += usize::from(is_a_song(&song, &format!("seed {seed}")) > 0);
    }
    assert!(kept_ones > 10, "{kept_ones} had something to keep");
}

/// It opens, and what is left can be played and is a song. Returns how much is said to be
/// kept.
fn is_a_song(song: &Value, called: &str) -> usize {
    let opened = Project::read(&song.to_string());
    assert!(opened.is_ok(), "{called}: {:?}", opened.err());
    let Opened { project, mended } = opened.expect("a song");
    for rate in [44_100, 48_000, 96_000] {
        assert!(project.song(rate).is_ok(), "{called} at {rate}");
    }
    // Nothing is wrong with it any more. What does nothing and stays in the file is said
    // again.
    let text = project.to_text();
    let again = Project::read(&text).expect("a song again");
    let is_kept = |said: &String| said.contains("is kept");
    let kept: Vec<_> = mended.into_iter().filter(is_kept).collect();
    assert_eq!(again.mended, kept, "{called}");
    assert!(again.project.to_text() == text, "{called}");
    // A field of a slot that launches nothing any more is only in memory.
    assert_eq!(again.project.tracks, project.tracks, "{called}");
    assert_eq!(again.project.clips, project.clips, "{called}");
    assert_eq!(again.project.sounds, project.sounds, "{called}");
    assert_eq!(again.project.maps, project.maps, "{called}");
    assert_eq!(again.project.scenes, project.scenes, "{called}");
    assert_eq!(again.project.controls, project.controls, "{called}");
    assert_eq!(again.project.mappings, project.mappings, "{called}");
    assert_eq!(Project::from_text(&text), Ok(again.project), "{called}");
    kept.len()
}

/// A file can come from anyone, and nobody waits for hours until it is open.
#[test]
fn damage_on_purpose_does_not_take_for_ever() {
    const MANY: u32 = 20_000;
    let id = |kind: u64, number: u32| format!("{kind:08x}{number:08x}");
    let track = |number: u32| {
        let next = id(1, (number + 1) % MANY);
        json!({
            "id": id(1, number),
            "name": format!("T{number}"),
            "into": next,
            "sends": [{ "to": next, "volume": 99 }],
            "nudge_microseconds": "late",
            "devices": [{ "id": id(2, number), "kind": "plugin" }],
            "placements": [{ "clip": id(3, 0), "at": "0", "length": "1", "offset": "-1" }],
        })
    };
    let control = |number: u32| {
        json!({
            "name": format!("C{number}"),
            "turns": { "part": id(2, 0), "what": 7 },
            "steps": [{ "at": "-1", "value": 1 }, { "at": "x", "value": 1 }],
        })
    };
    let fields: Map<_, _> = (0..MANY)
        .map(|number| (format!("f{number}"), json!(0)))
        .collect();
    let mut strange = Value::Object(fields);
    strange["name"] = 4.into();
    let tempo = |number: u32| json!({ "at": (number / 9).to_string(), "speed": "100" });
    let song = json!({
        "format": "song",
        "version": 4,
        "tracks": (0..MANY / 4).map(track).chain([strange]).collect::<Vec<_>>(),
        "controls": (0..MANY).map(control).collect::<Vec<_>>(),
        "tempos": (0..MANY).map(tempo).collect::<Vec<_>>(),
        "clips": [{ "id": id(3, 0), "length": "0", "notes": [] }],
        "meters": (0..MANY).map(|bar| json!({ "bar": 9, "beats": bar % 9, "unit": 4 })).collect::<Vec<_>>(),
    });
    let Opened { project, mended } = read(&song);
    assert_eq!(project.tracks.len(), MANY as usize / 4);
    assert_eq!(project.controls.len(), 1);
    assert!(mended.len() > MANY as usize);
}

/// Everything that a song file can say. Whoever adds something has to say here what an
/// older program does without it.
///
/// If the song sounds wrong without it, that gets a name in `needs`, and older programs
/// leave the song alone. If not, they write it back as they found it.
#[test]
fn nothing_gets_into_the_file_unnoticed() {
    const KEYS: &str = include_str!("songs/4-keys.txt");
    let mut keys = BTreeSet::new();
    let mut song = written();
    assert_eq!(song.get("needs"), None);
    each(&mut song, "", &mut |path, object| {
        if !is_closed(path) {
            keys.extend(object.keys().map(|name| format!("{path}/{name}")));
        }
    });
    for (text, needs) in [
        (include_str!("songs/4-anchors.json"), json!(["beat-map"])),
        (include_str!("songs/4-chance.json"), json!(["note-chance"])),
        (
            include_str!("songs/4-controls.json"),
            json!(["device-controls"]),
        ),
        (include_str!("songs/4-mixer.json"), json!(["mixer-lanes"])),
        (
            include_str!("songs/4-line-parts.json"),
            json!(["mixer-lanes", "line-parts"]),
        ),
        (
            include_str!("songs/4-stretch.json"),
            json!(["beat-map", "stretch"]),
        ),
        (
            include_str!("songs/4-slices.json"),
            json!(["beat-map", "slice-pads"]),
        ),
    ] {
        let opened = Project::read(text).unwrap();
        assert!(opened.mended.is_empty(), "{:?}", opened.mended);
        let mut saved: Value = serde_json::from_str(&opened.project.to_text()).unwrap();
        assert_eq!(saved["needs"], needs);
        each(&mut saved, "", &mut |path, object| {
            if !is_closed(path) {
                keys.extend(
                    object
                        .keys()
                        .filter(|k| *k != "later")
                        .map(|name| format!("{path}/{name}")),
                );
            }
        });
    }
    let known: BTreeSet<_> = KEYS.lines().map(str::to_owned).collect();
    assert_eq!(keys, known);
}

/// Pads and slots are about parts by their ids too.
#[test]
fn a_pad_whose_part_is_gone_does_nothing() {
    let mut song = written();
    let pads = song["mappings"].as_array_mut().unwrap();
    pads.push(json!({
        "trigger": { "note": { "channel": 15, "key": 1 } },
        "does": { "stop_track": "00000000000000aa" },
    }));
    let count = pads.len();
    let Opened { project, mended } = read(&song);
    let said = ["a pad for something that isn't there, which is kept"];
    assert_eq!(mended, said);
    assert_eq!(project.mappings.len(), count - 1);
    let again: Value = serde_json::from_str(&project.to_text()).unwrap();
    assert_eq!(again["mappings"], song["mappings"]);
    let is_that = |does| matches!(does, Does::StopTrack(_));
    let stops = project
        .mappings
        .iter()
        .filter(|mapping| is_that(mapping.does));
    assert!(stops.count() <= 1);
}
