mod shared;
mod source;
mod takes;

pub use source::RecoverySource;

use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    hash::{BuildHasher, RandomState},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde::{Deserialize, Serialize};
use serde_json::{Deserializer, Map, Value};

use crate::{
    OpenError, Project,
    file::{LARGEST, TOO_LARGE, create_private, read_text, replace_private},
    format::{Document, VERSION},
};

pub use takes::{
    Captured, KeptTake, Label, LostSound, OnePass, Refusal, RefusalReason, Taken, VerifiedTake,
};

const FORMAT: &str = "unsaved song";

/// The endings of the two files that each piece of work has: what it is, and
/// whether someone has it.
const KEPT: &str = "kept";
const HELD: &str = "held";

/// Work that would be gone if the program stopped now.
#[derive(Clone, Debug, PartialEq)]
pub struct Unsaved {
    /// Where the song was last saved, if it was.
    pub path: Option<PathBuf>,
    /// Which version the player worked from. A path alone only locates sounds.
    pub revision: Option<crate::SongRevision>,
    pub project: Project,
    /// The song with what was played by hand, if that is not in it yet.
    pub take: Option<Project>,
    /// Which take that is, if anybody has said so.
    pub taken: Option<Taken>,
    /// The others that wait, the newest first. Each has to have its file before a record
    /// can name it.
    pub takes: Vec<KeptTake>,
    /// Only when the take conflicts with a later edit. Undo that edit
    /// once before applying the take. Always open the current project.
    pub before: Option<Project>,
    /// Where its sounds came from, by their hashes. They are only put beside the song
    /// when it is saved.
    pub sounds: BTreeMap<String, PathBuf>,
    /// Where the recordings of the takes are, by the numbers that those have for them.
    pub tapes: BTreeMap<u64, PathBuf>,
}

/// A folder where unsaved work outlives the program. Each running program has a
/// place in it, which the system lets go of however the program ends.
#[derive(Debug)]
pub struct Vault {
    folder: PathBuf,
    place: Place,
    /// How many bytes one of its files can have.
    most: u64,
}

/// A place in the folder that only we have.
#[derive(Debug)]
struct Place {
    kept: PathBuf,
    held: PathBuf,
    /// Locked for as long as it is open.
    _lock: File,
}

/// Unsaved work of a program that is gone. Nobody else can have it meanwhile.
#[derive(Debug)]
pub struct Lost {
    place: Place,
}

impl Project {
    /// Only the take can append sources. Its targets must match the
    /// project it will be attached to after Undo.
    fn same_sources(&self, other: &Self) -> bool {
        self.tracks
            .iter()
            .map(|t| t.id)
            .eq(other.tracks.iter().map(|t| t.id))
            && self
                .controls
                .iter()
                .map(|c| c.id)
                .eq(other.controls.iter().map(|c| c.id))
            && self.clips.iter().map(|c| c.id).eq(other
                .clips
                .iter()
                .take(self.clips.len())
                .map(|c| c.id))
    }

    /// A removal is a conflict too. Every remaining destination has to
    /// belong to the original song and a missing one must carry music.
    fn removes_performance(&self, before: &Self, take: &Self) -> bool {
        if !self
            .clips
            .iter()
            .map(|c| c.id)
            .eq(before.clips.iter().map(|c| c.id))
        {
            return false;
        }
        if !before.keeps_destinations(self) {
            return false;
        }
        let tracks: BTreeSet<_> = self.tracks.iter().map(|t| t.id).collect();
        let lanes: BTreeSet<_> = self.controls.iter().map(|c| c.id).collect();
        let point = |s: &crate::Step| (s.at, s.line, s.value.to_bits());
        before
            .tracks
            .iter()
            .zip(&take.tracks)
            .any(|(a, b)| !tracks.contains(&a.id) && a.placements != b.placements)
            || before.controls.iter().zip(&take.controls).any(|(a, b)| {
                !lanes.contains(&a.id) && a.steps.iter().map(point).ne(b.steps.iter().map(point))
            })
    }
}

impl Vault {
    /// # Errors
    /// The folder can't be made or written to.
    pub fn open(folder: &Path) -> io::Result<Self> {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(folder)?;
        loop {
            let name = RandomState::new().hash_one(std::process::id());
            let place = Place::named(folder, &format!("{name:016x}"), |path| {
                let file = create_private(path)?;
                file.lock()?;
                Ok(file)
            })?;
            // Someone who was looking for lost work may have had it first, and
            // cleared it away.
            if place.held.exists() {
                return Ok(Self {
                    folder: folder.to_owned(),
                    place,
                    most: LARGEST,
                });
            }
        }
    }

    /// Keep no file with more bytes than this. More than what can be read is never kept.
    #[must_use]
    pub fn with_files_up_to(mut self, most: u64) -> Self {
        self.most = most.min(LARGEST);
        self
    }

    /// A separate recovery record with its own lock and the same limits.
    ///
    /// # Errors
    /// The folder or a new private record could not be opened.
    pub fn beside(&self) -> io::Result<Self> {
        Self::open(&self.folder).map(|vault| vault.with_files_up_to(self.most))
    }

    /// Where unsaved work is. Only the user can look into it.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Keep this in case we stop without warning, in place of what was kept
    /// before.
    ///
    /// # Errors
    /// It was not kept. What was kept before still is.
    pub fn keep(&self, unsaved: &Unsaved) -> io::Result<()> {
        self.keep_and_check_size(unsaved).map(|_| ())
    }

    /// Keep the whole record and say whether it filled at least three
    /// quarters of its byte allowance. Use the bytes actually written.
    ///
    /// # Errors
    /// As for [`Self::keep`]. A failed replacement gives no size report.
    pub fn keep_and_check_size(&self, unsaved: &Unsaved) -> io::Result<bool> {
        self.keep_within(unsaved, self.most)
    }

    fn keep_within(&self, unsaved: &Unsaved, most: u64) -> io::Result<bool> {
        // A path may not be text. Keep the work even when we cannot keep the path.
        let fields = Record {
            format: FORMAT,
            version: VERSION,
            before: unsaved.before.as_ref().map(Document),
            path: unsaved.path.as_deref().and_then(Path::to_str),
            revision: unsaved.revision.as_ref().map(crate::SongRevision::text),
            project: Document(&unsaved.project),
            take: unsaved.take.as_ref().map(Document),
            taken: unsaved.taken,
            takes: unsaved.takes.iter().map(|take| &take.label).collect(),
            sounds: unsaved
                .sounds
                .iter()
                .filter_map(|(hash, path)| Some((hash.as_str(), path.to_str()?)))
                .collect(),
            tapes: unsaved
                .tapes
                .iter()
                .filter_map(|(&id, path)| Some((id, path.to_str()?)))
                .collect(),
        };
        let contents = serde_json::to_string(&fields)?;
        if contents.len() as u64 > most {
            return Err(io::Error::new(ErrorKind::FileTooLarge, TOO_LARGE));
        }
        // A successful write must leave something that can be read back.
        // Never replace the old record with work that needs repairs.
        Lost::decode(&contents, &self.folder, Project::from_text)
            .map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
        replace_private(&self.place.kept, contents.as_bytes())?;
        Ok(contents.len() as u64 >= most - most / 4)
    }

    /// There is nothing unsaved any more.
    ///
    /// # Errors
    /// It could not be removed, so it would come back the next time.
    pub fn forget(&self) -> io::Result<()> {
        remove(&self.place.kept)
    }

    /// The work that programs which are gone have left, the newest first.
    #[must_use]
    pub fn lost(&self) -> Vec<Lost> {
        let Ok(entries) = fs::read_dir(&self.folder) else {
            return vec![];
        };
        let names = entries.filter_map(|entry| {
            let path = entry.ok()?.path();
            let is_work = path
                .extension()
                .is_some_and(|ending| ending == KEPT || ending == HELD);
            let name = path.file_stem().filter(|_| is_work)?;
            Some(name.to_str()?.to_owned())
        });
        let names: BTreeSet<_> = names.collect();
        let mut lost: Vec<(SystemTime, Lost)> = vec![];
        for name in names {
            if Path::new(&name)
                == self
                    .place
                    .held
                    .with_extension("")
                    .file_name()
                    .unwrap_or_default()
            {
                continue;
            }
            // It is locked while someone is working on it.
            let open = |path: &Path| {
                let file = File::options()
                    .write(true)
                    .create(true)
                    .truncate(false)
                    .open(path)?;
                file.try_lock()?;
                Ok(file)
            };
            let Ok(place) = Place::named(&self.folder, &name, open) else {
                continue;
            };
            place.tidy();
            match fs::metadata(&place.kept).and_then(|about| about.modified()) {
                Ok(when) => lost.push((when, Lost { place })),
                Err(_) => place.clear(),
            }
        }
        lost.sort_by_key(|(when, _)| std::cmp::Reverse(*when));
        lost.into_iter().map(|(_, lost)| lost).collect()
    }
}

impl Drop for Vault {
    fn drop(&mut self) {
        if !self.place.kept.exists() {
            self.place.clear();
        }
    }
}

#[derive(Serialize)]
struct Record<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    before: Option<Document<'a>>,
    format: &'static str,
    path: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    revision: Option<&'a str>,
    project: Document<'a>,
    sounds: BTreeMap<&'a str, &'a str>,
    take: Option<Document<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    taken: Option<Taken>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    takes: Vec<&'a Label>,
    tapes: BTreeMap<u64, &'a str>,
    version: u64,
}

/// Read one JSON string or value, with the regular depth limit.
fn item<'a, T: Deserialize<'a>>(text: &mut &'a str) -> Option<T> {
    let mut items = Deserializer::from_str(text).into_iter::<T>();
    let value = items.next()?.ok()?;
    *text = text.get(items.byte_offset()..)?;
    Some(value)
}

#[derive(Default)]
struct Envelope {
    fields: Map<String, Value>,
    songs: BTreeMap<String, String>,
}

/// Read just the outer braces here. Each value, including the project and
/// take, has the same nesting budget it has in a file of its own.
fn record(text: &str) -> Option<Envelope> {
    const SPACE: [char; 4] = [' ', '\n', '\r', '\t'];
    let mut rest = text.trim_start_matches(SPACE).strip_prefix('{')?;
    let mut envelope = Envelope::default();
    loop {
        let key = item::<String>(&mut rest)?;
        if envelope.songs.contains_key(&key) || envelope.fields.contains_key(&key) {
            return None;
        }
        rest = rest.trim_start_matches(SPACE).strip_prefix(':')?;
        let value = item::<Value>(&mut rest)?;
        // Give each song reader the same normalized JSON as before. Release
        // the tree of notes and placements before building the next one.
        match key.as_str() {
            "project" | "take" | "before" | "played_on" => {
                envelope.songs.insert(key, value.to_string());
            }
            _ => {
                envelope.fields.insert(key, value);
            }
        }
        rest = rest.trim_start_matches(SPACE);
        if let Some(end) = rest.strip_prefix('}') {
            return end.trim_start_matches(SPACE).is_empty().then_some(envelope);
        }
        rest = rest.strip_prefix(',')?;
    }
}

impl Lost {
    /// # Errors
    /// It can't be read. It is left as it is.
    pub fn read(&self) -> Result<Unsaved, OpenError> {
        self.decode_record(&read_text(&self.place.kept)?)
    }

    fn decode_record(&self, text: &str) -> Result<Unsaved, OpenError> {
        let folder = self.place.kept.parent().unwrap_or(Path::new(""));
        // Salvage damaged records that already exist.
        Self::decode(text, folder, |song| Ok(Project::read(song)?.project))
    }

    /// When it was written, if the system knows.
    #[must_use]
    pub fn written(&self) -> Option<SystemTime> {
        fs::metadata(&self.place.kept).ok()?.modified().ok()
    }

    fn decode(
        text: &str,
        folder: &Path,
        read: impl FnOnce(&str) -> Result<Project, OpenError>,
    ) -> Result<Unsaved, OpenError> {
        // Validate keys before an object in either song, or even a sound
        // hash in the envelope, can be mistaken for a number.
        crate::json::check_names(text).map_err(|why| OpenError::Broken(why.into()))?;
        let Envelope {
            mut fields,
            mut songs,
        } = record(text).ok_or(OpenError::NotASong)?;
        let version = fields.get("version").and_then(Value::as_u64);
        if fields.get("format").and_then(Value::as_str) != Some(FORMAT) {
            return Err(OpenError::NotASong);
        }
        match version {
            Some(version) => OpenError::check_version(version)?,
            None => return Err(OpenError::NotASong),
        }
        let project = read(&songs.remove("project").ok_or(OpenError::NotASong)?)?;
        let take = songs
            .remove("take")
            .filter(|take| take != "null")
            .map(|take| Project::from_text(&take))
            .transpose()?;

        let before = match songs.remove("before") {
            None => None,
            Some(value) => {
                let before = Project::from_text(&value)?;
                let after = take.as_ref().ok_or(OpenError::NotASong)?;
                if !before.same_sources(after)
                    || !(before.clips.len() == project.clips.len() && project.same_sources(&before)
                        || project.removes_performance(&before, after))
                {
                    return Err(OpenError::NotASong);
                }
                Some(before)
            }
        };
        let taken = fields.remove("taken").map(serde_json::from_value);
        let taken = taken.transpose().map_err(|_| OpenError::NotASong)?;
        let others = match fields.remove("takes") {
            Some(listed) => takes::named(listed, folder).ok_or(OpenError::NotASong)?,
            None => vec![],
        };
        let places = fields.get("sounds").and_then(Value::as_object);
        let place =
            |(hash, path): (&String, &Value)| Some((hash.clone(), PathBuf::from(path.as_str()?)));
        let places = places.into_iter().flatten().filter_map(place);
        let tapes = fields.get("tapes").and_then(Value::as_object);
        let recording = |(number, path): (&String, &Value)| {
            Some((number.parse().ok()?, PathBuf::from(path.as_str()?)))
        };
        let tapes = tapes.into_iter().flatten().filter_map(recording);
        Ok(Unsaved {
            revision: fields
                .get("revision")
                .and_then(Value::as_str)
                .and_then(crate::SongRevision::read),
            path: fields
                .get("path")
                .and_then(Value::as_str)
                .map(PathBuf::from),
            project,
            before,
            take,
            taken,
            takes: others,
            sounds: places.collect(),
            tapes: tapes.collect(),
        })
    }

    /// It has been brought back, or is not wanted.
    pub fn discard(self) {
        self.place.clear();
    }
}

impl Place {
    fn named(
        folder: &Path,
        name: &str,
        open: impl FnOnce(&Path) -> io::Result<File>,
    ) -> io::Result<Self> {
        let held = folder.join(format!("{name}.{HELD}"));
        let lock = open(&held)?;
        Ok(Self {
            kept: folder.join(format!("{name}.{KEPT}")),
            held,
            _lock: lock,
        })
    }

    /// Remove what a program that stopped in the middle of writing has left.
    fn tidy(&self) {
        let (Some(folder), Some(kept)) = (self.kept.parent(), self.kept.file_name()) else {
            return;
        };
        let parts = fs::read_dir(folder).into_iter().flatten().flatten();
        for part in parts.map(|entry| entry.path()) {
            let is_part = part.extension().is_some_and(|ending| ending == "part");
            // Such a name is this one's with more after it.
            let named = part.file_name().unwrap_or_default().as_encoded_bytes();
            if is_part && named.starts_with(kept.as_encoded_bytes()) {
                let _still_there = remove(&part);
            }
        }
    }

    fn clear(&self) {
        // What can't be removed now is tried again the next time.
        let _still_there = remove(&self.kept).and_then(|()| remove(&self.held));
    }
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        done => done,
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    #[test]
    fn each_field_has_its_own_depth_limit_and_only_one_value() {
        for bad in [
            "",
            "null",
            "[]",
            r#"{"a":1}{}"#,
            r#"{"a":1,}"#,
            r#"{"a":1 "b":2}"#,
            r#"{"a"::0}"#,
            r#"{"a":1,"\u0061":2}"#,
            r#"{"take":null,"t\u0061ke":null}"#,
            r#"{"before":{},"before":null}"#,
            r#"{"a":2 false}"#,
            "{\u{00a0}\"a\":true}",
            r#"{"a":[0,]}"#,
        ] {
            assert!(record(bad).is_none(), "{bad}");
        }
        let fields = record(" \t{ \"a\\\"b\" : [\r\n0,2], \"c\":\"🦀}\" } \n")
            .unwrap()
            .fields;
        assert_eq!(fields["a\"b"][1], 2);
        assert_eq!(fields["c"], "🦀}");
        for field in ["x", "project", "take", "before", "played_on"] {
            let over = format!("{{\"{field}\":{}0{}}}", "[".repeat(128), "]".repeat(128));
            assert!(record(&over).is_none());
        }
    }

    #[test]
    fn only_a_literal_null_can_stand_for_an_absent_take() {
        let song =
            format!(r#"{{"format":"song","version":{VERSION},"future":18446744073709551617}}"#);
        let read = |take: &str| {
            let text = format!(
                r#"{{"format":"{FORMAT}","version":{VERSION},"project":{song},"take":{take}}}"#
            );
            Lost::decode(&text, Path::new(""), Project::from_text)
        };
        assert!(read(" \r\nnull\t").unwrap().take.is_none());
        read(r#""null""#).expect_err("a string is neither a song nor an absent take");
        let take = read(&song).unwrap().take.unwrap();
        assert_eq!(take.unknown["future"].to_string(), "18446744073709551617");
    }

    #[test]
    fn a_damaged_wrapper_cannot_be_read_as_a_record_that_ordinary_json_refuses() {
        let originals: [&[u8]; 2] = [
            br#"{"a":[3,null,true,{"x":"\t"}],"b":-1.25e10,"c":"stroke \\"}"#,
            br#"{"project":{"a":1},"take":null,"before":[],"played_on":false}"#,
        ];
        // Check each truncation and each possible single-byte ASCII change.
        // A duplicate name is a reason to refuse a valid JSON object here.
        let check = |bytes: &[u8]| {
            let text = std::str::from_utf8(bytes).unwrap();
            if let Some(Envelope { mut fields, songs }) = record(text) {
                let normal: Map<String, Value> = serde_json::from_str(text).expect("accepted JSON");
                for (key, song) in songs {
                    let previous = fields.insert(key, serde_json::from_str(&song).unwrap());
                    assert!(previous.is_none());
                }
                assert_eq!(fields, normal);
            }
        };
        for original in originals {
            let mut changed = original.to_vec();
            for i in 0..original.len() {
                check(&original[..i]);
                for substitute in 0..=127 {
                    changed[i] = substitute;
                    check(&changed);
                }
                changed[i] = original[i];
            }
        }
    }

    #[test]
    fn an_oversized_take_leaves_the_last_readable_copy() {
        let folder = std::env::temp_dir().join(format!("take-size-{}", std::process::id()));
        let vault = Vault::open(&folder).unwrap();
        let before = Unsaved {
            path: None,
            revision: None,
            project: Project::default(),
            sounds: BTreeMap::new(),
            tapes: BTreeMap::new(),
            take: None,
            taken: None,
            takes: vec![],
            before: None,
        };
        vault.keep(&before).unwrap();
        let most = fs::metadata(&vault.place.kept).unwrap().len();
        // The exact bytes on disk determine the warning. An allowance
        // one byte higher than the last warning point must clear it.
        let threshold = most * 4 / 3;
        assert!(vault.keep_within(&before, threshold).unwrap());
        assert!(!vault.keep_within(&before, threshold + 1).unwrap());
        let after = Unsaved {
            take: Some(Project::default()),
            ..before.clone()
        };
        let error = vault.keep_within(&after, most).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::FileTooLarge);
        let vault = vault.with_files_up_to(most);
        let separate = vault.beside().unwrap();
        let error = separate.keep(&after).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::FileTooLarge);
        drop(separate);
        drop(vault);
        let next = Vault::open(&folder).unwrap();
        let lost = next.lost().pop().unwrap();
        assert_eq!(lost.read().unwrap(), before);
        lost.discard();
        drop(next);
        fs::remove_dir_all(folder).unwrap();
    }
}
