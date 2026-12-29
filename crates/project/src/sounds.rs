//! The sound files that a song plays, and where they are.

mod captured;
mod crossfade;
mod exact;
mod gain;
mod gap;
mod reading;
mod window;

pub use crossfade::Crossfade;
pub use exact::Exact;
pub use gain::sound_level;
pub use gap::Gap;
pub use reading::Reading;
pub use window::speed_reader;

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    ffi::OsStr,
    fs::{self, File},
    io::{self, ErrorKind},
    iter,
    path::{Component, Path, PathBuf},
};

use serde::{Deserialize, Deserializer, Serialize};
use timing::Quarters;

use crate::{
    Checked, Id, Project, Slot, SoundFile, beats, checked, document::Unknown, edit::one_line, file,
    number,
};

/// The folder beside a song that its sounds are in. Several songs can share it.
const FOLDER: &str = "Sounds";

/// The longest name of a file, in letters, without what is added to it.
const LONGEST: usize = 60;

/// How much of the hash is in the name of a file. That is enough for two sounds of one
/// name not to meet, and the whole hash decides in any case.
const DIGITS: usize = 8;

/// How often to look what is there if other files turn up while a sound is being copied.
const TRIES: usize = 3;

/// The furthest into a sound that a clip can begin, in frames. That is years.
const FURTHEST: u64 = 1 << 40;

/// A sound file. It is known by what is in it, and never changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sound {
    pub id: Id,
    /// What people call it.
    pub name: String,
    /// What it is called in the folder.
    pub file: String,
    /// SHA-256 of the whole file, in lower case.
    pub hash: String,
    /// How many frames it has in a second, how many in all, and how many channels.
    pub rate: u32,
    pub frames: u64,
    pub channels: u16,
    /// If it is a recording, where it is silent because nothing arrived, in order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lost: Vec<Gap>,
    /// The Capture and the output frame of this file's first sample.
    /// A guard for new links, never a position to read from the file.
    #[serde(
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub recorded: Option<(Id, i64)>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

/// A piece of a sound in a clip. It is heard until the next one begins or the clip is
/// over. It can follow a shared map. Two are equal if they sound the same.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Cut {
    /// Which cut of its clip it is. See [`Clip::numbered`](crate::Clip::numbered).
    #[serde(
        default,
        deserialize_with = "number::read",
        skip_serializing_if = "number::is_none"
    )]
    pub number: u32,
    /// Where in the clip it is heard first.
    #[serde(default, with = "beats")]
    pub at: Quarters,
    /// It isn't heard for longer than this.
    #[serde(
        default,
        with = "beats::if_any",
        skip_serializing_if = "Option::is_none"
    )]
    pub length: Option<Quarters>,
    /// What is missing from its beginning. It is as far along as if it had begun so much
    /// before.
    #[serde(default, with = "beats", skip_serializing_if = "usual")]
    pub offset: Quarters,
    pub reading: Reading,
    /// What goes on under its fade in.
    #[serde(
        rename = "join",
        default,
        deserialize_with = "there",
        skip_serializing_if = "Option::is_none"
    )]
    pub crossfade: Option<Box<Crossfade>>,
    #[serde(flatten)]
    pub unknown: Unknown,
}

impl Cut {
    /// Whether it can be played as it is. That is the same at every sample rate.
    pub(crate) fn plays<'a>(
        &self,
        find: &impl Fn(Id) -> Option<&'a Sound>,
        maps: &crate::anchors::Maps,
    ) -> bool {
        let has_end = |length| length > Quarters::ZERO && self.at.plus(length).is_ok();
        let has_time = self.at >= Quarters::ZERO && self.offset >= Quarters::ZERO;
        has_time
            && self.length.is_none_or(has_end)
            && Project::prepare_cut(self, 48_000, find, maps).is_some()
    }
}

/// Whoever writes the name of something says what it is. `null` is no end of a sound, and
/// must not turn into all the rest of it.
fn there<'de, D: Deserializer<'de>, T: Deserialize<'de>>(from: D) -> Result<Option<T>, D::Error> {
    T::deserialize(from).map(Some)
}

/// The file leaves out what goes without saying.
fn usual<T: Default + PartialEq>(value: &T) -> bool {
    value == &T::default()
}

/// Where a file with this name is for a song. `None` if that is somewhere else than in the
/// folder, which can only be a trick.
fn beside(song: &Path, file: &str) -> Option<PathBuf> {
    let mut parts = Path::new(file).components();
    let is_plain = matches!(
        (parts.next(), parts.next()),
        (Some(Component::Normal(name)), None) if name == OsStr::new(file)
    );
    let has_way = file.contains(['/', '\\', ':']);
    (is_plain && !has_way).then(|| song.with_file_name(FOLDER).join(file))
}

/// The name of a file without the start of its hash, if it has that, and how much of it.
fn own_name<'a>(stem: &'a str, hash: &str) -> (&'a str, usize) {
    let parts = stem.rsplit_once('-');
    let parts = parts.filter(|(_, end)| end.len() >= DIGITS && hash.starts_with(end));
    parts.map_or((stem, 0), |(own, end)| (own, end.len()))
}

impl Sound {
    /// One that was just read from a file of this name.
    #[must_use]
    pub fn new(called: &Path, hash: String, (rate, frames, channels): (u32, u64, u16)) -> Self {
        let name = called.file_stem().unwrap_or_default().to_string_lossy();
        let digits = hash.get(..DIGITS).unwrap_or(&hash);
        // Some systems can't have every letter in a name.
        let plain = |letter: char| {
            let is_plain = letter.is_alphanumeric() || " -_.()+#&'".contains(letter);
            if is_plain { letter } else { '_' }
        };
        // It can be one of ours, from another song.
        let (own, _) = own_name(&name, &hash);
        let name = Some(one_line(own)).filter(|name| !name.is_empty());
        let name = name.unwrap_or_else(|| "Sound".into());
        let short: String = name.chars().take(LONGEST).map(plain).collect();
        Self {
            id: Id::new(),
            file: format!("{}-{digits}.wav", short.trim_start_matches('.')),
            name,
            hash,
            rate,
            frames,
            channels,
            lost: vec![],
            recorded: None,
            unknown: Unknown::default(),
        }
    }

    /// Where it is for a song. `None` if the song says that it is somewhere else than in
    /// the folder, which can only be a trick.
    #[must_use]
    pub fn beside(&self, song: &Path) -> Option<PathBuf> {
        beside(song, &self.file)
    }

    /// Everything that its file can be called in the folder. The first is what the song
    /// says. If something else has that name, it gets twice as much of its hash.
    fn names(&self) -> impl Iterator<Item = String> {
        let stem = self.file.strip_suffix(".wav").unwrap_or(&self.file);
        let (own, digits) = own_name(stem, &self.hash);
        let more = iter::successors(Some((digits * 2).max(DIGITS)), |digits| Some(digits * 2));
        let more = more.map_while(|digits| self.hash.get(..digits));
        let more = more.map(move |digits| format!("{own}-{digits}.wav"));
        iter::once(self.file.clone()).chain(more)
    }

    /// Everywhere that it can be for a song, with where the song says first.
    pub fn places(&self, song: &Path) -> impl Iterator<Item = PathBuf> {
        self.names().filter_map(move |file| beside(song, &file))
    }

    /// The nearest frame of the file to one at another rate.
    pub(crate) fn frame_of(&self, frame: i64, rate: u32) -> u64 {
        let frame = u128::from(frame.unsigned_abs());
        let rate = u128::from(rate.max(1));
        let own = (frame * u128::from(self.rate) + rate / 2) / rate;
        u64::try_from(own).unwrap_or(0).min(self.frames)
    }
}

/// The file and the window of a reading at one sample rate.
type Source = (u64, Option<model::SoundWindow>);

/// A reader per file or region. The same reader can be part of
/// several different transitions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Playback {
    pub sources: BTreeSet<Source>,
    pub pairs: BTreeSet<(Source, Source)>,
}

impl Playback {
    pub fn insert(&mut self, cut: &model::Cut) {
        let key = (cut.sound, cut.window());
        self.sources.insert(key);
        if let Some(previous) = &cut.crossfade {
            let old = (previous.sound, previous.window);
            self.sources.insert(old);
            self.pairs.insert((key, old));
        }
    }
}

impl Project {
    #[must_use]
    pub fn sound(&self, id: Id) -> Option<&Sound> {
        self.sounds.iter().find(|sound| sound.id == id)
    }

    /// Resolve a batch once against the library. A small one is quicker
    /// to search directly. As with `sound()`, the first match wins.
    pub fn sound_index<'a>(&'a self) -> impl Fn(Id) -> Option<&'a Sound> {
        let known = (self.sounds.len() > 64).then(|| {
            self.sounds
                .iter()
                .rev()
                .map(|sound| (sound.id, sound))
                .collect::<HashMap<_, _>>()
        });
        move |id| match &known {
            None => self.sound(id),
            Some(files) => files.get(&id).copied(),
        }
    }

    /// Resolve many cuts against one index, keeping the file for each reading.
    pub fn prepare_cuts<'a>(
        &'a self,
        rate: u32,
    ) -> impl Fn(&Cut) -> Option<(model::Cut, &'a Sound)> {
        let find = self.sound_index();
        let maps = crate::anchors::index(&self.maps);
        move |cut| Self::prepare_cut(cut, rate, &find, &maps)
    }

    /// Call the files of sounds something else.
    pub fn move_sounds(&mut self, moved: &[(Id, String)]) {
        for (id, file) in moved {
            // Whatever is not changed stays shared.
            let Some(at) = self.sounds.iter().position(|sound| sound.id == *id) else {
                continue;
            };
            if self.sounds[at].file != *file {
                self.sounds[at].file.clone_from(file);
            }
        }
    }

    /// Files whose original samples are needed. Either side of a
    /// crossfade can be the last remaining use of a recording.
    #[must_use]
    pub fn sped_sounds(&self) -> BTreeSet<Id> {
        let sped =
            |reading: &&Reading| reading.map.is_some() || reading.speed != model::Speed::NORMAL;
        let sped = self.readings().filter(sped);
        sped.chain(self.samples())
            .map(|reading| reading.sound)
            .collect()
    }

    /// The sounds that a clip or a sampler plays.
    pub fn heard_sounds(&self) -> impl Iterator<Item = &Sound> {
        // A direct search wins for small libraries, and costs nothing for a song
        // with no sounds. In a large one, walk the cuts just once.
        const DIRECT: usize = 64;
        let files = || {
            self.readings()
                .chain(self.samples())
                .map(|reading| reading.sound)
        };
        let heard = (self.sounds.len() > DIRECT).then(|| {
            let mut ids = HashSet::with_capacity(self.sounds.len());
            ids.extend(files());
            ids
        });
        self.sounds.iter().filter(move |sound| match &heard {
            Some(ids) => ids.contains(&sound.id),
            None => files().any(|id| id == sound.id),
        })
    }

    /// The sounds that each track has in its clips, whether they are placed or can be
    /// launched there.
    #[must_use]
    pub fn sounds_by_track(&self) -> Vec<BTreeSet<Id>> {
        self.cuts_by_track(|files: &mut BTreeSet<_>, cut| files.extend(cut.files()))
    }

    fn cuts_by_track<T: Default>(&self, add: impl Fn(&mut T, &Cut)) -> Vec<T> {
        // The same clip can be in every scene and in thousands of
        // placements. Prepare its cuts once on each track that plays it.
        let mut seen = vec![usize::MAX; self.clips.len()];
        let mut pads = vec![Vec::new(); self.tracks.len()];
        for (track, clip) in self.pads().pairs() {
            pads[track].push(clip.get());
        }
        let tracks = self.tracks.iter().enumerate();
        let heard = tracks.map(|(at, track)| {
            let launched = self
                .scenes
                .iter()
                .filter_map(|row| match row.slots.get(at) {
                    Some(Slot::Clip(clip)) => Some(*clip),
                    _ => None,
                });
            let placed = track.placements.iter().map(|placed| placed.clip);
            let of = |clip: u32| {
                let i = clip as usize;
                let seen = seen.get_mut(i)?;
                if *seen == at {
                    return None;
                }
                *seen = at;
                Some(&self.clips[i].sounds)
            };
            let cuts = placed
                .chain(launched)
                .chain(pads[at].iter().copied())
                .filter_map(of)
                .flatten();
            let mut table = T::default();
            for cut in cuts {
                add(&mut table, cut);
            }
            table
        });
        heard.collect()
    }

    /// Which files and prepared regions each track can play, including slots.
    #[must_use]
    pub fn playback_by_track(&self, rate: u32) -> Vec<BTreeSet<Source>> {
        self.reels_by_track(rate)
            .into_iter()
            .map(|table| table.sources)
            .collect()
    }

    /// Include each pair of file positions that can sound together.
    #[must_use]
    pub fn reels_by_track(&self, rate: u32) -> Vec<Playback> {
        let prepare = self.prepare_cuts(rate);
        self.cuts_by_track(|table: &mut Playback, cut| {
            if let Some((cut, _)) = prepare(cut) {
                table.insert(&cut);
            }
        })
    }

    /// A piece of one as it is played at a sample rate.
    #[must_use]
    pub fn cut(&self, cut: &Cut, rate: u32) -> Option<model::Cut> {
        Some(self.prepare_cuts(rate)(cut)?.0)
    }

    pub(crate) fn prepare_cut<'a>(
        cut: &Cut,
        rate: u32,
        find: &impl Fn(Id) -> Option<&'a Sound>,
        maps: &crate::anchors::Maps,
    ) -> Option<(model::Cut, &'a Sound)> {
        let sound = find(cut.reading.sound)?;
        let (from, window, follow) = cut.reading.prepare(sound, rate, maps)?;
        let crossfade = if let Some(other) = &cut.crossfade {
            if cut.reading.fade_in == Exact::ZERO {
                return None;
            }
            let file = find(other.reading.sound)?;
            Some(std::sync::Arc::new(other.resolve(file, rate, maps)?))
        } else {
            None
        };
        Some((
            model::Cut {
                crossfade,
                window: window.map(Into::into),
                follow,
                sound: sound.id.get(),
                from,
                at: cut.at,
                length: cut.length,
                offset: cut.age_offset()?,
            },
            sound,
        ))
    }
}

/// What has become of the sounds of a song that is about to be saved.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gathered {
    /// Those whose file is called something else from now on, because another file has
    /// the name that it had. See [`Project::move_sounds`].
    pub moved: Vec<(Id, String)>,
    /// The names of those that are not there, each with why.
    pub left: Vec<(String, String)>,
}

/// Put sounds beside a song, before it is saved there. Each comes with where else it
/// could be. What is there already is read if nobody has done that yet, and is never
/// changed, whatever it is. So this can take its time, and needs nothing of the song.
#[must_use]
pub fn gather(sounds: &[(Sound, Vec<PathBuf>)], song: &Path, checked: &Checked) -> Gathered {
    let mut gathered = Gathered::default();
    for (sound, places) in sounds {
        match bring(sound, places, song, checked) {
            Ok(file) if file == sound.file => {}
            Ok(file) => gathered.moved.push((sound.id, file)),
            Err(why) => gathered.left.push((sound.name.clone(), why)),
        }
    }
    gathered
}

/// Have one sound beside a song. Returns what its file is called there.
fn bring(
    sound: &Sound,
    places: &[PathBuf],
    song: &Path,
    checked: &Checked,
) -> Result<String, String> {
    let folder = song.with_file_name(FOLDER);
    if fs::symlink_metadata(&folder).is_ok() && !folder.is_dir() {
        return Err(format!("{FOLDER} is not a folder"));
    }
    if sound.beside(song).is_none() {
        return Err("its name can't be used".into());
    }
    let mut taken = None;
    for file in sound.names() {
        let Some(there) = beside(song, &file) else {
            continue;
        };
        match bring_to(&there, sound, places, checked) {
            Brought::There => return Ok(file),
            Brought::Taken(why) => taken = Some(why),
            Brought::Nothing(why) => {
                let why = why.or(taken);
                return Err(why.unwrap_or_else(|| "it isn't there any more".into()));
            }
        }
    }
    Err(taken.unwrap_or_default())
}

/// What has become of one name.
enum Brought {
    /// The sound is there.
    There,
    /// Something else is, and why it isn't the sound.
    Taken(String),
    /// Nothing is there, because the sound is nowhere, or why else.
    Nothing(Option<String>),
}

/// Have a sound at this very place, or find out why not.
fn bring_to(there: &Path, sound: &Sound, places: &[PathBuf], checked: &Checked) -> Brought {
    'again: for _ in 0..TRIES {
        match fs::symlink_metadata(there) {
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Brought::Nothing(Some(error.to_string())),
            Ok(_) => {
                return match checked.hash_of(there) {
                    Ok(hash) if hash == sound.hash => Brought::There,
                    Ok(_) => Brought::Taken("the file has something else in it now".into()),
                    Err(error) => Brought::Taken(error.to_string()),
                };
            }
        }
        let mut why = None;
        for from in places {
            // It would be copied for nothing.
            if checked.known(from).is_some_and(|hash| hash != sound.hash) {
                continue;
            }
            match copy(from, there, &sound.hash) {
                Ok(Some(file)) => {
                    checked.remember(there, &file, &sound.hash);
                    return Brought::There;
                }
                // Somebody else was quicker, and it can be the same sound.
                Ok(None) => continue 'again,
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => why = Some(error.to_string()),
            }
        }
        return Brought::Nothing(why);
    }
    Brought::Taken("other files come and go under its name".into())
}

/// Copy a sound, if it is still the same. There is never half of one under its name, and
/// it never takes the place of anything: if there is something by then, this returns
/// `None`.
fn copy(from: &Path, to: &Path, hash: &str) -> io::Result<Option<SoundFile>> {
    let length = checked::length(&fs::metadata(from)?)?;
    let folder = to.parent().ok_or(ErrorKind::InvalidInput)?;
    fs::create_dir_all(folder)?;
    let part = file::part(to);
    // On Windows a flush needs write access. A filesystem copy can also
    // inherit a read-only flag from the original.
    #[cfg(windows)]
    let prepared = {
        let mut source = File::open(from)?;
        let mut file = File::create_new(&part)?;
        // Let the write time settle before taking the reader's stamp.
        let written = io::copy(&mut source, &mut file).and_then(|_| sound::make_last(&file));
        drop(file);
        written.and_then(|()| File::open(&part))
    };
    #[cfg(not(windows))]
    let prepared = fs::copy(from, &part).and_then(|_| File::open(&part));
    let checked = prepared.and_then(|file| {
        #[cfg(not(windows))]
        sound::make_last(&file)?;
        let file = SoundFile::from_file(file, Checked::LARGEST)?;
        if file.length() != length || file.digest()? != hash {
            return Err(io::Error::other(checked::CHANGED));
        }
        Ok(file)
    });
    let copied = checked.and_then(|file| {
        if fs::symlink_metadata(to).is_ok() {
            return Ok(None);
        }
        fs::rename(&part, to)?;
        Ok(Some(file))
    });
    if !matches!(copied, Ok(Some(_))) {
        // There is nothing in it that is not also where it came from.
        let _already_gone = fs::remove_file(&part);
    }
    copied
}

/// `WebAssembly` has no files to try this on.
#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    /// Somebody else can put a file there while this one is being copied.
    #[test]
    fn a_copy_never_takes_the_place_of_a_file() {
        let folder = std::env::temp_dir().join(format!("copying-{}", std::process::id()));
        fs::create_dir_all(&folder).expect("there is room");
        let (from, to) = (folder.join("from"), folder.join("to"));
        fs::write(&from, "one").expect("there is room");
        fs::write(&to, "two").expect("there is room");
        // As `shasum` has it.
        let one = "7692c3ad3540bb803c020b3aee66cd8887123234ea0c6e7143c0add73ff431ed";
        assert!(matches!(copy(&from, &to, one), Ok(None)));
        assert_eq!(fs::read_to_string(&to).ok().as_deref(), Some("two"));
        let count = || fs::read_dir(&folder).map(Iterator::count).ok();
        assert_eq!(count(), Some(2), "nothing half done is left");
        fs::remove_file(&to).expect("it is ours");
        assert!(matches!(copy(&from, &to, one), Ok(Some(_))));
        assert_eq!(fs::read_to_string(&to).ok().as_deref(), Some("one"));
        assert_eq!(count(), Some(2));
        fs::remove_dir_all(&folder).expect("it is ours");
    }
}

#[cfg(test)]
mod links {
    use crate::{Clip, Cut, Placement, Project, Row, Slot, Track};
    use std::cell::Cell;
    use timing::Quarters;

    #[test]
    fn a_clip_is_looked_up_once_per_track_including_its_slots() {
        let length = Quarters::whole(4);
        let cuts = vec![Cut::default(), Cut::default()];
        let clip = Clip {
            length,
            sounds: cuts,
            ..Clip::default()
        };
        let placements = (0..256)
            .map(|i| Placement {
                at: Quarters::whole(4 * i),
                length,
                ..Placement::default()
            })
            .collect();
        let track = Track {
            placements,
            ..Track::default()
        };
        let row = Row {
            slots: vec![Slot::Clip(0), Slot::Clip(0)],
            ..Row::default()
        };
        let project = Project {
            clips: vec![clip].into(),
            tracks: vec![track, Track::default()].into(),
            scenes: vec![row].into(),
            ..Project::default()
        };
        let visits = Cell::new(0);
        let known = project.cuts_by_track(|(): &mut (), _| {
            visits.set(visits.get() + 1);
        });
        assert_eq!(known.len(), 2);
        assert_eq!(visits.get(), 4);
    }
}
