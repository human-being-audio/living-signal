mod answers;
mod automation;
mod bouncing;
mod buffer;
mod edits;
mod files;
mod finding;
mod graph;
mod inputs;
mod latest;
mod lost;
mod making;
mod metronome;
mod originals;
mod pad;
mod passes;
mod pitch;
mod playing;
mod plugins;
mod presets;
mod saving;
mod shelf;
mod sounds;
mod takes;
mod transients;

use std::{
    collections::HashMap,
    fmt,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, Sender},
    },
    time::Instant,
};

pub(crate) use graph::built;
use graph::for_stage;
use headless::Traces;
use project::{Checked, Does, Edit, History, Id, Memory, Onto, Project};
use timing::{Latency, Pulse, Quarters};

pub use automation::{Automation, Touch};
pub use bouncing::BouncedSelection;
use bouncing::Bouncing;
use buffer::Request;
pub use buffer::{AudioHealth, Buffer};
pub use finding::{
    Audition, AuditionPhrase, Candidate, Catalog, SampleDraft, Sampling, SoundChoice,
};
pub(crate) use finding::{Pick, Speaker};
pub use inputs::Choice;
use inputs::Inputs;
use lost::Looking;
use making::Making;
use metronome::Metronome;
pub use pad::{Pad, PadControl};
pub use passes::Pass;
use passes::{Chosen, Cutting};
pub use pitch::{Pitch, PitchSearch};
pub use presets::{RackFile, RackResult};
use shelf::Shelf;
pub use takes::{Takes, Uncaptured};
pub use transients::{SliceBy, SliceDraft, SliceMark, Transient, Transients};

use crate::{
    Controller, Destination, Gesture, Input, Listener, Now, Output, Show, Sounds,
    export::{Export, Exported},
    keeper::Keeper,
    library::Library,
    problems::{About, Problems},
    rack::{NoRack, Press, Rack},
    show::{Ask, Loudest, Reply, Told},
};

/// Everything that can be asked of a studio.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Pad(Pad),
    /// Ask for a different number of frames at rest.
    Buffer(Buffer),
    /// Play somewhere else, at rest.
    Output(Destination),
    /// Play from the start that was chosen.
    Play,
    Stop,
    /// Play or stop, whichever it isn't doing.
    PlayOrStop,
    /// Choose where it starts the next time. A song that is playing plays on.
    StartAt(Quarters),
    /// Choose where it starts, and play from there at once.
    PlayFrom(Quarters),
    Perform(Gesture),
    /// Choose how long to override one lane.
    Mode {
        lane: Id,
        mode: Automation,
    },
    /// Pull a control that was taken in hand during playback.
    Touch {
        hand: Touch,
        value: f64,
    },
    Lift(Touch),
    /// Undo only what this hand still owns.
    CancelTouch(Touch),
    /// Give a lane, or all lanes, back to the song. Disarm Write too.
    Return(Option<Id>),
    /// Write what was just played into the Arrangement.
    Capture,
    /// Click along with the song on every beat, for whoever plays and nobody else.
    Metronome(bool),
    /// Write one of the [`Studio::takes`] into the Arrangement.
    CaptureTake(Id),
    /// Write one pass of a loop into the Arrangement, by the id of its take and its own
    /// number. The take stays in the list with all of its passes.
    CapturePass {
        take: Id,
        pass: u64,
    },
    /// Undo brings it back until the song is closed. Then its recordings go.
    DiscardTake(Id),
    /// Discard all of them.
    DiscardTakes,
    /// Have a track listen to an input, or to none. While the song plays, what comes in
    /// is recorded for the next `Capture`.
    Listen {
        track: usize,
        choice: Option<Choice>,
    },
    /// Hear an already chosen input through the devices of its track.
    Monitor {
        track: usize,
        on: bool,
    },
    Nudge {
        track: usize,
        microseconds: i64,
    },
    /// Set the speed of the tempo point that is in force where the song is.
    Tempo(Quarters),
    /// Give a setting of a plugin a control, which starts where it is now. One that
    /// has a control keeps it.
    Automate {
        track: usize,
        device: usize,
        /// The plugin's own number for it.
        setting: u32,
    },
    /// Turn a control, in what it counts in. While the song plays that is a gesture
    /// like any other. Otherwise it changes the step of its lane that is in force
    /// where the song would start.
    Turn {
        control: usize,
        value: f64,
    },
    Edit(Edit),
    /// Read a sound file, and put it here once it is read.
    AddSound {
        path: PathBuf,
        onto: Onto,
    },
    /// Look in a folder chosen by the player.
    FindSounds(PathBuf),
    /// Begin at this thousandth of the file, away from the song.
    Audition {
        file: SoundChoice,
        from: u16,
    },
    StopAudition,
    HearPhrase(AuditionPhrase),
    /// Choose, audition or apply a sample on the keys.
    Sample(Sampling),
    /// Recheck this choice before putting it in the song.
    AddFound {
        file: SoundChoice,
        onto: Onto,
    },
    /// Hear an edit of the mix or a device setting while it is turned.
    /// Editing it, or trying what is there already, ends that.
    Try(Edit),
    /// Press a pad that does this. A fader needs a knob, and stays as it is.
    Press(Does),
    Undo,
    Redo,
    /// Begin a song with nothing in it. Like `Open`, it waits until the one that is open
    /// is safe.
    New,
    Open(PathBuf),
    Save,
    SaveAs(PathBuf),
    /// Save or load one independent sound.
    RackFile(RackFile),
    /// Render the Arrangement into a new folder in this one: the mix, and a file
    /// for each track. An export that is under way is stopped.
    Export(PathBuf),
    StopExport,
    /// Replace the selected placements with a source recording per track.
    Bounce(Vec<(usize, project::Placement)>),
    StopBounce,
    /// The next pad or knob to be touched will do this. `None` changes nothing.
    Learn(Option<Does>),
    /// No pad or knob does this any more.
    Unmap(Does),
    /// Keys that nothing is mapped to play this track.
    PlayOn(Option<usize>),
    /// Show what a plugin draws, in a window of its own.
    ShowPlugin {
        track: usize,
        device: usize,
    },
    /// Try a plugin again that has stopped.
    StartAgain {
        track: usize,
        device: usize,
    },
    /// Look for plugins that are new here or did not work.
    FindPlugins,
    /// The first of the problems has been seen. If there is none, where the last export
    /// went has been.
    Dismiss,
    /// Where the last export went has been seen.
    DismissExport,
}

/// Somewhere to play.
pub trait Venue {
    fn sample_rate(&self) -> u32;

    /// The request for both sides of the next stream.
    fn buffer(&self) -> Buffer {
        Buffer::default()
    }

    /// The old streams have been asked to close. Start the new ones
    /// only once they have let go of the device.
    fn set_buffer(&mut self, _buffer: Buffer) {}

    fn audio_health(&self) -> AudioHealth {
        AudioHealth::default()
    }

    /// The next to begin can be somewhere else, or at another sample rate. This is
    /// asked right before that.
    fn look_again(&mut self) {}

    /// The outputs that there are now. Asking doesn't open any.
    fn outputs(&self) -> Vec<Output> {
        vec![]
    }

    /// Where the sound was asked to go.
    fn output(&self) -> Destination {
        Destination::System
    }

    /// As for [`Self::set_buffer`].
    fn set_output(&mut self, _output: Destination) {}

    /// Where it goes, as of the last time that this looked again. If what was asked
    /// for isn't there, that is the output of the system.
    fn goes_to(&self) -> Destination {
        self.output()
    }

    /// The inputs that there are now. Asking doesn't open any.
    fn inputs(&self) -> Vec<Input> {
        vec![]
    }

    /// Listen to one, until what is returned is dropped. This may not wait for it to
    /// open, which can take as long as somebody needs to allow it.
    fn listen(&mut self, _input: &str) -> Listener {
        Listener::never("there are no inputs here")
    }

    /// How many bytes there is room for where a file is, if that is known.
    fn room(&self) -> fn(&Path) -> Option<u64> {
        |_| None
    }

    /// What has to be free before the files of a take or an export are made. Nothing, except
    /// in a rehearsal where somebody wants to see what happens until they are there.
    fn files(&self) -> Option<Arc<Mutex<()>>> {
        None
    }

    /// Step `show` every few milliseconds until it is over, and send `sounds` to
    /// be heard meanwhile. Neither may wait for the caller. It goes on for as long
    /// as a project is open, whether or not the song plays.
    fn begin(&mut self, show: Show, sounds: Sounds);
}

/// How a slot in the Launcher looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Empty,
    /// It can be launched.
    Ready,
    Playing,
    Queued {
        at: Quarters,
        held: bool,
    },
    /// Its track will stop, or this slot will stop it.
    Stopping {
        at: Quarters,
        held: bool,
    },
}

/// The line to a show that is running.
struct Line {
    asks: Sender<Ask>,
    replies: Receiver<Reply>,
    told: Arc<Mutex<Told>>,
    /// It was opened because somebody played, who has to know if that fails.
    is_wanted: bool,
    /// It has the devices of the song as it is now.
    is_ready: bool,
    /// It was last told that some plugin is shown.
    is_showing: bool,
    /// What the last run was started with.
    first: Option<Gesture>,
    /// The last working request, until the first callback arrives.
    retry: Option<Request>,
    /// A stopped run can still be handing back its take.
    stopping: Option<u64>,
    /// A song that can replace this one only once that reply has arrived. A new one is
    /// in no file yet.
    opening: Option<(Option<files::Original>, Box<project::Opened>)>,
}

/// A project, and whatever is being done with it.
pub struct Studio {
    history: History,
    // Keep the source for relative sounds even if Save must ask where to go.
    path: Option<PathBuf>,
    revision: Option<project::SongRevision>,
    venue: Box<dyn Venue>,
    /// While a change is pending or refused, the song and the workers
    /// continue to use the rate they had before the request.
    held_rate: Option<u32>,
    on: Option<Line>,
    /// It has been opened once. If it goes away while nobody plays, it is only
    /// opened again for the next one who does.
    has_opened: bool,
    /// The number of the run that is under way, or 0, and of the last one.
    run: u64,
    last_run: u64,
    /// Do not repeat a warning the player dismissed during this run.
    warned_run: Option<u64>,
    /// Remember a cleanup warning even after the player dismisses it.
    said_cleanup: Option<&'static str>,
    modes: HashMap<Id, Automation>,
    sounds: bool,
    now: Option<Now>,
    /// The beat it starts from.
    start: Quarters,
    metronome: Metronome,
    /// How the song goes at the sample rate that there is.
    pulse: Option<Pulse>,
    /// The slowest that the devices of this run have room for, if that matters.
    slowest: Option<Quarters>,
    levels: Loudest,
    traces: Traces,
    /// The fader that a knob turned last, when, and how many edits there had
    /// been by then.
    turned: Option<(Does, Instant, u64)>,
    editor_turn: Option<(u64, u64)>,
    edits: u64,
    controller: Controller,
    keeper: Option<Keeper>,
    export: Option<Export>,
    bouncing: Option<Bouncing>,
    bounced: Option<BouncedSelection>,
    /// Where the last export went.
    exported: Option<Exported>,
    /// The news that the keeper has.
    kept: u64,
    /// What was played by hand in earlier runs and isn't captured.
    takes: Shelf,
    /// A compatible project for Undo if an edit removed a destination.
    take_base: Option<Arc<Project>>,
    /// A take that needs files before it is in the song.
    making: Option<Making>,
    /// Runs whose passes are not there yet.
    cutting: Vec<Cutting>,
    looking: Looking,
    inputs: Inputs,
    problems: Problems,
    news: u64,
    opened: u64,
    latencies: Vec<Vec<(String, Latency)>>,
    names: Vec<Vec<(String, Latency)>>,
    missing: Vec<(usize, usize)>,
    rack: Box<dyn Rack>,
    library: Library<sounds::Target>,
    pitch: latest::Latest,
    finder: finding::Finder,
    /// The sound files that somebody has read or written since the program began. Whoever
    /// writes one tells it, and then saving doesn't read it again.
    checked: Checked,
    saving: Option<saving::Saving>,
    presets: presets::Files,
    /// What each plugin remembers, by its number. That is kept apart from the
    /// steps to undo, so that undoing a note turns nobody's knobs.
    memories: HashMap<u64, Memory>,
    /// Some of that is not on disk yet.
    is_turned: bool,
    /// The number of the next plugin.
    next: u64,
    presses: Vec<Press>,
    /// How often each plugin had been late when the song began to play.
    missed_before: HashMap<u64, u32>,
    /// The plugin that has left the most gaps since, and how many.
    gaps: Option<(String, u32)>,
}

impl fmt::Debug for Studio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Studio")
            .field("path", &self.path)
            .field("now", &self.now)
            .finish_non_exhaustive()
    }
}

impl Studio {
    #[must_use]
    pub fn new(mut project: Project, venue: Box<dyn Venue>) -> Self {
        project.tell_apart();
        let mut next = 1;
        let memories = project.plug_in(&mut next).into_iter().collect();
        let checked = Checked::default();
        let mut studio = Self {
            history: History::new(project),
            path: None,
            revision: None,
            held_rate: None,
            venue,
            on: None,
            has_opened: false,
            run: 0,
            last_run: 0,
            warned_run: None,
            said_cleanup: None,
            modes: HashMap::new(),
            sounds: false,
            now: None,
            start: Quarters::ZERO,
            metronome: Metronome::default(),
            pulse: None,
            slowest: None,
            levels: Loudest::new(),
            traces: Traces::default(),
            turned: None,
            editor_turn: None,
            edits: 0,
            controller: Controller::default(),
            keeper: None,
            export: None,
            bouncing: None,
            bounced: None,
            exported: None,
            kept: 0,
            takes: Shelf::default(),
            take_base: None,
            making: None,
            cutting: vec![],
            looking: Looking::default(),
            inputs: Inputs::default(),
            problems: Problems::default(),
            news: 0,
            opened: 0,
            latencies: vec![],
            names: vec![],
            missing: vec![],
            rack: Box::<NoRack>::default(),
            library: Library::new(checked.clone()),
            pitch: latest::Latest::default(),
            finder: finding::Finder::default(),
            checked,
            saving: None,
            presets: presets::Files::default(),
            memories,
            is_turned: false,
            next,
            presses: vec![],
            missed_before: HashMap::new(),
            gaps: None,
        };
        studio.is_another();
        studio
    }

    /// The same with something to run its plugins.
    #[must_use]
    pub fn with(mut self, rack: Box<dyn Rack>) -> Self {
        self.rack = rack;
        self.describe();
        self
    }

    /// Something went wrong outside, such as a dialog.
    pub fn report(&mut self, problem: String) {
        let which = problem.clone();
        self.problems.say_of(About::Other, &which, problem);
        self.news += 1;
    }

    pub fn act(&mut self, command: Command) {
        self.obey(command);
        self.look_at_refusal();
        self.guard();
    }

    fn obey(&mut self, command: Command) {
        self.news += 1;
        match command {
            Command::Buffer(buffer) => self.change_buffer(buffer),
            Command::Output(output) => self.change_output(&output),
            Command::Stop => self.stop(),
            Command::PlayOrStop if self.is_playing() => self.stop(),
            Command::Play | Command::PlayOrStop => self.play(None),
            Command::StartAt(beat) => self.start_at(beat),
            Command::PlayFrom(beat) => self.play_from(beat),
            Command::Perform(gesture) => self.perform(gesture),
            Command::Capture => self.capture(),
            Command::Metronome(is_on) => self.click_along(is_on),
            Command::CaptureTake(take) => self.capture_take(Chosen { take, pass: None }),
            Command::CapturePass { take, pass } => {
                let pass = Some(pass);
                self.capture_take(Chosen { take, pass });
            }
            Command::DiscardTake(id) => self.discard_takes(Some(id)),
            Command::DiscardTakes => self.discard_takes(None),
            Command::Listen { track, choice } => self.choose_input(track, choice),
            Command::Monitor { track, on } => self.monitor(track, on),
            Command::Nudge {
                track,
                microseconds,
            } => self.edit("Nudge", |project| {
                if let Some(track) = project.tracks.get_mut(track) {
                    track.nudge_microseconds = microseconds;
                }
            }),
            Command::Edit(edit) => self.apply(&edit),
            Command::AddSound { path, onto } => self.add_sound(path, onto),
            Command::FindSounds(folder) => self.finder.find(folder),
            Command::Audition { file, from } => self.audition(file, from),
            Command::StopAudition => self.finder.stop(),
            Command::HearPhrase(phrase) => self.hear_phrase(phrase),
            Command::Sample(what) => self.sampling(what),
            Command::AddFound { file, onto } => self.add_found(file, onto),
            Command::Try(edit) => self.preview_bases(std::slice::from_ref(&edit)),
            Command::Pad(action) => self.pad(action),
            Command::Press(does) => self.press(does),
            Command::Tempo(speed) => self.set_speed(speed),
            Command::Automate {
                track,
                device,
                setting,
            } => self.automate(track, device, setting),
            Command::Mode { lane, mode } => self.choose_mode(lane, mode),
            Command::Touch { hand, value } => self.move_hand(hand, value),
            Command::Lift(hand) => self.lift(hand, false),
            Command::CancelTouch(hand) => self.lift(hand, true),
            Command::Return(lane) => self.give_back(lane),
            Command::Turn { control, value } => {
                self.perform(Gesture::Turn { control, value });
            }
            Command::Undo => self.undo(),
            Command::Redo => self.redo(),
            Command::New => self.begin_anew(),
            Command::Open(path) => self.open(path),
            Command::Save => self.save(saving::Destination::Current),
            Command::SaveAs(path) => self.save(saving::Destination::Chosen(path)),
            Command::RackFile(file) => self.start_rack_file(file),
            Command::Export(into) => self.export_into(into),
            Command::StopExport => self.export = None,
            Command::Bounce(selected) => self.bounce(selected),
            Command::StopBounce => self.bouncing = None,
            Command::Learn(does) => self
                .controller
                .learn(does.map(|d| self.project().binding(d))),
            Command::Unmap(does) => self.edit("Unmap", |project| {
                let does = project.binding(does);
                project.mappings.retain(|mapping| mapping.does != does);
            }),
            Command::PlayOn(track) => {
                let track = track.and_then(|track| self.project().tracks.get(track));
                self.controller.play_on(track.map(|track| track.id.get()));
            }
            Command::ShowPlugin { track, device } => {
                self.show_plugin(track, device);
            }
            Command::StartAgain { track, device } => {
                if let Some(number) = self.plugged(track, device) {
                    self.rack.start_again(number);
                }
            }
            Command::FindPlugins => self.rack.look_again(),
            Command::Dismiss => {
                if !self.problems.dismiss() {
                    self.exported = None;
                }
            }
            Command::DismissExport => self.exported = None,
        }
    }

    fn preview_bases(&self, edits: &[Edit]) {
        if let Some(line) = &self.on {
            let mut tried = self.project().clone();
            for edit in edits {
                tried.apply(edit);
            }
            let ask = Ask::Bases(headless::Bases::of(&tried));
            let _over = line.asks.send(ask);
        }
    }

    /// Work out how the song goes, once it or the sample rate has changed.
    fn count_time(&mut self) {
        let pulse = self.project().pulse(self.sample_rate());
        self.pulse = pulse.ok();
    }

    /// This is another song than before, and what was pressed for that is over.
    fn is_another(&mut self) {
        self.finder.leave_sample();
        self.bouncing = None;
        self.bounced = None;
        self.presets.result = None;
        self.opened = self.opened.wrapping_add(1);
        self.controller.change(self.project(), None, |_| None);
        self.turned = None;
        self.editor_turn = None;
        self.describe();
    }

    /// Have the plugins of the song running, and look up what the devices cost.
    fn describe(&mut self) {
        let rate = self.sample_rate();
        self.rack.run(self.wanted(rate));
        self.want_sounds();
        self.count_time();
        if let Ok(built) = self.description(rate) {
            (self.latencies, self.missing) = (built.latencies, built.missing);
            self.names = built.names;
            self.say_connections(built.unheard);
            self.say_samples();
        }
    }
}

#[cfg(test)]
mod tests {
    use project::{List, Row};

    use super::edits::moved;

    #[test]
    fn rows_are_followed_when_others_come_and_go() {
        let rows = |names: &str| -> Vec<Row> {
            let row = |name: char| Row {
                name: name.into(),
                ..Row::default()
            };
            names.chars().map(row).collect()
        };
        // Even if all of them are called the same.
        let all = rows("aaaa");
        let to = |before: &[usize], after: &[usize]| {
            let some = |which: &[usize]| -> List<Row> {
                which.iter().map(|&row| all[row].clone()).collect()
            };
            moved(&some(before), &some(after))
        };
        assert_eq!(to(&[0, 1, 2], &[1, 2]), [None, Some(0), Some(1)]);
        assert_eq!(to(&[0, 1, 2], &[0, 2]), [Some(0), None, Some(1)]);
        assert_eq!(to(&[0, 2], &[0, 1, 2]), [Some(0), Some(2)]);
        assert_eq!(to(&[0, 1, 2], &[2, 0, 1]), [Some(1), Some(2), Some(0)]);
        assert_eq!(to(&[0, 1], &[]), [None, None]);
        assert_eq!(to(&[], &[0, 1]), []);
    }
}
