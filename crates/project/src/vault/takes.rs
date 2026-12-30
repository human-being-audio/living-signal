//! Takes that wait beside the newest one. Each has a file of its own, which is written
//! once, and the record only names them. A record with a hundred long takes in it would
//! take seconds to write, and it is written every few beats.

use std::{
    collections::BTreeSet,
    fs::File,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use timing::Quarters;

use super::{Envelope, Vault, record, remove};
use crate::{
    Id, OpenError, Pass, Project,
    edit::expansion::Expansion,
    file::{LARGEST, TOO_LARGE, read_text, replace_private_as},
    format::{Document, VERSION},
};

const FORMAT: &str = "unsaved take";

/// Which take it is, and when it was played.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Taken {
    /// It stays with the take for as long as there is one.
    pub id: Id,
    /// When somebody pressed Play for it, in milliseconds since 1970.
    pub played: u64,
    /// How long the song was played for it, in milliseconds, from Play to Stop. Every time
    /// round a loop counts. Nobody knows it if the program was gone right after a Capture:
    /// the record of that moment has the take and no time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ran: Option<u64>,
}

/// What the last successful write of this performance contained.
/// A live checkpoint has its own number. A whole take retains its own
/// number when written inside a song.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VerifiedTake {
    Earlier(Taken),
    Whole(Taken),
}

/// The finished take was available in memory but could not be kept as a
/// separate file. The checkpoint never substitutes for it on Capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    pub reason: RefusalReason,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<VerifiedTake>,
}

/// A permanent failure while preparing the file, never an I/O error.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RefusalReason {
    TooLarge,
    Unverified,
}

/// What can be said about a take without reading it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Label {
    pub id: Id,
    /// A damaged hint must never hide an otherwise readable take.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "if_it_reads"
    )]
    pub refused: Option<Refusal>,
    /// When somebody pressed Play for it, in milliseconds since 1970.
    pub played: u64,
    /// How long the song was played for it, in milliseconds, from Play to Stop. Every time
    /// round a loop counts. Nobody knows it if the program was gone right after a Capture:
    /// the record of that moment has the take and no time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ran: Option<u64>,
    /// From the first thing that it changes in the song to the end of the last.
    #[serde(with = "crate::beats")]
    pub length: Quarters,
    /// The same at the tempo that it was played at.
    pub milliseconds: u64,
    /// The tracks that it changes, and what they were called.
    pub tracks: Vec<(Id, String)>,
    /// The numbers of its recordings.
    pub tapes: BTreeSet<Id>,
    /// Earlier private WAVs still needed by this run, by content hash.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub borrowed: BTreeSet<String>,
    /// What of it never arrived, once somebody has looked. That is when its recordings are
    /// complete.
    #[serde(
        default,
        deserialize_with = "if_it_reads",
        skip_serializing_if = "Option::is_none"
    )]
    pub lost: Option<LostSound>,
    /// What it has put into the song, if somebody has captured it. It is only here until
    /// that song is closed, in case the clip is taken out again.
    #[serde(
        default,
        deserialize_with = "if_it_reads",
        skip_serializing_if = "Option::is_none"
    )]
    pub captured: Option<Captured>,
    /// If the song looped, what each pass has changed, the newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub passes: Vec<OnePass>,
}

/// Sound that never arrived while something was played. The recording is silent there. On
/// several tracks at once it counts once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LostSound {
    /// It is 0 if nobody knows any of them.
    pub places: u64,
    /// How long all of them are.
    pub microseconds: u64,
    /// Where in the song the first begins, or from where on nobody knows.
    #[serde(with = "crate::beats")]
    pub at: Quarters,
    /// There were not too many places to keep them all, so nothing else is missing.
    pub is_all: bool,
}

/// It is a remark about a take. If it is damaged, the take must not go with it.
fn if_it_reads<'de, D: Deserializer<'de>, T: serde::de::DeserializeOwned>(
    from: D,
) -> Result<Option<T>, D::Error> {
    let value = Value::deserialize(from)?;
    Ok(crate::json::part(&value).ok())
}

/// What there is to say about one pass of a take. The pass itself is with the take.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OnePass {
    /// Which one of the run it is. The first is 0.
    pub number: u64,
    /// As for the whole take.
    #[serde(with = "crate::beats")]
    pub length: Quarters,
    pub milliseconds: u64,
    /// How long the song was played for it, in milliseconds.
    pub ran: u64,
    pub tracks: Vec<(Id, String)>,
    #[serde(
        default,
        deserialize_with = "if_it_reads",
        skip_serializing_if = "Option::is_none"
    )]
    pub lost: Option<LostSound>,
    /// The song has come to the end of it.
    pub is_whole: bool,
    /// What it has put into the song, if it was captured by itself.
    #[serde(
        default,
        deserialize_with = "if_it_reads",
        skip_serializing_if = "Option::is_none"
    )]
    pub captured: Option<Captured>,
}

impl OnePass {
    /// What it takes to keep this, as for the pass itself.
    #[must_use]
    pub fn cost(&self) -> Option<usize> {
        let mut budget = Expansion::default();
        for (_, name) in &self.tracks {
            budget.spend(1 + name.len().div_ceil(64)).ok()?;
        }
        Some(budget.spent())
    }
}

/// The sounds and clips that a song has from a take.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Captured {
    /// Two captures or an imported copy can have identical files.
    pub recordings: BTreeSet<Id>,
    pub clips: BTreeSet<Id>,
}

/// A take in a file of its own.
#[derive(Clone, Debug, PartialEq)]
pub struct KeptTake {
    pub label: Label,
    pub path: PathBuf,
}

#[derive(Serialize)]
struct Contents<'a> {
    before: Document<'a>,
    format: &'static str,
    id: Id,
    #[serde(skip_serializing_if = "<[Pass]>::is_empty")]
    passes: &'a [Pass],
    /// The song that the passes change, if that isn't `before`.
    #[serde(skip_serializing_if = "Option::is_none")]
    played_on: Option<Document<'a>>,
    take: Document<'a>,
    version: u64,
}

impl KeptTake {
    /// The one that a record in this folder means. It says only which take it is, so it
    /// can't lead to any other file.
    #[must_use]
    pub fn within(folder: &Path, label: Label) -> Self {
        let path = path(folder, label.id);
        Self { label, path }
    }

    /// The song that it was played on, and that song with the take in it.
    ///
    /// # Errors
    /// It can't be read. It is left as it is.
    pub fn read(&self) -> Result<(Project, Project), OpenError> {
        let read = decode(&read_text(&self.path)?, self.label.id)?;
        Ok((read.before, read.take))
    }

    /// All the compact passes, without expanding a copy of the
    /// Arrangement for every turn of the loop.
    ///
    /// # Errors
    /// The take cannot be read or has no passes.
    pub fn passes(&self) -> Result<Vec<Pass>, OpenError> {
        let read = decode(&read_text(&self.path)?, self.label.id)?;
        let (passes, _) = read.passes.ok_or(OpenError::NotASong)?;
        Ok(passes)
    }

    /// The same with one of its passes in it.
    ///
    /// # Errors
    /// It can't be read, or there is no such pass.
    pub fn read_pass(&self, number: u64) -> Result<(Project, Project), OpenError> {
        let read = decode(&read_text(&self.path)?, self.label.id)?;
        let (passes, song) = read.passes.ok_or(OpenError::NotASong)?;
        let pass = passes.iter().find(|pass| pass.number == number);
        let pass = pass.ok_or_else(|| OpenError::Broken("this pass isn't there".into()))?;
        let broken = |why: &str| OpenError::Broken(why.into());
        let (before, after) = pass.on(&song).map_err(broken)?;
        // Nothing has looked at what came out of that yet.
        let checked = |song: &Project| Project::from_text(&song.to_text());
        Ok((checked(&before)?, checked(&after)?))
    }
}

impl Vault {
    /// Write a take down for good, with the song that it was played on. That song goes on
    /// changing, and the take can wait for days.
    ///
    /// # Errors
    /// It was not written. If the reason is that nobody could read it, trying again
    /// changes nothing.
    pub fn keep_take(&self, id: Id, before: &Project, take: &Project) -> io::Result<()> {
        let contents = self.readable(id, before, take, (before, &[]))?;
        self.put_take(id, contents.as_bytes())
    }

    /// The same with every pass of the loop that it was played in, and the song that those
    /// change. If the take was played over something that isn't there any more, `before`
    /// has that.
    ///
    /// The passes are an extra. If they are too large or can't be read again, the take is
    /// kept without them, and this says why.
    ///
    /// # Errors
    /// As for a take without any.
    pub fn keep_passes(
        &self,
        id: Id,
        before: &Project,
        take: &Project,
        passes: (&Project, &[Pass]),
    ) -> io::Result<Option<String>> {
        // Nothing has touched the disk yet, so this is about what would be in the file.
        let (contents, left_out) = match self.readable(id, before, take, passes) {
            Err(why) if !passes.1.is_empty() => {
                let contents = self.readable(id, before, take, (before, &[]))?;
                (contents, Some(why.to_string()))
            }
            contents => (contents?, None),
        };
        self.put_take(id, contents.as_bytes())?;
        Ok(left_out)
    }

    /// What is in the file of a take, once it is certain that it can be read again.
    fn readable(
        &self,
        id: Id,
        before: &Project,
        take: &Project,
        (song, passes): (&Project, &[Pass]),
    ) -> io::Result<String> {
        let contents = serde_json::to_string(&Contents {
            before: Document(before),
            format: FORMAT,
            id,
            passes,
            played_on: (!passes.is_empty() && song != before).then_some(Document(song)),
            take: Document(take),
            version: VERSION,
        })?;
        if contents.len() as u64 > self.most {
            return Err(io::Error::new(ErrorKind::FileTooLarge, TOO_LARGE));
        }
        let read = decode(&contents, id);
        let read = read.map_err(|error| io::Error::new(ErrorKind::InvalidData, error))?;
        if read.passes.is_none_or(|(all, _)| all != passes) {
            let why = "its passes can't be read again";
            return Err(io::Error::new(ErrorKind::InvalidData, why));
        }
        Ok(contents)
    }

    /// Bring one from another folder into this one, whatever is in it.
    ///
    /// # Errors
    /// It is not there, or it can't be copied.
    pub fn bring_take(&self, take: &KeptTake) -> io::Result<()> {
        let mut contents = vec![];
        let file = File::open(&take.path)?;
        io::Read::read_to_end(&mut io::Read::take(file, LARGEST), &mut contents)?;
        self.put_take(take.label.id, &contents)
    }

    fn put_take(&self, id: Id, contents: &[u8]) -> io::Result<()> {
        // Until it has its name it has ours, so that whoever finds our work clears it
        // away.
        let mut ours = self.place.kept.clone().into_os_string();
        ours.push(format!(".{id}"));
        replace_private_as(Path::new(&ours), &self.take_path(id), contents)
    }

    #[must_use]
    pub fn has_take(&self, id: Id) -> bool {
        self.take_path(id).is_file()
    }

    /// Somebody has captured or discarded it.
    ///
    /// # Errors
    /// It could not be removed.
    pub fn forget_take(&self, id: Id) -> io::Result<()> {
        remove(&self.take_path(id))
    }

    /// One in this folder, as a record names it.
    #[must_use]
    pub fn kept_take(&self, label: Label) -> KeptTake {
        KeptTake::within(&self.folder, label)
    }

    fn take_path(&self, id: Id) -> PathBuf {
        path(&self.folder, id)
    }
}

fn path(folder: &Path, id: Id) -> PathBuf {
    folder.join(format!("{id}.take"))
}

/// The takes that a record names. `None` if any of them makes no sense: leaving it out
/// would give its recordings away.
pub(super) fn named(listed: Value, folder: &Path) -> Option<Vec<KeptTake>> {
    let labels: Vec<Label> = serde_json::from_value(listed).ok()?;
    let mut ids = BTreeSet::new();
    let are_apart = labels.iter().all(|label| ids.insert(label.id));
    let takes = labels
        .into_iter()
        .map(|label| KeptTake::within(folder, label));
    are_apart.then(|| takes.collect())
}

/// What is in the file of a take.
struct Decoded {
    before: Project,
    take: Project,
    /// With the song that they change. `None` if nobody can read them.
    passes: Option<(Vec<Pass>, Project)>,
}

fn decode(text: &str, id: Id) -> Result<Decoded, OpenError> {
    crate::json::check_names(text).map_err(|why| OpenError::Broken(why.into()))?;
    let Envelope {
        mut fields,
        mut songs,
    } = record(text).ok_or(OpenError::NotASong)?;
    if fields.get("format").and_then(Value::as_str) != Some(FORMAT) {
        return Err(OpenError::NotASong);
    }
    match fields.get("version").and_then(Value::as_u64) {
        Some(version) => OpenError::check_version(version)?,
        None => return Err(OpenError::NotASong),
    }
    if fields.get("id").and_then(Value::as_str) != Some(id.to_string().as_str()) {
        return Err(OpenError::NotASong);
    }
    let mut song = |name: &str| {
        let song = songs.remove(name).ok_or(OpenError::NotASong)?;
        Project::from_text(&song)
    };
    let (before, take) = (song("before")?, song("take")?);
    if !before.same_sources(&take) {
        return Err(OpenError::NotASong);
    }
    // Without them it is still a take.
    let passes = fields.remove("passes");
    let passes = passes.map_or(Some(vec![]), |all| serde_json::from_value(all).ok());
    let played_on = match songs.remove("played_on") {
        None => Some(before.clone()),
        Some(song) => Project::from_text(&song).ok(),
    };
    Ok(Decoded {
        passes: passes.zip(played_on),
        before,
        take,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unreadable_capture_marker_keeps_the_take_and_its_passes() {
        let recorded = Captured {
            recordings: [Id::new(), Id::new()].into(),
            clips: [Id::new()].into(),
        };
        let pass = OnePass {
            number: 3,
            length: Quarters::whole(4),
            milliseconds: 2_000,
            ran: 2_000,
            tracks: vec![],
            lost: None,
            is_whole: true,
            captured: Some(recorded.clone()),
        };
        let label = Label {
            id: Id::new(),
            played: 1,
            ran: Some(8_000),
            length: pass.length,
            milliseconds: 8_000,
            tracks: vec![],
            tapes: [Id::new()].into(),
            borrowed: ["a0".repeat(32)].into(),
            lost: None,
            refused: None,
            captured: Some(recorded),
            passes: vec![pass],
        };
        let file = serde_json::to_string(&label).unwrap();
        assert_eq!(serde_json::from_str::<Label>(&file).unwrap(), label);
        for broken in [
            serde_json::json!({"sounds":["identical"],"clips":[]}),
            serde_json::json!({"recordings":[true],"clips":[]}),
        ] {
            let mut fields = serde_json::to_value(&label).unwrap();
            fields["captured"] = broken.clone();
            fields["passes"][0]["captured"] = broken;
            let read = serde_json::from_value::<Label>(fields).unwrap();
            let mut kept = label.clone();
            kept.captured = None;
            kept.passes[0].captured = None;
            assert_eq!(read, kept);
        }
    }
}
