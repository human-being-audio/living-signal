//! Capture a rack's state once. Disk work continues away from the
//! player, with no borrow of an engine, plugin worker or undo step.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    thread,
    time::Duration,
};

use project::{Edit, Id, Memory, Project, RackEdit, RackPreset};

use super::{About, Studio, files::about, inputs::Folder, plugins::RECALL};
use crate::{
    Condition,
    export::{Record, Records},
    library::Offline,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RackFile {
    Save {
        rack: Id,
        path: PathBuf,
    },
    /// Choose a track or a chain. None adds a track.
    Load {
        on: Option<Id>,
        path: PathBuf,
    },
}

impl RackFile {
    fn path(&self) -> &Path {
        match self {
            Self::Save { path, .. } | Self::Load { path, .. } => path,
        }
    }
}

/// Which rack to show, or which connections to make again.
#[derive(Debug, PartialEq, Eq)]
pub enum RackResult {
    Saved {
        rack: Id,
        path: PathBuf,
        left: Vec<String>,
        stored: Vec<String>,
    },
    Loaded {
        rack: Id,
        on: Option<Id>,
        path: PathBuf,
    },
}

#[derive(Default)]
pub(super) struct Files {
    job: Option<Job>,
    pub(super) result: Option<RackResult>,
}

struct Job {
    file: RackFile,
    opened: u64,
    edits: u64,
    rate: u32,
    folder: Option<PathBuf>,
    answer: Receiver<Result<Answer, String>>,
}

enum Answer {
    Read {
        preset: RackPreset,
        records: Records,
        made: Option<Folder>,
    },
    Written {
        left: Vec<String>,
        stored: Vec<String>,
    },
}

#[derive(Default)]
struct Snapshot {
    memories: HashMap<u64, Memory>,
    stored: Vec<String>,
}

impl Snapshot {
    fn write(
        self,
        project: &Project,
        rack: Id,
        path: &Path,
        sounds: &Offline,
    ) -> Result<Answer, String> {
        let (preset, left) =
            project.rack_with_samples(rack, &self.memories, |file| sounds.for_rack(file))?;
        preset.save(path).map_err(|why| why.to_string())?;
        Ok(Answer::Written {
            left,
            stored: self.stored,
        })
    }
}

fn read(path: &Path, sounds: &Offline, rate: u32, folder: Option<&Path>) -> Result<Answer, String> {
    let preset = RackPreset::open(path).map_err(|why| why.to_string())?;
    let made = if folder.is_none() && !preset.samples().is_empty() {
        Folder::passing()
    } else {
        None
    };
    let folder = folder.or_else(|| made.as_ref().map(Folder::path));
    let records = Record::unpack(&preset, folder, rate, sounds)?;
    Ok(Answer::Read {
        preset,
        records,
        made,
    })
}

impl Studio {
    /// The file which is being read or written.
    #[must_use]
    pub fn rack_file(&self) -> Option<&RackFile> {
        self.presets.job.as_ref().map(|job| &job.file)
    }

    /// The most recent refused rack file operation.
    #[must_use]
    pub fn rack_file_problem(&self) -> Option<&str> {
        self.problems.of(About::Editing, "rack file")
    }

    /// A completed action can be announced once in the window.
    pub fn take_rack_result(&mut self) -> Option<RackResult> {
        self.presets.result.take()
    }

    fn rack_snapshot(&mut self, id: Id) -> Result<Snapshot, String> {
        let mut snapshot = Snapshot::default();
        let mut running = vec![];
        for d in self.project().rack_devices(id)? {
            if !d.is_plugin() {
                continue;
            }
            let name = d
                .settings
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or("Plugin")
                .chars()
                .take(80)
                .filter(|c| !c.is_control())
                .collect::<String>();
            let Some(number) = d.plugged() else {
                snapshot.stored.push(name);
                continue;
            };
            match self.rack.condition(number) {
                Condition::Running => running.push((number, name)),
                Condition::Starting => return Err(format!("Wait until {name} has started")),
                Condition::Missing | Condition::Stopped(_) => {
                    if let Some(memory) = self.memories.get(&number) {
                        snapshot.memories.insert(number, memory.clone());
                    }
                    snapshot.stored.push(name);
                }
            }
        }
        if !running.is_empty() {
            let numbers: Vec<_> = running.iter().map(|(n, _)| *n).collect();
            let (answers, silent) = self.rack.snapshot_of(&numbers, RECALL);
            snapshot.memories.extend(answers);
            for (number, name) in running {
                if silent.contains(&number) || !snapshot.memories.contains_key(&number) {
                    return Err(format!(
                        "{name} did not return its settings. The rack was not saved."
                    ));
                }
            }
        }
        Ok(snapshot)
    }

    pub(super) fn start_rack_file(&mut self, file: RackFile) {
        if self.presets.job.is_some() {
            self.rack_failure("Wait for the other rack file to finish");
            return;
        }
        self.problems.forget_of(About::Editing, "rack file");
        self.presets.result = None;
        let path = file.path().to_owned();
        let rate = self.sample_rate();
        let folder = self.inputs.folder.as_ref().map(|f| f.path().to_owned());
        let sounds = self.library.offline(self.project(), self.path.as_deref());
        let started = match file {
            RackFile::Save { rack, .. } => {
                self.listen();
                let snapshot = match self.rack_snapshot(rack) {
                    Ok(snapshot) => snapshot,
                    Err(why) => {
                        self.rack_failure(&why);
                        return;
                    }
                };
                let project = self.project().clone();
                start(move || snapshot.write(&project, rack, &path, &sounds))
            }
            RackFile::Load { .. } => {
                let into = folder.clone();
                start(move || read(&path, &sounds, rate, into.as_deref()))
            }
        };
        let answer = match started {
            Ok(answer) => answer,
            Err(error) => {
                self.rack_failure(&about(file.path(), &error));
                return;
            }
        };
        self.presets.job = Some(Job {
            file,
            opened: self.opened,
            edits: self.edits,
            rate,
            folder,
            answer,
        });
    }

    fn rack_failure(&mut self, why: &str) {
        self.problems.say_of(About::Editing, "rack file", why);
    }

    pub(super) fn hear_rack_file(&mut self) {
        self.complete_rack_file(Duration::ZERO);
    }

    /// Stop polls the worker. Discard a pending read first when leaving the song.
    pub(super) fn cancel_rack_load(&mut self) {
        self.presets
            .job
            .take_if(|job| matches!(job.file, RackFile::Load { .. }));
    }

    pub(super) fn leave_rack_file(&mut self) {
        if matches!(self.rack_file(), Some(RackFile::Save { .. })) {
            self.complete_rack_file(super::saving::LEAVING);
        }
        self.presets.job = None;
    }

    fn complete_rack_file(&mut self, patience: Duration) {
        let Some(job) = self.presets.job.as_ref() else {
            return;
        };
        let result = match job.answer.recv_timeout(patience) {
            Ok(result) => result,
            Err(RecvTimeoutError::Timeout) => return,
            Err(RecvTimeoutError::Disconnected) => Err("the rack file worker stopped".into()),
        };
        let Some(job) = self.presets.job.take() else {
            return;
        };
        self.news += 1;
        self.problems.forget_of(About::Editing, "rack file");
        if self.opened != job.opened && matches!(job.file, RackFile::Load { .. }) {
            return;
        }
        let answer = match result {
            Ok(answer) => answer,
            Err(why) => {
                self.rack_failure(&about(job.file.path(), &why));
                return;
            }
        };
        match (job.file, answer) {
            (RackFile::Save { rack, path }, Answer::Written { left, stored }) => {
                self.presets.result = Some(RackResult::Saved {
                    rack,
                    path,
                    left,
                    stored,
                });
            }
            (
                RackFile::Load { on, path },
                Answer::Read {
                    preset,
                    mut records,
                    made,
                },
            ) => {
                let moved = job.folder.as_deref() != self.inputs.folder.as_ref().map(Folder::path);
                if job.edits != self.edits
                    || !records.is_empty() && (moved || job.rate != self.sample_rate())
                {
                    self.rack_failure("The song changed before the rack was ready. Load it again.");
                    return;
                }
                let before: HashSet<_> = racks(self.project()).collect();
                if self.with_records(&mut records, |studio| {
                    studio.apply(&Edit::Rack(RackEdit::Recall { on, preset }));
                }) {
                    if let Some(folder) = made {
                        self.inputs.folder = Some(folder);
                    }
                    let new = racks(self.project()).find(|id| !before.contains(id));
                    self.presets.result = new.map(|rack| RackResult::Loaded { rack, on, path });
                }
            }
            _ => self.rack_failure("The rack file worker returned the wrong file"),
        }
    }
}

fn racks(song: &Project) -> impl Iterator<Item = Id> {
    song.strips()
        .flat_map(|s| &s.devices)
        .filter(|d| d.is_rack())
        .map(|d| d.id)
}

fn start(
    work: impl FnOnce() -> Result<Answer, String> + Send + 'static,
) -> std::io::Result<Receiver<Result<Answer, String>>> {
    let (tell, answer) = channel();
    thread::Builder::new()
        .name("Rack file".into())
        .spawn(move || {
            let _left = tell.send(work());
        })?;
    Ok(answer)
}

#[test]
fn only_a_song_that_stays_open_receives_a_ready_rack() {
    use crate::{Command, Rehearsal};
    use project::{Device, Layer, racks::EFFECT};

    // Put a valid answer in the channel before the studio polls it.
    let ready = || {
        let mut song = Project::default();
        let rack = Device::rack(EFFECT, vec![Layer::new("Colour")]);
        let id = rack.id;
        song.master.devices.push(rack);
        let (preset, _) = song.rack_preset(id, &HashMap::new()).unwrap();
        let room = Rehearsal::default();
        let mut s = Studio::new(Project::default(), Box::new(room.clone()));
        let (send, answer) = channel();
        s.presets.job = Some(Job {
            file: RackFile::Load {
                on: None,
                path: "Colour.rack".into(),
            },
            opened: s.opened,
            edits: s.edits,
            rate: s.sample_rate(),
            folder: None,
            answer,
        });
        send.send(Ok(Answer::Read {
            preset,
            records: Records::new(),
            made: None,
        }))
        .unwrap();
        (s, room)
    };
    let (mut open, _) = ready();
    open.act(Command::Stop);
    assert!(matches!(
        open.take_rack_result(),
        Some(RackResult::Loaded { .. })
    ));
    assert_eq!(open.project().tracks.len(), 1);
    assert!(open.undo_name().is_some());

    let (mut changing, room) = ready();
    let opened = changing.opened;
    changing.act(Command::Play);
    room.wait(48_000);
    assert!(changing.is_playing());
    changing.act(Command::New);
    assert_eq!(changing.take_rack_result(), None);
    room.wait(9_600);
    changing.look();
    assert_ne!(changing.opened, opened);
    assert!(changing.project().tracks.is_empty());
    assert_eq!(changing.undo_name(), None);
    assert!(!changing.is_unsaved());

    let (mut closing, _) = ready();
    let before = closing.project().clone();
    closing.close();
    assert_eq!(closing.take_rack_result(), None);
    assert_eq!(closing.project(), &before);
    assert_eq!(closing.undo_name(), None);
    assert!(!closing.is_unsaved());
}
