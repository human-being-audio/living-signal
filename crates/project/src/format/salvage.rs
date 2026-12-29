//! Parts that can't even be read are left out one by one, so that the others stay.

use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::parts::{
    Written, WrittenClip, WrittenControl, WrittenDevice, WrittenMaster, WrittenMeter,
    WrittenPlacement, WrittenRow, WrittenSend, WrittenStep, WrittenTempo, WrittenTrack,
};
use crate::{Gap, Note, Sound, mend::Mends};

/// The most fields that are gone through one by one.
const FIELDS: usize = 100;

/// Something that a file can have many of, and the lists of others inside it.
struct Kind {
    /// What one of them is called that has no name.
    called: &'static str,
    reads: fn(&Value) -> bool,
    lists: &'static [(&'static str, &'static Self)],
    /// Dropping one of these fields would substitute different music.
    keep: &'static [&'static str],
}

fn reads<Part: DeserializeOwned>(value: &Value) -> bool {
    crate::json::part::<Part>(value).is_ok()
}

const fn leaf<Part: DeserializeOwned>(called: &'static str) -> Kind {
    Kind {
        called,
        reads: reads::<Part>,
        lists: &[],
        keep: &[],
    }
}

static SONG: Kind = Kind {
    lists: &[
        ("tempos", &leaf::<WrittenTempo<'_>>("a change of the tempo")),
        ("meters", &leaf::<WrittenMeter<'_>>("a time signature")),
        ("tracks", &TRACK),
        ("sounds", &SOUND),
        ("clips", &CLIP),
        ("scenes", &leaf::<WrittenRow<'_>>("a scene")),
        ("controls", &CONTROL),
    ],
    ..leaf::<Written<'_>>("the song")
};

static SOUND: Kind = Kind {
    lists: &[("lost", &leaf::<Gap>("a place where nothing arrived"))],
    ..leaf::<Sound>("a sound")
};

static MASTER: Kind = Kind {
    lists: &[("devices", &DEVICE)],
    ..leaf::<WrittenMaster<'_>>("the mix")
};

static TRACK: Kind = Kind {
    lists: &[
        ("devices", &DEVICE),
        ("sends", &leaf::<WrittenSend<'_>>("a send")),
        ("placements", &PLACEMENT),
    ],
    ..leaf::<WrittenTrack<'_>>("a track")
};

static PLACEMENT: Kind = Kind {
    keep: &["rolls"],
    ..leaf::<WrittenPlacement<'_>>("a clip")
};
static NOTE: Kind = Kind {
    keep: &["chance", "rolls_as", "from_roll"],
    ..leaf::<Note>("a note")
};

static DEVICE: Kind = leaf::<WrittenDevice<'_>>("a device");

/// A sound in it that can't be read is kept where it is.
static CLIP: Kind = Kind {
    lists: &[("notes", &NOTE)],
    ..leaf::<WrittenClip<'_>>("a clip")
};

static CONTROL: Kind = Kind {
    lists: &[("steps", &leaf::<WrittenStep<'_>>("a point"))],
    ..leaf::<WrittenControl<'_>>("a control")
};

impl Kind {
    /// Take out as little as possible, so that it can be read. `false` if nothing helps.
    fn salvage(&self, value: &mut Value, whose: &str, mends: &mut Mends) -> bool {
        if (self.reads)(value) {
            return true;
        }
        let Some(object) = value.as_object_mut() else {
            return false;
        };
        for &(name, kind) in self.lists {
            let Some(Value::Array(parts)) = object.get_mut(name) else {
                continue;
            };
            parts.retain_mut(|part| {
                let called = part.get("name").and_then(Value::as_str);
                let called = called.filter(|name| !name.is_empty());
                let called =
                    called.map_or_else(|| format!("{} on {whose}", kind.called), str::to_owned);
                let reads = kind.salvage(part, &called, mends);
                if !reads {
                    mends.add(format!("{} on {whose} that can't be read", kind.called));
                }
                reads
            });
        }
        // Then it is something of its own. Nothing of ours has nearly as many.
        if object.len() > FIELDS {
            return false;
        }
        let names: Vec<_> = object
            .keys()
            .filter(|name| !self.keep.contains(&name.as_str()))
            .cloned()
            .collect();
        let left_out = |name: &str| format!("something on {whose} that can't be read ({name})");
        if (self.reads)(&Value::Object(Map::new())) {
            // It can do without any of them, so each can be tried by itself.
            for name in names {
                let Some((name, field)) = object.remove_entry(&name) else {
                    continue;
                };
                let alone = Value::Object([(name.clone(), field)].into_iter().collect());
                if !(self.reads)(&alone) {
                    mends.add(left_out(&name));
                } else if let Value::Object(alone) = alone {
                    object.extend(alone);
                }
            }
            return (self.reads)(value);
        }
        for name in names {
            let Some(object) = value.as_object_mut() else {
                return false;
            };
            let Some((name, field)) = object.remove_entry(&name) else {
                continue;
            };
            if (self.reads)(value) {
                mends.add(left_out(&name));
                return true;
            }
            if let Some(object) = value.as_object_mut() {
                object.insert(name, field);
            }
        }
        false
    }
}

/// Leave out whatever can't be read of a song that is well-formed otherwise.
pub(super) fn salvage(song: &mut Value, mends: &mut Mends) -> bool {
    // Removing the parent field of an unreadable child could
    // bring its sound straight into the mix.
    let tracks = song
        .get("tracks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    for track in tracks.chain(song.get("master")) {
        if let Some(devices) = track.get("devices").and_then(Value::as_array) {
            let rack = devices
                .iter()
                .any(|d| d.get("rack").is_some() || d.get("layer").is_some());
            if rack && devices.iter().any(|d| !(DEVICE.reads)(d)) {
                return false;
            }
        }
    }
    if let Some(master) = song.get_mut("master")
        && !MASTER.salvage(master, "the mix", mends)
    {
        master.take();
    }
    if song.get("master").is_some_and(Value::is_null)
        && let Some(song) = song.as_object_mut()
    {
        song.remove("master");
        mends.add("the devices of the mix".into());
    }
    SONG.salvage(song, "the song", mends)
}
